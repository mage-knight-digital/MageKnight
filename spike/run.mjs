import { chromium } from "playwright-core";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { game } from "./game.mjs";
import { observe } from "./observe.mjs";
import { gpuFacts, drawSheet } from "./gpu.mjs";
import { memory } from "./memory.mjs";

const dir = process.env.OUT ?? "test-results";
mkdirSync(dir, { recursive: true });
const manifest = readFileSync("spike/manifest.json");
const { files, manifestSha256 } = JSON.parse(manifest);
const allowed = new Set(files.map(f => f.path));
const atlas = JSON.parse(readFileSync(process.env.ASSET_ROOT + "/atlas.json"));
const { sheets } = atlas;
const warmedSheets = Object.fromEntries(
  Object.entries(sheets).flatMap(([key, sheet]) =>
    Array.isArray(sheet.parts) && sheet.parts.length > 0
      ? sheet.parts.map((part, index) => [`${key}_${index + 1}`, part])
      : [[key, sheet]]
  )
);
const args = ["--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1"];
if (process.platform === "darwin") args.push("--enable-unsafe-swiftshader", "--use-angle=swiftshader");
const pw = "spike/node_modules/playwright-core/";
const report = {
  sha: execFileSync("git", ["rev-parse","HEAD"]).toString().trim(),
  node: process.version, bun: execFileSync("bun", ["--version"]).toString().trim(),
  playwright: JSON.parse(readFileSync(pw + "package.json")).version,
  chromium: JSON.parse(readFileSync(pw + "browsers.json")).browsers.find(b => b.name === "chromium-headless-shell"),
  manifestSha256, fileSha256: createHash("sha256").update(manifest).digest("hex"),
  count: files.length, bytes: files.reduce((n,f) => n + f.bytes, 0),
  rgbaEstimateBytes: Object.values(warmedSheets).reduce((n,s) => n + s.width*s.height*4, 0),
  games: {}, draws: {}, errors: [],
};
const save = () => writeFileSync(dir + "/report.json", JSON.stringify(report, null, 2));
const viewport = {width:1600, height:1000};

async function play(browser, name, sample) {
  const page = await browser.newPage({ viewport });
  const result = report.games[name] = { assets: [], errors: [] };
  await observe(page, result, sheets, allowed);
  try {
    await game(page, name, result, dir, sample, atlas);
    result.gl = await page.evaluate(gpuFacts);
    if (result.gl.error) throw Error("gl.getError=" + result.gl.error);
    console.log(name, result.ms, result.gl);
    return page;
  } catch (e) {
    await page.screenshot({ path: dir + "/failure.png", timeout: 5000 }).catch(() => {});
    throw e;
  } finally {
    save();
  }
}

async function negative(mode) {
  const browser = await chromium.launch({args});
  try {
    const page = await browser.newPage();
    const result = {assets:[],errors:[]};
    await observe(page, result, sheets, allowed);
    if (mode === "missing") {
      const warning = page.waitForEvent("console", {predicate: m => m.text().includes("Failed to warm sprite sheets:")});
      await page.goto("http://127.0.0.1:4174/");
      await warning;
    } else {
      // A real loss on an isolated canvas must reach the same handler as the game.
      const lost = page.waitForEvent("console", {predicate: m => m.text() === "webglcontextlost"});
      await page.goto("about:blank");
      const probe = await page.evaluate(() => {
        const canvas = document.body.appendChild(document.createElement("canvas"));
        const gl = canvas.getContext("webgl2");
        const max = gl.getParameter(gl.MAX_TEXTURE_SIZE);
        gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
        gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,max+1,1,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
        const error = gl.getError();
        gl.getExtension("WEBGL_lose_context").loseContext();
        return {max, error};
      });
      console.log("oversize", probe);
      await lost;
    }
    if (result.errors.length) process.exitCode = 1;
  } finally {
    await browser.close();
  }
}

async function measure() {
  if (process.platform === "linux") {
    const control = await chromium.launch({args, ignoreDefaultArgs: ["--enable-unsafe-swiftshader"]});
    try {
      const page = await control.newPage();
      page.on("console", message => console.log("control", message.text()));
      report.withoutSwiftShaderFlag = await page.evaluate(() => {
        const gl = document.createElement("canvas").getContext("webgl2");
        if (!gl) return {webgl2: false};
        const debug = gl.getExtension("WEBGL_debug_renderer_info");
        return {webgl2: true, max: gl.getParameter(gl.MAX_TEXTURE_SIZE),
          renderer: debug && gl.getParameter(debug.UNMASKED_RENDERER_WEBGL)};
      });
    } finally { await control.close(); }
  }
  // Keep the drill out of First Recon's process tree and memory baseline.
  const drill = await chromium.launch({args});
  try { await play(drill, "wedge"); } finally { await drill.close(); }
  const server = await chromium.launchServer({args});
  const proc = server.process();
  report.argv = proc.spawnargs;
  try {
    const browser = await chromium.connect(server.wsEndpoint());
    report.version = browser.version();
    const meter = memory(proc.pid, report);
    try {
      meter.sample("idle");
      const first = await play(browser, "first", meter.sample);
      meter.sample("solo");
      meter.phase("two");
      const second = await play(browser, "second");
      for (const page of [first, second]) {
        await page.getByRole("button", { name: "Advanced actions", pressed: true }).waitFor();
        if ((await page.evaluate(gpuFacts)).error) throw Error("Two-context GL error");
      }
      meter.sample("two");
      save();
      await second.close();
      // The UI uses CSS. Isolate potentially invalid GPU uploads from both ordinary runs.
      meter.phase("probe");
      const last = ["advanced_actions_1", "advanced_actions_2"];
      const keys = Object.keys(warmedSheets).filter(key => !last.includes(key)).concat(last.filter(key => key in warmedSheets));
      for (const key of keys) {
        const draw = report.draws[key] = await first.evaluate(drawSheet, {key, sheet:warmedSheets[key]});
        meter.sample();
        console.log(key, draw);
        save();
        if (draw.lost || draw.error || draw.colors < 100) {
          report.errors.push(key + " failed Pixi draw " + JSON.stringify(draw));
          break;
        }
      }
    } finally { meter.stop(); }
  } finally { await server.close(); }
  if (report.peaks) {
    for (const [name, peak] of Object.entries(report.peaks)) {
      const limit = name === "two" ? 8e9 : 4e9;
      if (Math.max(peak.rssKiB,peak.pssKiB)*1024 > limit) report.errors.push(name + " memory exceeded " + limit);
    }
  }
}

if (process.argv[2]) {
  await negative(process.argv[2]);
} else {
  try { await measure(); }
  catch (e) { console.error(e); report.exception = String(e); }
  save();
  writeFileSync(dir + "/trace.json", JSON.stringify([...new Set(Object.values(report.games).flatMap(g => g.assets))].sort()));
  if (report.exception || report.errors.length || Object.values(report.games).some(g => g.errors.length)) {
    console.error("NO-GO", report.exception ?? report.errors, "See report.json for per-game errors");
    process.exitCode = 1;
  }
}
