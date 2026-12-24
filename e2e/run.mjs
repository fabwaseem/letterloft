// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// End-to-end checks of the real app. Usage: node e2e/run.mjs [part of a test name] [--shots]
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { resolve } from "node:path";
import { inflateRawSync } from "node:zlib";
import { dir, launch, pick, root, serve, stopServing } from "./app.mjs";

const shots = process.argv.includes("--shots");
const only = process.argv.slice(2).find((a) => !a.startsWith("--"));
const tests = [];
const test = (name, go) => tests.push([name, go]);
let app;
let page;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const file = (n) => resolve(dir, n);
async function tabTo(name) {
  for (let i = 0; i < 40; i++) {
    await page.keyboard.press("Tab");
    if (await page.evaluate((n) => document.activeElement?.textContent?.includes(n), name)) return;
  }
  throw new Error(`The Tab key never reached ${name}`);
}
const SHOTS = resolve(root, ".fixtures/shots");
const PUBLISHED = resolve(root, ".fixtures/published");
/** The sample as a file of its own, taken out of the zip it ships in. */
const samplePst = () => {
  const to = file("Harbour Street Bakery.pst");
  if (existsSync(to)) return to;
  const z = readFileSync(resolve(root, "src-tauri/sample/sample.zip"));
  // A zip with one file: the list at its end says where that starts and how long it is.
  const at = z.lastIndexOf(Buffer.from("PK\x01\x02", "latin1"));
  const start = z.readUInt32LE(at + 42);
  const from = start + 30 + z.readUInt16LE(start + 26) + z.readUInt16LE(start + 28);
  writeFileSync(to, inflateRawSync(z.subarray(from, from + z.readUInt32LE(at + 20))));
  return to;
};
const sha = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");

/* A server that no letter may ever reach. */
const hits = [];
const canary = createServer((q, r) => {
  hits.push(q.url);
  r.end("x");
});
await new Promise((r) => canary.listen(0, "127.0.0.1", r));
const evil = `http://127.0.0.1:${canary.address().port}`;

const axe = readFileSync(resolve(root, "node_modules/axe-core/axe.min.js"), "utf8");
const barriers = new Map();
async function check(name) {
  if (!(await page.evaluate(() => "axe" in window))) await page.evaluate(axe);
  const found = await page.evaluate(async () => {
    const r = await window.axe.run(
      // The letters themselves are other people's design; the frame around them is ours.
      { exclude: ["iframe"] },
      { runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"], iframes: false },
    );
    return r.violations.map((v) => [
      v.id,
      v.nodes.length,
      v.nodes[0].html.slice(0, 160),
      v.nodes[0].failureSummary,
    ]);
  });
  for (const [id, n, html, why] of found) barriers.set(`${id}: ${html}`, `${name}, ${n} places. ${why}`);
}
/** One picture in each theme, and an accessibility check of both. */
async function shot(name) {
  if (!shots) return;
  mkdirSync(SHOTS, { recursive: true });
  for (const colorScheme of ["dark", "light"]) {
    await page.emulateMedia({ colorScheme });
    await wait(350);
    await page.screenshot({ path: resolve(SHOTS, `${name}-${colorScheme}.png`) });
    await check(`${name} in ${colorScheme}`);
  }
}
const button = (name, o = {}) => page.getByRole("button", { name, ...o });
const choice = (text) => page.locator("[role=radiogroup] label, fieldset label").filter({ hasText: text });
const dialog = () => page.getByRole("dialog").last();
const status = () => page.locator("footer").last().innerText();
const says = async (t, ms = 30_000) => {
  const end = Date.now() + ms;
  let s = "";
  while (Date.now() < end) {
    s = await status();
    if (t instanceof RegExp ? t.test(s) : s.includes(t)) return s;
    await wait(80);
  }
  throw new Error(`The status bar says ${JSON.stringify(s)}, not ${t}`);
};
const until = async (what, f, ms = 15_000) => {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f().catch(() => undefined);
    if (v) return v;
    if (Date.now() > end) throw new Error(`Never happened: ${what}`);
    await wait(80);
  }
};
const view = (n) =>
  page
    .getByRole("navigation", { name: "Views" })
    .getByRole("button", { name: new RegExp(`^${n}`) })
    .click();
const box = () => page.getByRole("combobox", { name: "Search letters" });
const found = () => page.getByRole("region", { name: "Letters found" });
async function search(q) {
  await box().fill(q);
  await box().press("Enter");
  await wait(250);
}
const total = (re) => until(`${re} in the list`, async () => re.test(await found().innerText()));
const openFirst = () => page.locator("#letters [role=option]").first().click();
const reader = () => page.locator("article").first();
const list = (d) => readdirSync(d, { recursive: true }).map(String).sort();
const newest = (d, start) =>
  resolve(
    d,
    readdirSync(d)
      .filter((x) => x.startsWith(start))
      .sort((a, b) => statSync(resolve(d, b)).mtimeMs - statSync(resolve(d, a)).mtimeMs)[0],
  );
const invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const open = async (path) => {
  pick(path);
  await page.keyboard.press("Control+o");
};
const letter = (o) =>
  `From x@y Mon May  4 09:00:00 2009\nFrom: ${o.from ?? "Eve <eve@evil.example>"}\nTo: You <you@home.example>\nDate: ${o.date ?? "Mon, 4 May 2009 09:00:00 +0000"}\nMessage-ID: <${o.id}@evil.example>\nSubject: ${o.subject}\nMIME-Version: 1.0\nContent-Type: ${o.type ?? "text/html"}; charset=utf-8\n\n${o.body}\n\n`;

/* ---------------------------------------------------------------------------------------- */

test("first run leads to a letter in one click", async () => {
  await page.getByText("Look around with a sample").waitFor();
  await shot("01-welcome");
  const t = Date.now();
  // The first minute needs no mouse.
  await tabTo("Look around with a sample");
  await page.keyboard.press("Enter");
  await page.locator("#letters").waitFor();
  assert.ok(Date.now() - t < 5000, "sample opens fast");
  await total(/1,061 letters/);
  await openFirst();
  await reader().waitFor();
  await until("attachment words are read", async () => !/Reading/.test(await status()), 90_000);
  await shot("02-letters");
});

test("the keyboard alone reaches everything, and focus can be seen", async () => {
  const seen = [];
  const dim = [];
  await page.locator("body").press("Control+1");
  for (let i = 0; i < 90; i++) {
    await page.keyboard.press("Tab");
    const f = await page.evaluate(() => {
      const e = document.activeElement;
      if (!e || e === document.body || e.tagName === "IFRAME") return null;
      // Some rows and labels show the focus of the control inside them.
      let ring = false;
      for (let x = e, n = 0; x && n < 4 && !ring; x = x.parentElement, n++) {
        const s = getComputedStyle(x);
        ring = s.outlineStyle !== "none" && Number.parseFloat(s.outlineWidth) >= 1;
      }
      for (const x of e.querySelectorAll('[aria-selected="true"]'))
        if (getComputedStyle(x).outlineStyle !== "none") ring = true;
      return { name: `${e.tagName} ${(e.ariaLabel ?? e.textContent ?? "").trim().slice(0, 40)}`, ring };
    });
    if (!f) continue;
    if (seen.includes(f.name) && f.name === seen[0]) break;
    seen.push(f.name);
    if (!f.ring) dim.push(f.name);
  }
  for (const n of [
    "Letters",
    "Missing",
    "Evidence",
    "Search letters",
    "Settings",
    "Order",
    "Open an archive",
  ])
    assert.ok(
      seen.some((s) => s.includes(n)),
      `${n} not reached: ${seen.join(" | ")}`,
    );
  assert.deepEqual(dim, []);
  await page.locator("#search-help").waitFor({ state: "detached" });
  await box().focus();
  await page.keyboard.press("ArrowDown");
  assert.equal(await page.evaluate(() => document.activeElement?.closest("#search-help") !== null), true);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  // Into the letter, and out again.
  await page.locator("#letters").focus();
  await page.keyboard.press("Home");
  await page.keyboard.press("Enter");
  await until("focus in the letter", () => page.evaluate(() => document.activeElement?.id === "letter"));
  await page.keyboard.press("Control+5");
  await page.getByRole("heading", { name: "5 missing letters" }).waitFor();
  await page.getByRole("listbox", { name: "Missing letters" }).focus();
  await page.keyboard.press("ArrowDown");
  await page.getByRole("heading", { name: "Flour for the start of March 2008" }).waitFor();
  await page.keyboard.press("Control+1");
});

test("shelf opens a year and a month", async () => {
  await button(/^2010 /).click();
  await total(/154 letters in 2010/);
  await button(/^Mar /).first().click();
  await total(/16 letters/);
  await shot("03-year");
  await found().getByRole("button", { name: "Clear" }).click();
  await total(/1,061 letters/);
});

test("search by words, people, date, folder and attachment", async () => {
  for (const [q, n] of [
    ["sourdough OR sour", 1],
    ["from:samir wall", 3],
    ["from:grace year:2008", 5],
    ['folder:"Inbox/Premises"', 5],
    ["type:pdf", 3],
    ["has:risk", 1],
  ]) {
    await search(q);
    const t = await until(q, async () => {
      const m = /([\d,]+) letters?/.exec(await found().innerText());
      return m && Number(m[1].replace(",", ""));
    });
    assert.ok(t >= n, `${q} found ${t}`);
  }
  // Words that stand only inside an attached document.
  await search("chimney type:document");
  await total(/\d+ letters?/);
  await openFirst();
  await shot("04-search");
  await search("nothingcanmatchthis");
  await page.getByText("No letters match").waitFor();
  await shot("05-no-results");
  await button("Show all letters").click();
  await total(/1,061 letters/);
});

test("searches are saved, used and deleted with undo", async () => {
  await search("from:samir wall");
  await button("Save this search").click();
  await dialog().getByRole("textbox").fill("The wall");
  await shot("06-save-search");
  await dialog().getByRole("button", { name: /Save/ }).click();
  await says("The search is in the list");
  await button("Clear search").click();
  await page.getByRole("navigation", { name: "Archives and folders" }).getByText("The wall").click();
  await total(/\d letters/);
  await button("Clear search").click();
});

test("keyboard moves through letters, stars and conversations", async () => {
  await page.locator("#letters").focus();
  await page.keyboard.press("Home");
  const a = await reader().locator("h1").innerText();
  await page.keyboard.press("ArrowDown");
  await until("another letter", async () => (await reader().locator("h1").innerText()) !== a);
  await page.keyboard.press("s");
  await reader().getByRole("button", { name: "Remove star" }).waitFor();
  await page.keyboard.press("s");
  await says("Star removed");
  await page.locator("footer").last().getByRole("button", { name: "Undo" }).click();
  await reader().getByRole("button", { name: "Remove star" }).waitFor();
  await button("Group into conversations").click();
  await total(/conversations/);
  await shot("07-conversations");
  await button("Show every letter").click();
  await page.keyboard.press("Control+k");
  await dialog().getByRole("combobox").fill("Recipes");
  await shot("08-palette");
  await page.keyboard.press("Enter");
  await total(/Recipes/);
  await found().getByRole("button", { name: "Clear" }).click();
  await page.locator("#letters").focus();
  await page.keyboard.press("?");
  await page.getByText("Keyboard shortcuts").waitFor();
  await shot("09-shortcuts");
  await page.keyboard.press("Escape");
});

test("a risky letter is shown without danger", async () => {
  await search("subject:overdue");
  await openFirst();
  await reader().getByText("Invoice.pdf.exe").first().waitFor();
  await shot("10-risky");
  await reader().getByText("Invoice.pdf.exe").first().click();
  await wait(300);
  if (await page.getByRole("dialog").count()) {
    await shot("11-risky-file");
    await page.keyboard.press("Escape");
  }
  const frame = page.frameLocator("article iframe");
  await frame.locator("a").first().click();
  await dialog().getByText("203.0.113.9").first().waitFor();
  await shot("12-link");
  await dialog().getByRole("button", { name: "Cancel" }).click();
  await button("Clear search").click();
});

test("source and checksum of a letter", async () => {
  await openFirst();
  await page.locator("#letters").focus();
  await page.keyboard.press("Control+u");
  await dialog()
    .getByText(/SHA-256/)
    .first()
    .waitFor();
  await shot("13-source");
  await dialog().getByRole("button", { name: "Copy source" }).click();
  assert.match(await page.evaluate(() => window.__copied), /Subject:/);
  await page.keyboard.press("Escape");
});

test("missing letters are listed and read from quotes", async () => {
  await view("Missing");
  await page.getByRole("heading", { name: "5 missing letters" }).waitFor();
  await page.getByRole("option").filter({ hasText: "The back wall" }).click();
  await page.getByText("came to 3,800 and is paid").waitFor();
  await shot("14-missing");
  await button("Copy the text").click();
  assert.match(await page.evaluate(() => window.__copied), /1,900 by the end of November/);
  await page.getByRole("searchbox", { name: "Find among missing letters" }).fill("grace");
  await page.getByRole("heading", { name: "1 missing letter" }).waitFor();
  await page.getByRole("searchbox", { name: "Find among missing letters" }).fill("");
  await page.getByRole("option").filter({ hasText: "The back wall" }).click();
  await button("Open the letter that quotes it").click();
  await reader().getByText("none of the open archives has").waitFor();
  await shot("15-missing-notice");
  await button("Read what is left of it").click();
  await page.getByText("Read from a quote").waitFor();
});

test("changed quotes are shown word by word", async () => {
  await choice("Changed quotes").click();
  await shot("16-quotes-before");
  await button("Compare all quotes").click();
  await page.getByText("mine to repair, I will").first().waitFor();
  assert.ok(await page.getByText("yours to repair, please").first().isVisible());
  await says("quotes compared");
  await shot("17-quotes");
});

test("attachments are searched, previewed and opened as copies", async () => {
  await view("Attachments");
  const grid = page.getByRole("grid", { name: "Attachments" });
  await grid.waitFor();
  await wait(1500);
  await shot("18-attachments");
  await page
    .getByRole("textbox", { name: "Search attachments" })
    .or(page.getByRole("searchbox", { name: "Search attachments" }))
    .first()
    .fill("lease");
  await until("fewer tiles", async () => (await grid.getByRole("gridcell").count()) < 12);
  await grid.getByRole("button").first().click();
  await dialog().waitFor();
  await wait(700);
  await shot("19-preview");
  await dialog().getByRole("button", { name: "Open a copy" }).click();
  await page.keyboard.press("Escape");
  await page
    .getByRole("textbox", { name: "Search attachments" })
    .or(page.getByRole("searchbox", { name: "Search attachments" }))
    .first()
    .fill("");
});

test("people, times and copies", async () => {
  await view("People");
  await page.getByRole("list", { name: "People" }).waitFor();
  await wait(400);
  await shot("20-people");
  await page
    .getByRole("textbox", { name: "Only letters with these words" })
    .or(page.getByRole("searchbox", { name: "Only letters with these words" }))
    .first()
    .fill("flood");
  await wait(700);
  assert.ok((await page.getByRole("listitem").count()) < 14);
  await page
    .getByRole("textbox", { name: "Only letters with these words" })
    .or(page.getByRole("searchbox", { name: "Only letters with these words" }))
    .first()
    .fill("");
  await view("Copies");
  await page
    .getByText(/extra cop/)
    .first()
    .waitFor();
  await shot("21-copies");
});

test("exports in four formats", async () => {
  const out = file("export");
  mkdirSync(out, { recursive: true });
  pick(out);
  for (const f of ["PDF", "EML", "MBOX", "CSV"]) {
    await search("from:samir");
    await page.locator("#letters").focus();
    await page.keyboard.press("Control+a");
    await page.keyboard.press("Control+e");
    await dialog().getByText(f, { exact: true }).click();
    if (f === "PDF") {
      await dialog().getByRole("button", { name: "Choose", exact: true }).click();
      await shot("25-export");
    }
    await dialog()
      .getByRole("button", { name: `Export as ${f}` })
      .click();
    await says(/letters? saved/);
    await page
      .locator("footer")
      .last()
      .getByRole("button", { name: "Dismiss" })
      .click()
      .catch(() => {});
  }
  const all = list(out);
  for (const end of [".pdf", ".eml", ".mbox", ".csv"])
    assert.ok(
      all.some((x) => x.endsWith(end)),
      `${end} in ${all.slice(0, 9)}`,
    );
  await button("Clear search").click();
});

test("attachments are saved in bulk", async () => {
  const out = file("files");
  mkdirSync(out, { recursive: true });
  pick(out);
  await view("Attachments");
  await wait(600);
  await button(/^Save (all|\d)/).click();
  await says(/attachments? saved|could not be saved/, 60_000);
  assert.ok(list(out).length > 50, String(list(out).length));
});

test("a case is filled, completed and packed", async () => {
  await view("Evidence");
  await shot("22-no-cases");
  await view("Letters");
  const out = file("case");
  mkdirSync(out, { recursive: true });
  pick(out);
  await view("Letters");
  await search("subject:rent from:samir");
  await openFirst();
  await reader().getByRole("button", { name: "Add to a case" }).click();
  await dialog().getByLabel("Name of the case").fill("Whitfield and Haddad, back wall");
  await dialog().getByLabel("Reference").fill("2011/17");
  await dialog().getByLabel("Prepared by").fill("Test");
  await dialog().getByLabel("Before page numbers").fill("WALL-");
  await shot("26-add-to-case");
  await dialog().getByRole("button", { name: "Add to the case" }).click();
  await says("added with checksums");
  await view("Evidence");
  await choice("Gaps").click();
  await page.getByText("not in the case yet").waitFor();
  await shot("27-case-gaps");
  await button(/^Add (it|them)$/).click();
  await page.getByText("The case has every letter there is").waitFor();
  await choice("Letters").first().click();
  await page
    .getByRole("textbox", { name: /^Note on/ })
    .first()
    .fill("Says who repairs the wall.");
  await page.keyboard.press("Tab");
  await shot("28-case");
  await button("Make the package").click();
  await says(/letters? saved/, 60_000);
  const made = newest(out, "Evidence");
  const all = list(made);
  for (const n of [
    "Report.pdf",
    "Pages.pdf",
    "Checksums.txt",
    "Log.csv",
    "Letters.csv",
    "Missing letters.csv",
  ])
    assert.ok(all.includes(n), `${n} in ${all}`);
  for (const l of readFileSync(resolve(made, "Checksums.txt"), "utf8").trim().split("\n")) {
    const [h, n] = l.trim().split(" *");
    assert.equal(sha(resolve(made, n)), h, n);
  }
  assert.ok(!/certified/i.test(await page.locator("body").innerText()));
  await button("Check archives").click();
  await says("Every archive is the same");
  await choice("Log").click();
  await shot("29-case-log");
  await choice("Archives").click();
  await shot("30-case-archives");
});

test("missing letters are saved, and found in a second archive", async () => {
  const out = file("missing");
  mkdirSync(out, { recursive: true });
  pick(out);
  await view("Missing");
  await button("Save as PDF and CSV").click();
  await says("5 missing letters saved");
  assert.deepEqual(list(newest(out, "Missing")), ["Missing letters.csv", "Missing letters.pdf"]);
  // The other side of the conversation turns up.
  await view("Letters");
  pick(resolve(root, "src-tauri/tests/data/lost"));
  await button("Open an archive").click();
  await page.getByRole("menuitem", { name: /folder/i }).click();
  await until("both archives are open", async () => /1,066 letters/.test(await status()), 40_000);
  // The sample steps aside once real mail is open, so the bakery is opened again as mail.
  await open(samplePst());
  await says("letters that your other archives were missing", 60_000);
  await page.locator("footer").last().getByRole("button", { name: "See them" }).click();
  await page.getByText("the archive you added last").waitFor();
  await shot("31-found-again");
  await page.getByRole("heading", { name: "No letter is missing" }).waitFor();
  await choice("Missing letters").click();
  await shot("31-nothing-missing");
  await view("Letters");
  await shot("32-two-archives");
});

test("hostile letters reach nothing and run nothing", async () => {
  const bad = [
    `<script>window.top.__ran=1;fetch('${evil}/fetch')</script><img src="${evil}/img.png"><img src=x onerror="window.top.__ran=1">`,
    `<style>@import '${evil}/i.css';body{background:url(${evil}/bg)}@font-face{font-family:x;src:url(${evil}/f)}p{font-family:x}</style><p>x</p>`,
    `<svg onload="window.top.__ran=1"><image href="${evil}/svg"/></svg><iframe src="${evil}/frame"></iframe><object data="${evil}/o"></object>`,
    `<meta http-equiv=refresh content="0;url=${evil}/refresh"><link rel=stylesheet href="${evil}/css"><base href="${evil}/">`,
    `<form action="${evil}/form"><input autofocus onfocus="window.top.__ran=1"><button>x</button></form><video src="${evil}/v" poster="${evil}/p" autoplay></video>`,
    `<table background="${evil}/t"><tr><td style="background-image:image-set('${evil}/s' 1x)">x</td></tr></table><img srcset="${evil}/2x 2x"><link rel=preconnect href="${evil}">`,
    `<div style="position:fixed;inset:0;background:red;z-index:9999">Your session has ended</div><a href="javascript:window.top.__ran=1">click</a>`,
  ];
  writeFileSync(
    file("hostile.mbox"),
    bad.map((b, i) => letter({ id: `h${i}`, subject: `Hostile ${i}`, body: b })).join(""),
  );
  await view("Letters");
  await open(file("hostile.mbox"));
  await until("hostile archive", async () =>
    (await invoke("library", {})).archives.some((a) => a.name === "hostile" && a.letters === bad.length),
  );
  for (let i = 0; i < bad.length; i++) {
    await search(`subject:"Hostile ${i}"`);
    await openFirst();
    await until(`letter ${i}`, async () => (await reader().locator("h1").innerText()) === `Hostile ${i}`);
    await wait(250);
    for (const a of (await page.frames()[1]?.locator("a").all()) ?? []) {
      await a.click({ timeout: 800 }).catch(() => {});
      if (await page.getByRole("dialog").count()) await page.keyboard.press("Escape");
    }
  }
  await shot("33-hostile");
  await wait(600);
  assert.equal(await page.evaluate(() => window.__ran), undefined);
  assert.deepEqual(hits, []);
  await button("Clear search").click();
});

test("damaged and foreign files are reported honestly", async () => {
  const half = readFileSync(samplePst());
  writeFileSync(file("cut.pst"), half.subarray(0, Math.floor(half.length * 0.6)));
  writeFileSync(file("not mail.pst"), "This is no archive.");
  await open(file("not mail.pst"));
  await says(/not mail\.pst/);
  await shot("34-not-an-archive");
  await open(file("cut.pst"));
  await wait(2500);
  await shot("35-damaged");
  const lib = await invoke("library", {});
  const cut = lib.archives.find((a) => a.path.endsWith("cut.pst"));
  assert.ok(cut && (cut.problems > 0 || cut.status.stage === "failed"), JSON.stringify(cut));
  await page.evaluate(() => {});
});

// Only runs where these files are, see docs/DEVELOPMENT.md. They are never in the repository.
test("published archives open and stay unchanged", async () => {
  for (const [p, n] of [
    ["pstx/enron.pst", 71],
    ["pstx/test.ost", 183],
    ["tika/testMBOX_complex.mbox", 1],
    ["tika/testMSG_forwarded.msg", 1],
  ]) {
    const path = resolve(PUBLISHED, p);
    if (!existsSync(path)) continue;
    const before = [sha(path), statSync(path).mtimeMs];
    await open(path);
    const a = await until(
      p,
      async () => {
        const l = await invoke("library", {});
        const a = l.archives.find((x) => x.path.replaceAll("\\", "/").endsWith(p.split("/")[1]));
        return a && ["ready", "attachments"].includes(a.status.stage) && a;
      },
      40_000,
    );
    assert.ok(a.letters >= n, `${p}: ${a.letters}`);
    assert.deepEqual([sha(path), statSync(path).mtimeMs], before);
  }
  await view("Missing");
  await wait(1200);
  await shot("36-enron-missing");
});

test("printing makes a whole page", async () => {
  await view("Letters");
  await openFirst();
  const pages = page.waitForEvent("frameattached", { timeout: 8000 });
  await page.evaluate(() => {
    // The dialog of Windows would wait for a person.
    const o = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, "contentWindow");
    Object.defineProperty(HTMLIFrameElement.prototype, "contentWindow", {
      configurable: true,
      get() {
        const w = o.get.call(this);
        if (this.title === "Page to print" && w) {
          w.print = () => {
            window.__printed = w.document.body.textContent;
            w.dispatchEvent(new Event("afterprint"));
          };
        }
        return w;
      },
    });
  });
  await reader().getByRole("button", { name: "Print" }).click();
  await pages;
  await until("printed", () => page.evaluate(() => window.__printed));
  assert.match(await page.evaluate(() => window.__printed), /From/);
  // The page is put away, so that the next one can be printed.
  await page.locator('iframe[title="Page to print"]').waitFor({ state: "detached" });
  await page.evaluate(() => {
    window.__printed = undefined;
  });
  await reader().getByRole("button", { name: "Print" }).click();
  await until("printed again", () => page.evaluate(() => window.__printed));
});

test("settings, data export and removing an archive", async () => {
  await page.keyboard.press("Control+,");
  await dialog().waitFor();
  await shot("37-settings");
  await dialog().getByText("Dark", { exact: true }).click();
  assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), "dark");
  await dialog()
    .getByText(/^Like the system/)
    .first()
    .click();
  for (const [n, s] of [
    ["Reading and printing", "38-settings-reading"],
    ["Your data", "39-settings-data"],
    ["About", "40-about"],
  ]) {
    await dialog().getByRole("button", { name: n }).click();
    await wait(150);
    await shot(s);
  }
  await dialog().getByRole("button", { name: "Free software and its licences" }).click();
  await page.getByText("built with", { exact: false }).first().waitFor();
  assert.match(await dialog().locator("pre").innerText(), /ammonia[\s\S]*Permission is hereby granted/);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+,");
  await dialog().getByRole("button", { name: "Your data" }).click();
  pick(file("own.json"));
  await dialog().getByRole("button", { name: "Export my data" }).click();
  await until("own data", async () => existsSync(file("own.json")));
  assert.ok(JSON.parse(readFileSync(file("own.json"), "utf8")));
  await page.keyboard.press("Escape");
});

test("the same state is back after a restart", async () => {
  const open = (await invoke("library", {})).archives.length;
  await app.close();
  const before = app.problems;
  app = await launch({ fresh: false });
  page = app.page;
  app.problems.push(...before);
  await page.locator("#letters").waitFor();
  const lib = await invoke("library", {});
  assert.equal(lib.archives.length, open);
  await view("Evidence");
  await page.getByText("Whitfield and Haddad, back wall").first().waitFor();
});

/* ---------------------------------------------------------------------------------------- */

await serve();
app = await launch();
page = app.page;
let failed = 0;
const begun = Date.now();
for (const [name, go] of tests) {
  // Later tests build on the sample, so that one always runs.
  if (only && !name.includes(only) && !name.includes("first run")) continue;
  const t = Date.now();
  try {
    await go();
    console.log(`ok    ${name} (${((Date.now() - t) / 1000).toFixed(1)} s)`);
  } catch (e) {
    failed++;
    console.log(
      `FAIL  ${name}\n      ${String(e.message ?? e)
        .split("\n")
        .slice(0, 6)
        .join("\n      ")}`,
    );
    mkdirSync(resolve(root, ".fixtures/fail"), { recursive: true });
    await page
      .screenshot({ path: resolve(root, ".fixtures/fail", `${name.replace(/\W+/g, "-")}.png`) })
      .catch(() => {});
    for (
      let i = 0;
      i < 3 &&
      (await page
        .getByRole("dialog")
        .count()
        .catch(() => 0));
      i++
    )
      await page.keyboard.press("Escape");
  }
}
// Chromium says this once for the print page, whose sandbox allows no scripts. That is intended.
const odd = app.problems.filter((p) => !/Blocked script execution in 'about:srcdoc'/.test(p));
if (odd.length) console.log("Console errors:", odd.slice(0, 8));
for (const [k, v] of barriers)
  console.log(`Barrier  ${k}\n         ${v.replaceAll("\n", " ").slice(0, 420)}`);
await app.close().catch((e) => {
  failed++;
  console.log(String(e));
});
canary.close();
stopServing();
console.log(`${failed ? `${failed} failed` : "All passed"} in ${Math.round((Date.now() - begun) / 1000)} s`);
process.exit(failed || odd.length ? 1 : 0);
