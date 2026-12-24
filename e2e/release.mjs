// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// The release build: its strict content policy, its fonts, hostile letters, a sudden end while reading,
// start time and memory at rest. Usage: node e2e/release.mjs
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { resolve } from "node:path";
import { chromium } from "@playwright/test";

const root = resolve(import.meta.dirname, "..");
const dir = resolve(root, ".fixtures/release");
const PORT = 9348;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(dir, { recursive: true, force: true });
mkdirSync(dir, { recursive: true });
const hits = [];
const canary = createServer((q, r) => {
  hits.push(q.url);
  r.end("x");
});
await new Promise((r) => canary.listen(0, "127.0.0.1", r));
const evil = `http://127.0.0.1:${canary.address().port}`;

const MEMORY = `$all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId; $ids = @(PID)
do { $n = $ids.Count; $ids += @($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object ProcessId) } while ($ids.Count -gt $n)
$p = Get-Process -Id $ids
'{0:N0} MB private, {1:N0} MB working set, {2} processes' -f (($p | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB), (($p | Measure-Object WorkingSet64 -Sum).Sum / 1MB), $ids.Count`;

async function start(folder, ...args) {
  const started = Date.now();
  const child = spawn(resolve(root, "src-tauri/target/release/letterloft.exe"), args, {
    stdio: "ignore",
    env: {
      ...process.env,
      LETTERLOFT_DATA_DIR: resolve(dir, folder),
      WEBVIEW2_USER_DATA_FOLDER: resolve(dir, "webview"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --disable-features=CalculateNativeWinOcclusion`,
    },
  });
  let page;
  for (let i = 0; !page && i < 200; i++) {
    await wait(200);
    const browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`).catch(() => null);
    page = browser
      ?.contexts()[0]
      ?.pages()
      .find((p) => p.url().includes("tauri.localhost"));
  }
  assert.ok(page, "the app did not open");
  page.setDefaultTimeout(15_000);
  await page.getByRole("button", { name: "Settings" }).first().waitFor({ timeout: 60_000 });
  const painted = await page.evaluate(
    () =>
      performance.timeOrigin + (performance.getEntriesByName("first-contentful-paint")[0]?.startTime ?? 0),
  );
  return { child, page, first: Math.round(painted - started) };
}
const stop = async ({ child }) => {
  child.kill();
  await wait(1500);
};

try {
  const letters = [
    `<script>window.top.__ran=1;fetch('${evil}/a')</script><img src="${evil}/b.png"><img src=x onerror="window.top.__ran=1">`,
    `<style>@import '${evil}/c.css';body{background:url(${evil}/d)}</style><iframe src="${evil}/e"></iframe><p>x</p>`,
    `<meta http-equiv=refresh content="0;url=${evil}/f"><form action="${evil}/g"><button>x</button></form>`,
  ];
  writeFileSync(
    resolve(dir, "hostile.mbox"),
    letters
      .map(
        (b, i) =>
          `From x@y Mon May  4 09:00:00 2009\nFrom: Eve <eve@evil.example>\nTo: You <you@home.example>\nDate: Mon, 4 May 2009 09:0${i}:00 +0000\nMessage-ID: <h${i}@evil.example>\nSubject: Hostile ${i}\nContent-Type: text/html; charset=utf-8\n\n${b}\n\n`,
      )
      .join(""),
  );
  let app = await start("data", resolve(dir, "hostile.mbox"));
  const problems = [];
  app.page.on("console", (m) => m.type() === "error" && problems.push(m.text()));
  app.page.on("pageerror", (e) => problems.push(String(e)));
  const rows = app.page.locator("#letters [role=option]");
  for (let i = 0; i < letters.length; i++) {
    await rows.nth(i).click();
    await app.page.locator("article h1").first().waitFor();
    await wait(400);
  }
  assert.equal(await rows.count(), 3);
  assert.equal(await app.page.evaluate(() => window.__ran), undefined);
  assert.deepEqual(hits, []);
  const fonts = await app.page.evaluate(() =>
    [...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family),
  );
  assert.ok(fonts.some((f) => /Cabin/.test(f)) && fonts.some((f) => /Lora/.test(f)), `fonts: ${fonts}`);
  assert.equal(
    await app.page.evaluate(() =>
      fetch("https://example.com").then(
        () => "reached",
        () => "refused",
      ),
    ),
    "refused",
  );
  assert.ok(
    problems.length > 0 && problems.every((p) => /example\.com|Failed to fetch/.test(p)),
    problems.join("\n"),
  );
  await app.page.screenshot({ path: resolve(dir, "release.png") });
  await stop(app);
  console.log("Hostile letters stay harmless under the release policy, and the fonts are there");

  for (let run = 1; run <= 4; run++) {
    app = await start("empty");
    await wait(6000);
    const mb = execFileSync(
      "pwsh",
      ["-NoProfile", "-Command", MEMORY.replace("PID", String(app.child.pid))],
      {
        encoding: "utf8",
      },
    );
    console.log(`start ${run}: first content after ${app.first} ms, at rest ${mb.trim()}`);
    await stop(app);
  }
} finally {
  canary.close();
}
process.exit(0);
