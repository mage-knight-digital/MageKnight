import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { chromium } from "playwright-core";
import { memory } from "./memory.mjs";
import { observe } from "./observe.mjs";

const RUN_COUNT = 5;
const DECIMAL_SOLO_CAP_BYTES = 4e9;
const VIEWPORT = { width: 1600, height: 1000 };
const TRACE_CATEGORIES = [
  "devtools.timeline",
  "blink.user_timing",
  "disabled-by-default-devtools.timeline",
  "cc",
  "gpu",
  "v8.execute",
];
const PHASES = [
  "idle",
  "after_warmup",
  "after_game_entry",
  "after_first_units",
  "after_first_aa",
  "after_first_close",
  "after_repeat_units",
  "after_repeat_aa",
  "after_repeat_close",
];

const dir = process.env.OUT ?? "test-results";
mkdirSync(dir, { recursive: true });

const manifest = JSON.parse(readFileSync("spike/manifest.json", "utf8"));
const allowed = new Set(manifest.files.map((f) => f.path));
const atlas = JSON.parse(readFileSync(process.env.ASSET_ROOT + "/atlas.json", "utf8"));
const { sheets } = atlas;
const args = ["--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1"];
if (process.platform === "darwin") {
  args.push("--enable-unsafe-swiftshader", "--use-angle=swiftshader");
}
const pw = "spike/node_modules/playwright-core/";

function stats(values) {
  const nums = values.filter((v) => typeof v === "number" && Number.isFinite(v)).sort((a, b) => a - b);
  if (!nums.length) return null;
  const mid = Math.floor(nums.length / 2);
  const median = nums.length % 2 === 1 ? nums[mid] : (nums[mid - 1] + nums[mid]) / 2;
  const min = nums[0];
  const max = nums[nums.length - 1];
  return { n: nums.length, min, median, max, spread: max - min };
}

function round(value, digits = 2) {
  if (typeof value !== "number" || !Number.isFinite(value)) return null;
  const factor = 10 ** digits;
  return Math.round(value * factor) / factor;
}

function summarizeStats(values, digits = 2) {
  const s = stats(values);
  if (!s) return null;
  return {
    n: s.n,
    min: round(s.min, digits),
    median: round(s.median, digits),
    max: round(s.max, digits),
    spread: round(s.spread, digits),
  };
}

function formatMemoryStats(runs, getter) {
  const kibValues = runs.map(getter).filter((v) => typeof v === "number" && Number.isFinite(v));
  const s = stats(kibValues);
  if (!s) return null;
  return {
    n: s.n,
    minKiB: s.min,
    medianKiB: s.median,
    maxKiB: s.max,
    spreadKiB: s.spread,
    minBytes: s.min * 1024,
    medianBytes: s.median * 1024,
    maxBytes: s.max * 1024,
    minGB: round((s.min * 1024) / 1e9, 3),
    medianGB: round((s.median * 1024) / 1e9, 3),
    maxGB: round((s.max * 1024) / 1e9, 3),
  };
}

const settled = (page, selector) =>
  page.locator(selector).evaluate(async (el) => {
    await Promise.allSettled(
      el
        .getAnimations({ subtree: true })
        .filter((a) => a.effect?.getTiming().iterations !== Infinity)
        .map((a) => a.finished)
    );
  });

async function measureOfferStep(page, { markPrefix, key, tabName }) {
  const beforeResourceCount = await page.evaluate(() => performance.getEntriesByType("resource").length);

  // Step 1: Synchronously install the capture-phase keydown listener BEFORE pressing the hotkey.
  await page.evaluate(
    ({ markPrefix, key, tabName, beforeResourceCount }) => {
      const targetKey = key.toLowerCase();
      const targetCode = key === "4" ? "Digit4" : key.toLowerCase() === "e" ? "KeyE" : null;
      const seenKeys = [];
      const longTasks = [];
      let longTaskObserver = null;
      try {
        longTaskObserver = new PerformanceObserver((list) => {
          for (const entry of list.getEntries()) {
            longTasks.push({
              startOffsetMs: null,
              startTime: entry.startTime,
              durationMs: entry.duration,
              name: entry.name,
            });
          }
        });
        longTaskObserver.observe({ type: "longtask", buffered: false });
      } catch {
        // LongTask API unavailable in some contexts.
      }

      const nextRaf = () => new Promise((resolve) => requestAnimationFrame(() => resolve(performance.now())));

      const promise = (async () => {
        const inputTs = await new Promise((resolve, reject) => {
          const timer = setTimeout(() => {
            window.removeEventListener("keydown", onKey, true);
            reject(new Error(`Timed out waiting for keydown: ${key} (seen: ${JSON.stringify(seenKeys)})`));
          }, 15000);
          function onKey(event) {
            seenKeys.push({ key: event.key, code: event.code });
            if (event.key.toLowerCase() !== targetKey && (!targetCode || event.code !== targetCode)) return;
            clearTimeout(timer);
            window.removeEventListener("keydown", onKey, true);
            const now = performance.now();
            performance.mark(`${markPrefix}-start`);
            resolve(now);
          }
          window.addEventListener("keydown", onKey, true);
        });

        const rafGaps = [];
        let lastRaf = inputTs;
        let trackingRaf = true;
        (function tick() {
          if (!trackingRaf) return;
          const now = performance.now();
          rafGaps.push(now - lastRaf);
          lastRaf = now;
          requestAnimationFrame(tick);
        })();

        const waitForTab = () =>
          new Promise((resolve, reject) => {
            const check = () => {
              const dialog = document.querySelector('[role="dialog"][aria-label="Offers"]');
              if (!dialog) return false;
              const tab = Array.from(dialog.querySelectorAll(".offer-view__tab")).find(
                (el) => el.textContent?.trim() === tabName && el.getAttribute("aria-pressed") === "true"
              );
              if (!tab) return false;
              const faces = Array.from(dialog.querySelectorAll(".offer-view__row .piece__face"));
              if (!faces.length) return false;
              const allStyled = faces.every((el) => {
                const spriteSrc = el.getAttribute("data-sprite-src") ?? "";
                const canvas = el.querySelector("canvas.piece__canvas");
                const hasCanvas = Boolean(canvas && canvas.width > 0 && canvas.height > 0 && spriteSrc.includes("/assets/"));
                const hasCss = getComputedStyle(el).backgroundImage.includes("/assets/");
                return hasCanvas || hasCss;
              });
              if (!allStyled) return false;
              return { dialog, faces };
            };

            const existing = check();
            if (existing) {
              resolve({ ...existing, ts: performance.now(), dialogSeenTs: null, hadDialogBeforeCheck: true });
              return;
            }

            let dialogSeenTs = null;
            const timer = setTimeout(() => {
              observer.disconnect();
              reject(new Error(`Timed out waiting for Offers tab "${tabName}"`));
            }, 15000);

            const observer = new MutationObserver(() => {
              const now = performance.now();
              if (dialogSeenTs === null && document.querySelector('[role="dialog"][aria-label="Offers"]')) {
                dialogSeenTs = now;
              }
              const found = check();
              if (found) {
                clearTimeout(timer);
                observer.disconnect();
                resolve({ ...found, ts: now, dialogSeenTs, hadDialogBeforeCheck: false });
              }
            });
            observer.observe(document.body, {
              childList: true,
              subtree: true,
              attributes: true,
              attributeFilter: ["aria-pressed", "style", "class"],
            });
          });

        const found = await waitForTab();
        performance.mark(`${markPrefix}-dom`);

        const firstRafTs = await nextRaf();
        performance.mark(`${markPrefix}-raf1`);
        const secondRafTs = await nextRaf();
        performance.mark(`${markPrefix}-raf2`);

        const row = found.dialog.querySelector(".offer-view__row");
        const rawAnimations = row
          ? row.getAnimations({ subtree: true }).filter((a) => a.effect?.getTiming().iterations !== Infinity)
          : [];
        const animationDetails = rawAnimations.map((a) => {
          const timing = a.effect.getTiming();
          const delay = Number(timing.delay ?? 0);
          const duration = Number(timing.duration ?? 0);
          return {
            name: a.animationName ?? a.id ?? "animation",
            delayMs: delay,
            durationMs: duration,
            endMs: delay + duration,
          };
        });
        const expectedDealEndMs = animationDetails.reduce((max, a) => Math.max(max, a.endMs), 0);

        await Promise.allSettled(rawAnimations.map((a) => a.finished));
        const animationsSettledTs = performance.now();
        performance.mark(`${markPrefix}-anim-settled`);

        const postSettleRafTs = await nextRaf();
        performance.mark(`${markPrefix}-end`);

        // Give a tiny idle window for any trailing longtask observer entries or resource entries.
        await new Promise((resolve) => setTimeout(resolve, 100));
        trackingRaf = false;
        if (longTaskObserver) longTaskObserver.disconnect();

        const cards = found.faces.map((el) => {
          const spriteSrc = el.getAttribute("data-sprite-src") ?? "";
          const canvas = el.querySelector("canvas.piece__canvas");
          const hasCanvas = Boolean(canvas && canvas.width > 0 && canvas.height > 0 && spriteSrc.includes("/assets/"));
          const sourceUrl = hasCanvas ? spriteSrc : getComputedStyle(el).backgroundImage;
          const match = sourceUrl.match(/\/assets\/([^"')]+)/);
          const rect = el.getBoundingClientRect();
          return {
            label: el.getAttribute("aria-label") ?? "",
            renderMode: hasCanvas ? "canvas" : "css",
            sheetFile: match ? decodeURIComponent(match[1]) : null,
            width: Math.round(rect.width),
            height: Math.round(rect.height),
          };
        });

        const allResources = performance.getEntriesByType("resource");
        const newResources = allResources.slice(beforeResourceCount).map((entry) => ({
          name: entry.name,
          initiatorType: entry.initiatorType,
          startOffsetMs: Math.round((entry.startTime - inputTs) * 100) / 100,
          durationMs: Math.round(entry.duration * 100) / 100,
          transferSize: entry.transferSize,
          encodedBodySize: entry.encodedBodySize,
          decodedBodySize: entry.decodedBodySize,
          nextHopProtocol: entry.nextHopProtocol,
          deliveryType: entry.deliveryType ?? "",
        }));

        const normalizedLongTasks = longTasks.map((t) => ({
          name: t.name,
          startOffsetMs: Math.round((t.startTime - inputTs) * 100) / 100,
          durationMs: Math.round(t.durationMs * 100) / 100,
        }));

        const maxRafGapMs = rafGaps.length ? Math.max(...rafGaps) : 0;
        const dialogSeenMs = found.dialogSeenTs !== null ? found.dialogSeenTs - inputTs : null;
        const inputToDomMs = found.ts - inputTs;
        const inputToFirstRafMs = firstRafTs - inputTs;
        const inputToSecondRafMs = secondRafTs - inputTs;
        const inputToAnimationsSettledMs = animationsSettledTs - inputTs;
        const inputToPostSettleRafMs = postSettleRafTs - inputTs;
        const nonAnimationOverheadMs = inputToPostSettleRafMs - expectedDealEndMs;

        return {
          markPrefix,
          key,
          tabName,
          cardCount: cards.length,
          uniqueSheets: [...new Set(cards.map((c) => c.sheetFile).filter(Boolean))].sort(),
          cards,
          inputToDialogMs: dialogSeenMs !== null ? Math.round(dialogSeenMs * 100) / 100 : null,
          inputToDomMs: Math.round(inputToDomMs * 100) / 100,
          inputToFirstRafMs: Math.round(inputToFirstRafMs * 100) / 100,
          inputToSecondRafMs: Math.round(inputToSecondRafMs * 100) / 100,
          inputToAnimationsSettledMs: Math.round(inputToAnimationsSettledMs * 100) / 100,
          inputToPostSettleRafMs: Math.round(inputToPostSettleRafMs * 100) / 100,
          expectedDealAnimationMs: Math.round(expectedDealEndMs * 100) / 100,
          nonAnimationOverheadMs: Math.round(nonAnimationOverheadMs * 100) / 100,
          animationCount: animationDetails.length,
          animations: animationDetails,
          rafCount: rafGaps.length,
          maxRafGapMs: Math.round(maxRafGapMs * 100) / 100,
          rafGapsOver50ms: rafGaps.filter((g) => g >= 50).length,
          longTasks: normalizedLongTasks,
          newResources,
        };
      })();

      window.__offerProbe1450 = promise;
    },
    { markPrefix, key, tabName, beforeResourceCount }
  );

  // Step 2: Now that listener registration is confirmed, dispatch the keypress.
  await page.keyboard.press(key);

  // Step 3: Await the completed probe result.
  return page.evaluate(async () => {
    const result = await window.__offerProbe1450;
    delete window.__offerProbe1450;
    return result;
  });
}

async function enterFirstRecon(page, meter) {
  await page.goto("http://127.0.0.1:4173/?seed=42&serverUrl=ws://127.0.0.1:18400/ws", {
    waitUntil: "domcontentloaded",
  });
  const button = (name) => page.getByRole("button", { name });
  const solo = button(/Solo Game/i);
  await solo.focus();
  await page.waitForFunction(() => window.warmedAt);
  const warmedAtMs = await page.evaluate(() => window.warmedAt);
  await page.waitForTimeout(500);
  meter?.sample("after_warmup");

  await solo.press("Enter");
  await button(/First Reconnaissance/i).press("Enter");
  await button(/Take your seats/i).press("Enter");
  await button(/Arythea/i).press("Enter");
  await button(/Review the muster/i).press("Enter");
  await button(/March out/i).press("Enter");

  const rethink = button(/^rethink$/i);
  await rethink.waitFor();
  await settled(page, ".tactic-row");
  await rethink.press("Enter");
  await button(/Keep this hand/i).press("Enter");

  await page.locator(".turn-plate .end-turn-seal").waitFor();
  await page.getByRole("group", { name: "Your hand" }).waitFor({ state: "attached" });
  await page.waitForFunction(
    () => window.__PIXI_APP__.stage.getChildByLabel("floating-hand", true)?.children.length === 5
  );
  const hand = await page.evaluate(() => {
    const floatingHand = window.__PIXI_APP__.stage.getChildByLabel("floating-hand", true);
    if (!floatingHand.visible || !floatingHand.isRenderable) throw new Error("hand hidden");
    return floatingHand.children.map((card) => {
      const sprite = card.children.find((c) => c.texture?.source);
      if (!card.isRenderable || !sprite.isRenderable) throw new Error("hidden hand sprite");
      const { source, frame } = sprite.texture;
      if (source.resource instanceof HTMLCanvasElement && source.width === 200 && source.height === 300) {
        throw new Error("200x300 placeholder");
      }
      return [source.width, source.height, frame.x, frame.y];
    });
  });
  for (const [width, height] of hand) {
    assert.deepEqual([width, height], [sheets.basic_actions.width, sheets.basic_actions.height]);
  }
  await settled(page, ".turn-plate");
  await page.waitForTimeout(1000);
  meter?.sample("after_game_entry");

  return { warmedAtMs, handCount: hand.length };
}

async function closeOffersAndSettle(page, meter, label) {
  await page.keyboard.press("Escape");
  await page.getByRole("dialog", { name: "Offers" }).waitFor({ state: "detached" });
  await page.waitForTimeout(1000);
  meter?.sample(label);
}

function normalizeTraceEvents(rawEvents) {
  // Normalize Complete ("X") events and paired Begin/End ("B"/"E") events into { name, cat, ts, dur, pid, tid, args }.
  const out = [];
  const stacks = new Map();
  const sorted = [...rawEvents].sort((a, b) => (a.ts ?? 0) - (b.ts ?? 0));
  for (const ev of sorted) {
    if (ev.ph === "X" && typeof ev.dur === "number") {
      out.push(ev);
    } else if (ev.ph === "B") {
      const key = `${ev.pid}:${ev.tid}:${ev.cat}:${ev.name}`;
      if (!stacks.has(key)) stacks.set(key, []);
      stacks.get(key).push(ev);
    } else if (ev.ph === "E") {
      const key = `${ev.pid}:${ev.tid}:${ev.cat}:${ev.name}`;
      const stack = stacks.get(key);
      if (stack?.length) {
        const begin = stack.pop();
        out.push({
          ...begin,
          ph: "X",
          dur: Math.max(0, (ev.ts ?? 0) - (begin.ts ?? 0)),
          args: { ...(begin.args ?? {}), ...(ev.args ?? {}) },
        });
      }
    }
  }
  return { events: out, raw: sorted };
}

function extractUrl(ev) {
  const d = ev.args?.data ?? {};
  return (
    d.url ??
    ev.args?.url ??
    d.imageUrl ??
    ev.args?.imageUrl ??
    ev.args?.src ??
    d.src ??
    null
  );
}

function summarizeWindow(events, raw, startTs, endTs) {
  const inWindow = (ev) => {
    const ts = ev.ts ?? 0;
    const end = ts + (ev.dur ?? 0);
    return end >= startTs && ts <= endTs;
  };
  const winEvents = events.filter(inWindow);
  const winRaw = raw.filter((ev) => (ev.ts ?? 0) >= startTs && (ev.ts ?? 0) <= endTs);

  const sumBucket = (predicate) => {
    const matched = winEvents.filter(predicate);
    let totalUs = 0;
    let maxUs = 0;
    const byName = {};
    for (const ev of matched) {
      const dur = ev.dur ?? 0;
      totalUs += dur;
      if (dur > maxUs) maxUs = dur;
      byName[ev.name] = byName[ev.name] ?? { count: 0, totalMs: 0, maxMs: 0 };
      byName[ev.name].count += 1;
      byName[ev.name].totalMs += dur / 1000;
      byName[ev.name].maxMs = Math.max(byName[ev.name].maxMs, dur / 1000);
    }
    for (const entry of Object.values(byName)) {
      entry.totalMs = round(entry.totalMs, 2);
      entry.maxMs = round(entry.maxMs, 2);
    }
    return {
      count: matched.length,
      totalMs: round(totalUs / 1000, 2),
      maxMs: round(maxUs / 1000, 2),
      byName,
    };
  };

  // Network events inside window (ResourceSendRequest -> ResourceFinish matched by requestId).
  const reqById = new Map();
  for (const ev of raw) {
    const rid = ev.args?.data?.requestId;
    if (!rid) continue;
    if (ev.name === "ResourceSendRequest") {
      reqById.set(rid, {
        requestId: rid,
        url: ev.args?.data?.url ?? null,
        startTs: ev.ts ?? 0,
        endTs: null,
        mimeType: null,
        encodedDataLength: null,
      });
    } else if (ev.name === "ResourceReceiveResponse" && reqById.has(rid)) {
      const r = reqById.get(rid);
      r.mimeType = ev.args?.data?.mimeType ?? null;
      r.statusCode = ev.args?.data?.statusCode ?? null;
      r.fromCache = ev.args?.data?.fromCache ?? null;
    } else if (ev.name === "ResourceFinish" && reqById.has(rid)) {
      const r = reqById.get(rid);
      r.endTs = ev.ts ?? 0;
      r.encodedDataLength = ev.args?.data?.encodedDataLength ?? null;
      r.didFail = ev.args?.data?.didFail ?? false;
    }
  }
  const networkRequests = [...reqById.values()]
    .filter((r) => {
      const end = r.endTs ?? r.startTs;
      return end >= startTs && r.startTs <= endTs;
    })
    .map((r) => ({
      url: r.url,
      statusCode: r.statusCode ?? null,
      fromCache: r.fromCache ?? null,
      didFail: r.didFail ?? false,
      encodedDataLength: r.encodedDataLength,
      startOffsetMs: round((r.startTs - startTs) / 1000, 2),
      durationMs: r.endTs !== null ? round((r.endTs - r.startTs) / 1000, 2) : null,
    }));

  // Image decode + PaintImage URL attribution.
  const decodeEvents = winEvents.filter((ev) =>
    ["Decode Image", "ImageDecodeTask", "SoftwareImageDecode", "GpuImageDecode", "Decode LazyPixelRef"].includes(ev.name)
  );
  const paintImageEvents = winRaw.filter((ev) => ev.name === "PaintImage");
  const paintImageUrls = {};
  for (const ev of paintImageEvents) {
    const url = extractUrl(ev);
    if (!url) continue;
    const d = ev.args?.data ?? {};
    if (!paintImageUrls[url]) {
      paintImageUrls[url] = { count: 0, srcWidth: d.srcWidth ?? null, srcHeight: d.srcHeight ?? null };
    }
    paintImageUrls[url].count += 1;
  }
  const decodeUrls = {};
  for (const ev of decodeEvents) {
    const url = extractUrl(ev) ?? `(unattributed:${ev.args?.imageType ?? ev.name})`;
    if (!decodeUrls[url]) decodeUrls[url] = { count: 0, totalMs: 0, maxMs: 0 };
    const ms = (ev.dur ?? 0) / 1000;
    decodeUrls[url].count += 1;
    decodeUrls[url].totalMs += ms;
    decodeUrls[url].maxMs = Math.max(decodeUrls[url].maxMs, ms);
  }
  for (const entry of Object.values(decodeUrls)) {
    entry.totalMs = round(entry.totalMs, 2);
    entry.maxMs = round(entry.maxMs, 2);
  }

  const gpuUploadRegex = /^(GPUTask|UploadImage|GLImage|texImage2D|texSubImage2D|SoftwareImageDecode|GpuImageDecode|TransferCache)/i;
  const gpuMatch = (ev) =>
    gpuUploadRegex.test(ev.name) ||
    ((ev.cat ?? "").includes("gpu") && /upload|texture|teximage|gputask/i.test(ev.name)) ||
    ((ev.cat ?? "").includes("cc") && /upload|texture/i.test(ev.name));

  // Long tasks >= 50ms on main renderer timeline (RunTask / FunctionCall / EvaluateScript / EventDispatch).
  const longTasks = winEvents
    .filter((ev) => ["RunTask", "ThreadControllerImpl::RunTask"].includes(ev.name) && (ev.dur ?? 0) >= 50000)
    .map((ev) => ({
      name: ev.name,
      tid: ev.tid,
      startOffsetMs: round((ev.ts - startTs) / 1000, 2),
      durationMs: round(ev.dur / 1000, 2),
    }))
    .sort((a, b) => b.durationMs - a.durationMs)
    .slice(0, 25);

  const topDecodeSamples = [...decodeEvents]
    .sort((a, b) => (b.dur ?? 0) - (a.dur ?? 0))
    .slice(0, 10)
    .map((ev) => ({
      name: ev.name,
      cat: ev.cat,
      startOffsetMs: round((ev.ts - startTs) / 1000, 2),
      durationMs: round((ev.dur ?? 0) / 1000, 2),
      imageType: ev.args?.imageType ?? null,
      url: extractUrl(ev),
      argKeys: Object.keys(ev.args ?? {}),
    }));

  const topGpuSamples = winEvents
    .filter(gpuMatch)
    .sort((a, b) => (b.dur ?? 0) - (a.dur ?? 0))
    .slice(0, 10)
    .map((ev) => ({
      name: ev.name,
      cat: ev.cat,
      startOffsetMs: round((ev.ts - startTs) / 1000, 2),
      durationMs: round((ev.dur ?? 0) / 1000, 2),
    }));

  return {
    windowDurationMs: round((endTs - startTs) / 1000, 2),
    networkRequests,
    decode: {
      ...sumBucket((ev) =>
        ["Decode Image", "ImageDecodeTask", "SoftwareImageDecode", "GpuImageDecode", "Decode LazyPixelRef"].includes(ev.name)
      ),
      byUrl: decodeUrls,
      paintImageCount: paintImageEvents.length,
      paintImageUrls,
      topSamples: topDecodeSamples,
    },
    scripting: sumBucket((ev) => ["FunctionCall", "EvaluateScript", "RunMicrotasks", "V8.Execute"].includes(ev.name)),
    layout: sumBucket((ev) => ["Layout", "UpdateLayoutTree"].includes(ev.name)),
    paintComposite: sumBucket((ev) => ["Paint", "PrePaint", "Commit", "CompositeLayers", "RasterTask"].includes(ev.name)),
    gpuUploads: {
      ...sumBucket(gpuMatch),
      topSamples: topGpuSamples,
    },
    longTasksOver50ms: longTasks,
  };
}

function summarizeTrace(traceEvents, markPairs) {
  const { events, raw } = normalizeTraceEvents(traceEvents);
  const marks = new Map();
  for (const ev of raw) {
    if ((ev.cat ?? "").includes("blink.user_timing") && ev.name?.startsWith("offers-")) {
      marks.set(ev.name, ev.ts ?? 0);
    }
  }
  const minTs = events.length ? events[0].ts : 0;
  const maxTs = events.length ? events.reduce((m, e) => Math.max(m, (e.ts ?? 0) + (e.dur ?? 0)), 0) : 0;
  const windows = {};
  for (const [label, [startMark, endMark]] of Object.entries(markPairs)) {
    const s = marks.get(startMark);
    const e = marks.get(endMark);
    if (s !== undefined && e !== undefined && e >= s) {
      windows[label] = summarizeWindow(events, raw, s, e);
    } else {
      windows[label] = { missingMarks: { startMark, endMark, hasStart: s !== undefined, hasEnd: e !== undefined } };
    }
  }
  return {
    totalEventCount: traceEvents.length,
    normalizedCompleteCount: events.length,
    marksFound: Object.fromEntries([...marks.entries()].map(([k, v]) => [k, round((v - minTs) / 1000, 2)])),
    overall: summarizeWindow(events, raw, minTs, maxTs),
    windows,
  };
}

async function runSingle(runIndex) {
  const runReport = { run: runIndex, assets: [], errors: [] };
  const server = await chromium.launchServer({ args });
  const proc = server.process();
  try {
    const browser = await chromium.connect(server.wsEndpoint());
    const meter = memory(proc.pid, runReport);
    try {
      const page = await browser.newPage({ viewport: VIEWPORT });
      await observe(page, runReport, sheets, allowed);
      meter.sample("idle");
      const entry = await enterFirstRecon(page, meter);
      runReport.entry = entry;

      const firstUnits = await measureOfferStep(page, {
        markPrefix: "offers-first-units",
        key: "4",
        tabName: "Units",
      });
      meter.sample("after_first_units");

      const firstAa = await measureOfferStep(page, {
        markPrefix: "offers-first-aa",
        key: "e",
        tabName: "Advanced actions",
      });
      meter.sample("after_first_aa");

      await closeOffersAndSettle(page, meter, "after_first_close");

      const repeatUnits = await measureOfferStep(page, {
        markPrefix: "offers-repeat-units",
        key: "4",
        tabName: "Units",
      });
      meter.sample("after_repeat_units");

      const repeatAa = await measureOfferStep(page, {
        markPrefix: "offers-repeat-aa",
        key: "e",
        tabName: "Advanced actions",
      });
      meter.sample("after_repeat_aa");

      await closeOffersAndSettle(page, meter, "after_repeat_close");

      runReport.browserVersion = browser.version();
      runReport.argv = proc.spawnargs;
      runReport.steps = { firstUnits, firstAa, repeatUnits, repeatAa };
      return runReport;
    } finally {
      meter.stop();
    }
  } finally {
    await server.close();
  }
}

async function captureTraceRun() {
  const traceReport = { assets: [], errors: [] };
  const server = await chromium.launchServer({ args });
  try {
    const browser = await chromium.connect(server.wsEndpoint());
    const page = await browser.newPage({ viewport: VIEWPORT });
    await observe(page, traceReport, sheets, allowed);
    await enterFirstRecon(page, null);

    async function recordTrace(filename, fn, markPairs) {
      const cdp = await page.context().newCDPSession(page);
      const chunks = [];
      const onData = ({ value }) => chunks.push(...value);
      cdp.on("Tracing.dataCollected", onData);
      const complete = new Promise((resolve) => cdp.once("Tracing.tracingComplete", resolve));
      let stepResults;
      try {
        await cdp.send("Tracing.start", {
          categories: TRACE_CATEGORIES.join(","),
          transferMode: "ReportEvents",
        });
        await page.waitForTimeout(100);
        stepResults = await fn();
        await page.waitForTimeout(250);
        await cdp.send("Tracing.end");
        await complete;
      } finally {
        cdp.off("Tracing.dataCollected", onData);
        await cdp.detach().catch(() => {});
      }
      const traceJson = JSON.stringify({ traceEvents: chunks });
      writeFileSync(`${dir}/${filename}`, traceJson);
      return {
        file: filename,
        bytes: Buffer.byteLength(traceJson),
        steps: stepResults,
        summary: summarizeTrace(chunks, markPairs),
      };
    }

    const firstTrace = await recordTrace(
      "trace-offers-first.json",
      async () => {
        const units = await measureOfferStep(page, {
          markPrefix: "offers-first-units",
          key: "4",
          tabName: "Units",
        });
        const aa = await measureOfferStep(page, {
          markPrefix: "offers-first-aa",
          key: "e",
          tabName: "Advanced actions",
        });
        return { firstUnits: units, firstAa: aa };
      },
      {
        firstUnits: ["offers-first-units-start", "offers-first-units-end"],
        firstAa: ["offers-first-aa-start", "offers-first-aa-end"],
      }
    );

    await closeOffersAndSettle(page, null, "after_first_close");

    const repeatTrace = await recordTrace(
      "trace-offers-repeat.json",
      async () => {
        const units = await measureOfferStep(page, {
          markPrefix: "offers-repeat-units",
          key: "4",
          tabName: "Units",
        });
        const aa = await measureOfferStep(page, {
          markPrefix: "offers-repeat-aa",
          key: "e",
          tabName: "Advanced actions",
        });
        return { repeatUnits: units, repeatAa: aa };
      },
      {
        repeatUnits: ["offers-repeat-units-start", "offers-repeat-units-end"],
        repeatAa: ["offers-repeat-aa-start", "offers-repeat-aa-end"],
      }
    );

    await closeOffersAndSettle(page, null, "after_repeat_close");

    return {
      browserVersion: browser.version(),
      errors: traceReport.errors,
      assets: [...new Set(traceReport.assets)].sort(),
      categories: TRACE_CATEGORIES,
      first: firstTrace,
      repeat: repeatTrace,
    };
  } finally {
    await server.close();
  }
}

function summarizeStepAcrossRuns(runs, stepKey) {
  const steps = runs.map((r) => r.steps[stepKey]);
  return {
    cardCount: steps[0]?.cardCount ?? 0,
    uniqueSheets: [...new Set(steps.flatMap((s) => s.uniqueSheets))].sort(),
    inputToDialogMs: summarizeStats(steps.map((s) => s.inputToDialogMs)),
    inputToDomMs: summarizeStats(steps.map((s) => s.inputToDomMs)),
    inputToFirstRafMs: summarizeStats(steps.map((s) => s.inputToFirstRafMs)),
    inputToSecondRafMs: summarizeStats(steps.map((s) => s.inputToSecondRafMs)),
    inputToAnimationsSettledMs: summarizeStats(steps.map((s) => s.inputToAnimationsSettledMs)),
    inputToPostSettleRafMs: summarizeStats(steps.map((s) => s.inputToPostSettleRafMs)),
    expectedDealAnimationMs: summarizeStats(steps.map((s) => s.expectedDealAnimationMs)),
    nonAnimationOverheadMs: summarizeStats(steps.map((s) => s.nonAnimationOverheadMs)),
    maxRafGapMs: summarizeStats(steps.map((s) => s.maxRafGapMs)),
    longTaskCount: summarizeStats(steps.map((s) => s.longTasks.length), 0),
    newResourceCount: summarizeStats(steps.map((s) => s.newResources.length), 0),
    newResourceUrls: [...new Set(steps.flatMap((s) => s.newResources.map((r) => r.name)))].sort(),
  };
}

async function main() {
  const output = {
    issue: 1450,
    scenario: "First Reconnaissance",
    hero: "Arythea",
    seed: 42,
    runCount: RUN_COUNT,
    sha: execFileSync("git", ["rev-parse", "HEAD"]).toString().trim(),
    node: process.version,
    bun: execFileSync("bun", ["--version"]).toString().trim(),
    playwright: JSON.parse(readFileSync(pw + "package.json", "utf8")).version,
    chromium: JSON.parse(readFileSync(pw + "browsers.json", "utf8")).browsers.find(
      (b) => b.name === "chromium-headless-shell"
    ),
    viewport: VIEWPORT,
    decimalSoloCapBytes: DECIMAL_SOLO_CAP_BYTES,
    runs: [],
    errors: [],
  };

  for (let i = 1; i <= RUN_COUNT; i++) {
    console.log(`[profile-1450] Starting clean run ${i}/${RUN_COUNT}...`);
    const run = await runSingle(i);
    output.runs.push(run);
    if (run.errors.length) output.errors.push(...run.errors.map((e) => `run ${i}: ${e}`));
    console.log(
      `[profile-1450] Run ${i} done:`,
      JSON.stringify({
        warmedAtMs: run.entry?.warmedAtMs,
        firstUnitsMs: run.steps.firstUnits.inputToPostSettleRafMs,
        firstAaMs: run.steps.firstAa.inputToPostSettleRafMs,
        repeatUnitsMs: run.steps.repeatUnits.inputToPostSettleRafMs,
        repeatAaMs: run.steps.repeatAa.inputToPostSettleRafMs,
        peakRssKiB: run.peaks?.solo?.rssKiB,
        peakPssKiB: run.peaks?.solo?.pssKiB,
        errors: run.errors.length,
      })
    );
  }

  console.log("[profile-1450] Starting dedicated CDP trace run...");
  output.trace = await captureTraceRun();
  if (output.trace.errors.length) {
    output.errors.push(...output.trace.errors.map((e) => `trace: ${e}`));
  }

  output.runner = output.runs[0]?.runner ?? null;
  output.browserVersion = output.runs[0]?.browserVersion ?? null;
  output.latencySummary = {
    warmedAtMs: summarizeStats(output.runs.map((r) => r.entry?.warmedAtMs)),
    firstUnits: summarizeStepAcrossRuns(output.runs, "firstUnits"),
    firstAa: summarizeStepAcrossRuns(output.runs, "firstAa"),
    repeatUnits: summarizeStepAcrossRuns(output.runs, "repeatUnits"),
    repeatAa: summarizeStepAcrossRuns(output.runs, "repeatAa"),
  };

  if (process.platform === "linux") {
    const byPhase = {};
    for (const phase of PHASES) {
      byPhase[phase] = {
        rss: formatMemoryStats(output.runs, (r) => r.checkpoints?.[phase]?.rssKiB),
        pss: formatMemoryStats(output.runs, (r) => r.checkpoints?.[phase]?.pssKiB),
      };
    }
    const peakRss = formatMemoryStats(output.runs, (r) => r.peaks?.solo?.rssKiB);
    const peakPss = formatMemoryStats(output.runs, (r) => r.peaks?.solo?.pssKiB);
    const retention = {
      firstCloseMinusGameEntryRssKiB: summarizeStats(
        output.runs.map(
          (r) =>
            (r.checkpoints?.after_first_close?.rssKiB ?? NaN) -
            (r.checkpoints?.after_game_entry?.rssKiB ?? NaN)
        ),
        0
      ),
      firstCloseMinusGameEntryPssKiB: summarizeStats(
        output.runs.map(
          (r) =>
            (r.checkpoints?.after_first_close?.pssKiB ?? NaN) -
            (r.checkpoints?.after_game_entry?.pssKiB ?? NaN)
        ),
        0
      ),
      repeatCloseMinusGameEntryRssKiB: summarizeStats(
        output.runs.map(
          (r) =>
            (r.checkpoints?.after_repeat_close?.rssKiB ?? NaN) -
            (r.checkpoints?.after_game_entry?.rssKiB ?? NaN)
        ),
        0
      ),
      repeatCloseMinusGameEntryPssKiB: summarizeStats(
        output.runs.map(
          (r) =>
            (r.checkpoints?.after_repeat_close?.pssKiB ?? NaN) -
            (r.checkpoints?.after_game_entry?.pssKiB ?? NaN)
        ),
        0
      ),
    };

    output.memorySummary = {
      byPhase,
      peak: { rss: peakRss, pss: peakPss },
      retention,
      budgetAssessment: {
        capBytes: DECIMAL_SOLO_CAP_BYTES,
        maxPeakRssBytes: peakRss?.maxBytes ?? null,
        medianPeakRssBytes: peakRss?.medianBytes ?? null,
        maxPeakRssUnderCap: peakRss ? peakRss.maxBytes <= DECIMAL_SOLO_CAP_BYTES : null,
        maxPeakHeadroomBytes: peakRss ? DECIMAL_SOLO_CAP_BYTES - peakRss.maxBytes : null,
        medianPeakHeadroomBytes: peakRss ? DECIMAL_SOLO_CAP_BYTES - peakRss.medianBytes : null,
      },
    };

    const reportPath = `${dir}/report.json`;
    if (existsSync(reportPath)) {
      const spikeReport = JSON.parse(readFileSync(reportPath, "utf8"));
      const spikeSoloRssKiB = spikeReport.peaks?.solo?.rssKiB ?? null;
      const spikeSoloPssKiB = spikeReport.peaks?.solo?.pssKiB ?? null;
      output.comparisonToSpikeRun = {
        spikeReportPath: reportPath,
        spikeSoloPeakRssKiB: spikeSoloRssKiB,
        spikeSoloPeakRssBytes: spikeSoloRssKiB !== null ? spikeSoloRssKiB * 1024 : null,
        spikeSoloPeakPssKiB: spikeSoloPssKiB,
        spikeSoloPeakPssBytes: spikeSoloPssKiB !== null ? spikeSoloPssKiB * 1024 : null,
        ordinaryMedianPeakRssKiB: peakRss?.medianKiB ?? null,
        ordinaryMaxPeakRssKiB: peakRss?.maxKiB ?? null,
        ordinaryMedianPeakPssKiB: peakPss?.medianKiB ?? null,
        ordinaryMaxPeakPssKiB: peakPss?.maxKiB ?? null,
        spikeMinusOrdinaryMedianRssBytes:
          spikeSoloRssKiB !== null && peakRss ? (spikeSoloRssKiB - peakRss.medianKiB) * 1024 : null,
        spikeMinusOrdinaryMedianPssBytes:
          spikeSoloPssKiB !== null && peakPss ? (spikeSoloPssKiB - peakPss.medianKiB) * 1024 : null,
      };
    }
  }

  // Strip verbose per-process arrays? Keep compact top-level summary while retaining per-phase totals and process lists in runs.
  writeFileSync(`${dir}/profile-1450.json`, JSON.stringify(output, null, 2));
  console.log("[profile-1450] Saved profile-1450.json, trace-offers-first.json, trace-offers-repeat.json");

  if (output.errors.length) {
    console.error("[profile-1450] ERRORS:", output.errors);
    process.exitCode = 1;
  }
}

try {
  await main();
} catch (error) {
  console.error("[profile-1450] Fatal:", error);
  writeFileSync(`${dir}/profile-1450-error.json`, JSON.stringify({ error: String(error?.stack ?? error) }, null, 2));
  process.exitCode = 1;
}
