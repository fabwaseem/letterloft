// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Writes public/third-party.txt: every library that ships in the app, with its licence texts.
// Usage: node tools/notices.mjs
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const systems = [
  "x86_64-pc-windows-msvc",
  "x86_64-unknown-linux-gnu",
  "x86_64-apple-darwin",
  "aarch64-apple-darwin",
];
const run = (cmd, args, cwd) =>
  execFileSync(cmd, args, { cwd, encoding: "utf8", maxBuffer: 1 << 28, shell: cmd === "pnpm" });
const textsOf = (dir) =>
  readdirSync(dir)
    .filter(
      (f) =>
        /^(licen[cs]e|copying|notice|copyright|unlicense|ofl)/i.test(f) && !/\.(rs|js|json|toml)$/i.test(f),
    )
    .flatMap((f) => {
      try {
        return [readFileSync(resolve(dir, f), "utf8").replaceAll("\r\n", "\n").trim()];
      } catch {
        return [];
      }
    });
const list = [];

const meta = JSON.parse(run("cargo", ["metadata", "--format-version", "1"], resolve(root, "src-tauri")));
const ships = new Set(
  systems.flatMap((s) =>
    run(
      "cargo",
      ["tree", "-e", "normal", "--target", s, "--prefix", "none", "-f", "{p}"],
      resolve(root, "src-tauri"),
    )
      .split("\n")
      .map((l) => l.replace(/ \(.*$/, "").trim()),
  ),
);
for (const p of meta.packages) {
  if (p.name === "letterloft" || !ships.has(`${p.name} v${p.version}`)) continue;
  list.push({
    name: `${p.name} ${p.version}`,
    licence: p.license ?? "see text",
    where: p.repository ?? "",
    texts: textsOf(dirname(p.manifest_path)),
    by: p.authors.join(", "),
  });
}
for (const [licence, packages] of Object.entries(
  JSON.parse(run("pnpm", ["licenses", "list", "--prod", "--json"], root)),
))
  for (const p of packages)
    for (const [i, dir] of p.paths.entries())
      list.push({
        name: `${p.name} ${p.versions[i] ?? p.versions[0]}`,
        licence,
        where: p.homepage ?? "",
        texts: existsSync(dir) ? textsOf(dir) : [],
      });

// A few packages name their licence without a copy of it.
const mit = readFileSync(resolve(root, "tools/mit.txt"), "utf8").trim();
const shared = (kind) => list.find((p) => p.licence === kind && p.texts.length)?.texts ?? [];
for (const p of list.filter((p) => p.texts.length === 0))
  p.texts = /MIT/.test(p.licence)
    ? [`Copyright (c) ${p.by || `the authors of ${p.name}`}\n\n${mit}`]
    : shared(p.licence);

list.sort((a, b) => a.name.localeCompare(b.name));
// All of these may be combined with AGPL-3.0. Of a choice, one is enough.
const FINE =
  /^(MIT|MIT-0|Apache-2\.0|BSD-[123]-Clause|0BSD|ISC|Zlib|Unlicense|CC0-1\.0|BSL-1\.0|MPL-2\.0|Unicode-3\.0|OFL-1\.1|Apache-2\.0 WITH LLVM-exception)$/;
const fine = (l) =>
  l
    .replaceAll("/", " OR ")
    .split(/\s+AND\s+/)
    .every((part) =>
      part
        .replace(/[()]/g, "")
        .split(/\s+OR\s+/)
        .some((x) => FINE.test(x.trim())),
    );
const unclear = list.filter((p) => !fine(p.licence));
if (unclear.length)
  throw new Error(`Check by hand: ${unclear.map((p) => `${p.name} (${p.licence})`).join(", ")}`);

const texts = new Map();
let out = `Letterloft is built with ${list.length} free software libraries and fonts. Thank you to everyone who made them.\nNumbers in brackets lead to the licence texts further down.\n\n`;
for (const p of list) {
  const n = p.texts.map((t) => {
    if (!texts.has(t)) texts.set(t, texts.size + 1);
    return texts.get(t);
  });
  out += `${p.name}, ${p.licence}${p.where ? `, ${p.where}` : ""}${n.length ? ` [${n.join(", ")}]` : ""}\n`;
}
for (const [t, n] of texts) out += `\n\n${"-".repeat(72)}\n[${n}]\n\n${t}\n`;
mkdirSync(resolve(root, "public"), { recursive: true });
writeFileSync(resolve(root, "public/third-party.txt"), out);
const kinds = {};
for (const p of list) kinds[p.licence] = (kinds[p.licence] ?? 0) + 1;
console.log(list.length, "libraries,", texts.size, "texts,", Math.round(out.length / 1024), "KB");
console.log(
  "Without a text of their own:",
  list
    .filter((p) => !p.texts.length)
    .map((p) => `${p.name} (${p.licence})`)
    .join("; "),
);
console.log(kinds);
