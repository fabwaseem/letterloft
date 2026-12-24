// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Checks that every source file says who wrote it and under which licence.
// Usage: node tools/headers.mjs, or with --fix to add what is missing.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { extname, join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const LINES = ["SPDX-License-Identifier: AGPL-3.0-only", "Copyright (C) 2026 Waseem Anjum"];
const PLACES = [
  "src",
  "src-tauri/src",
  "src-tauri/tests",
  "src-tauri/examples",
  "src-tauri/build.rs",
  "e2e",
  "tools",
  "vite.config.ts",
];
const slash = (l) => `// ${l}`;
const STYLE = { ".rs": slash, ".ts": slash, ".tsx": slash, ".mjs": slash, ".css": (l) => `/* ${l} */` };

const files = (p) => {
  if (extname(p) in STYLE) return [p];
  if (extname(p)) return [];
  return readdirSync(resolve(root, p), { withFileTypes: true }).flatMap((e) => files(join(p, e.name)));
};
const bad = PLACES.flatMap(files).filter((f) => {
  const text = readFileSync(resolve(root, f), "utf8");
  const start = text.startsWith("#!") ? text.indexOf("\n") + 1 : 0;
  const head = LINES.map((l) => `${STYLE[extname(f)](l)}\n`).join("");
  if (text.startsWith(head, start)) return false;
  if (process.argv.includes("--fix"))
    writeFileSync(resolve(root, f), text.slice(0, start) + head + text.slice(start));
  return true;
});
if (process.argv.includes("--fix")) console.log(`Added to ${bad.length} files`);
else if (bad.length) {
  console.error(`Without a licence header:\n${bad.join("\n")}`);
  process.exit(1);
} else console.log("Every source file has its licence header");
