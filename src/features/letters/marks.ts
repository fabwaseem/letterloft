// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
/** Paints the words of a search without changing the text itself. */
export function mark(w: Window & typeof globalThis, root: HTMLElement, words: string[]) {
  const css = w.CSS as typeof CSS | undefined;
  if (!css?.highlights) return;
  css.highlights.delete("found");
  const wanted = words.map((x) => x.trim()).filter((x) => x.length > 1 || /[^\p{ASCII}]/u.test(x));
  if (wanted.length === 0) return;
  const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const find = new RegExp(
    wanted
      .map((x) => plain(x).replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))
      .sort((a, b) => b.length - a.length)
      .join("|"),
    "g",
  );
  const found: Range[] = [];
  const walk = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n && found.length < 3000; n = walk.nextNode()) {
    const text = n.nodeValue ?? "";
    const low = plain(text);
    // Accents written as separate marks change the length, and then places would be wrong.
    if (low.length !== text.length) continue;
    for (const m of low.matchAll(find)) {
      const before = low[m.index - 1];
      if (before && /[\p{L}\p{N}]/u.test(before) && /^[\p{ASCII}]+$/u.test(m[0])) continue;
      const r = new w.Range();
      r.setStart(n, m.index);
      r.setEnd(n, m.index + m[0].length);
      found.push(r);
    }
  }
  css.highlights.set("found", new w.Highlight(...found));
}
