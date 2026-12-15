import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { release } from "node:os";

const read = file => readFileSync(file, "utf8");
function kib(text, key) {
  const match = text.match(new RegExp(`^${key}:\\s+(\\d+) kB$`, "m"));
  if (!match) throw new Error(`Missing Linux counter: ${key}`);
  return Number(match[1]);
}

function status(pid) {
  try {
    const text = read(`/proc/${pid}/status`);
    return /^State:\s+[ZX]/m.test(text) ? null : text;
  } catch (error) {
    if (error.code === "ENOENT" || error.code === "ESRCH") return null;
    throw error;
  }
}

function snapshot(root) {
  // Index by parent rather than executable name so zygotes and utilities count too.
  const children = new Map();
  for (const pid of readdirSync("/proc").filter(name => /^\d+$/.test(name))) {
    const parent = status(pid)?.match(/^PPid:\s+(\d+)/m)?.[1];
    if (!parent) continue;
    if (!children.has(parent)) children.set(parent, []);
    children.get(parent).push(pid);
  }

  const queue = [String(root)];
  const processes = [];
  let rssKiB = 0, pssKiB = 0;
  for (const pid of queue) {
    queue.push(...(children.get(pid) ?? []));
    const info = status(pid);
    if (!info) {
      if (pid === String(root)) throw new Error("Chromium exited during memory sampling");
      continue;
    }
    try {
      const rss = kib(info, "VmRSS");
      const pss = kib(read(`/proc/${pid}/smaps_rollup`), "Pss");
      const role = read(`/proc/${pid}/cmdline`).match(/--type=([^\0]+)/)?.[1] ?? "browser";
      processes.push({ pid, role, rssKiB: rss, pssKiB: pss });
      rssKiB += rss;
      pssKiB += pss;
    } catch (error) {
      // A utility can exit between status and smaps_rollup. Never count a live process as zero.
      if (pid === String(root) || status(pid)) throw error;
    }
  }
  return { rssKiB, pssKiB, processes };
}

export function memory(pid, report) {
  if (process.platform === "darwin") return { sample() {}, phase() {}, stop() {} };
  const info = read("/proc/meminfo");
  report.runner = {
    os: read("/etc/os-release").match(/^PRETTY_NAME="(.+)"/m)[1],
    kernel: release(),
    nproc: Number(execFileSync("nproc", { encoding: "utf8" })),
    memTotalKiB: kib(info, "MemTotal"),
    memAvailableKiB: kib(info, "MemAvailable"),
  };
  report.checkpoints = {};
  report.peaks = {};
  let phaseName = "solo", failure;
  function sample(label) {
    if (failure) throw failure;
    const tree = snapshot(pid);
    if (label) report.checkpoints[label] = tree;
    const peak = report.peaks[phaseName] ??= { rssKiB: 0, pssKiB: 0, samples: 0 };
    peak.rssKiB = Math.max(peak.rssKiB, tree.rssKiB);
    peak.pssKiB = Math.max(peak.pssKiB, tree.pssKiB);
    peak.samples++;
  }
  const timer = setInterval(() => {
    try { sample(); }
    catch (error) { failure = error; clearInterval(timer); }
  }, 500).unref();
  return {
    sample,
    phase(name) { if (failure) throw failure; phaseName = name; },
    stop() { clearInterval(timer); if (failure) throw failure; },
  };
}
