// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Looks at every main screen in the sizes that matter and reports what is cut off.
// Usage: node e2e/sizes.mjs [--forced]
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { launch, root, serve, stopServing } from "./app.mjs";

const out = resolve(root, ".fixtures/shots/sizes");
mkdirSync(out, { recursive: true });
const forced = process.argv.includes("--forced");
await serve();
const app = await launch();
const { page } = app;
const cdp = await page.context().newCDPSession(page);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const view = (n) =>
  page
    .getByRole("navigation", { name: "Views" })
    .getByRole("button", { name: new RegExp(`^${n}`) })
    .click();
const search = async (q) => {
  await page.getByRole("combobox", { name: "Search letters" }).fill(q);
  await page.keyboard.press("Enter");
  await wait(400);
};
const SIZES = forced
  ? [["forced", 1440, 900, 1]]
  : [
      ["1024x700", 1024, 700, 1],
      ["1440x900", 1440, 900, 1],
      ["2560x1440", 2560, 1440, 1],
      ["1920x1080-at-150", 1280, 720, 1.5],
      ["1024x700-at-150", 1024, 700, 1.5],
    ];
await page.getByRole("button", { name: "Look around with a sample" }).click();
await page.locator("#letters").waitFor();
await wait(4000);
const SCREENS = {
  letters: async () => {
    await view("Letters");
    await search("subject:rent from:samir");
    await page.locator("#letters [role=option]").nth(1).click();
  },
  year: async () => {
    await page.getByRole("button", { name: "Clear", exact: true }).click();
    await page.getByRole("button", { name: /^2010 / }).click();
    await wait(400);
  },
  risky: async () => {
    await page.getByRole("button", { name: "Clear", exact: true }).click();
    await search("subject:overdue");
    await page.locator("#letters [role=option]").first().click();
  },
  attachments: async () => {
    await view("Attachments");
    await wait(900);
  },
  people: () => view("People"),
  copies: () => view("Copies"),
  missing: async () => {
    await view("Missing");
    await page.getByRole("option").filter({ hasText: "The back wall" }).click();
  },
  evidence: () => view("Evidence"),
  about: async () => {
    await page.keyboard.press("Control+,");
    await page.getByRole("dialog").getByRole("button", { name: "About" }).click();
  },
  export: async () => {
    await page.keyboard.press("Escape");
    await view("Letters");
    await page.locator("#letters").focus();
    await page.keyboard.press("Control+e");
    await page.getByRole("dialog").waitFor();
  },
};
let bad = 0;
if (forced) await page.emulateMedia({ forcedColors: "active" });
for (const [name, width, height, deviceScaleFactor] of SIZES) {
  await cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor, mobile: false });
  await wait(300);
  for (const [screen, go] of Object.entries(SCREENS)) {
    try {
      await go();
    } catch (e) {
      bad++;
      console.log(`${name} ${screen}: ${String(e.message).split("\n")[0]}`);
      await page.screenshot({ path: resolve(root, `.fixtures/size-${name}-${screen}.png`) });
      await page.keyboard.press("Escape");
      continue;
    }
    await wait(350);
    const cut = await page.evaluate(() => {
      const out = [];
      const de = document.documentElement;
      if (de.scrollWidth > innerWidth || de.scrollHeight > innerHeight) out.push("the page itself scrolls");
      for (const e of document.querySelectorAll(
        "button, h1, h2, h3, label, input, select, [role=tab], dt, dd, th",
      )) {
        const r = e.getBoundingClientRect();
        if (!r.width || !r.height || e.closest(".sr-only, [aria-hidden=true], iframe")) continue;
        const label = (e.textContent || e.ariaLabel || e.tagName).slice(0, 40);
        let box = e.parentElement;
        let scrolls = false;
        while (box && !scrolls) {
          const s = getComputedStyle(box);
          scrolls = /auto|scroll/.test(s.overflowX + s.overflowY);
          box = box.parentElement;
        }
        if (!scrolls && (r.right > innerWidth + 1 || r.bottom > innerHeight + 1 || r.left < -1 || r.top < -1))
          out.push(`outside the window: ${label}`);
        const s = getComputedStyle(e);
        if (
          e.tagName === "BUTTON" &&
          e.scrollWidth > e.clientWidth + 2 &&
          s.overflow !== "visible" &&
          !e.matches(".truncate, :has(.truncate)")
        )
          out.push(`text cut: ${label}`);
        if (
          e.tagName === "BUTTON" &&
          !e.classList.contains("row") &&
          r.height > 60 &&
          e.classList.contains("btn")
        )
          out.push(`wrapped button: ${label}`);
      }
      return [...new Set(out)];
    });
    if (cut.length) {
      bad++;
      console.log(`${name} ${screen}:`, cut);
    }
    for (const colorScheme of forced ? ["light"] : ["dark", "light"]) {
      if (!forced) await page.emulateMedia({ colorScheme });
      await wait(120);
      await page.screenshot({ path: resolve(out, `${name}-${screen}-${colorScheme}.png`) });
    }
  }
  await page.keyboard.press("Escape");
  await wait(200);
  await page
    .getByRole("button", { name: "Clear", exact: true })
    .click()
    .catch(() => {});
}
await cdp.send("Emulation.clearDeviceMetricsOverride");
await app.close();
stopServing();
console.log(bad ? `${bad} problems` : "Nothing is cut off");
process.exit(bad ? 1 : 0);
