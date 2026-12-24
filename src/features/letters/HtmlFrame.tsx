// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useEffect, useRef, useState } from "react";
import { LOFT } from "@/lib/platform";
import { show } from "@/lib/store";
import { mark } from "./marks";

/** The locks of the page a letter is shown in. The letter was cleaned before it came here;
 *  these make sure that even a mistake in the cleaning could load or run nothing. */
const LOCKS = `default-src 'none'; img-src ${LOFT} data:; style-src 'unsafe-inline'; font-src 'none'; form-action 'none'; base-uri 'none'`;

const page = (html: string, size: number) => `<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${LOCKS}"><meta name="referrer" content="no-referrer"><style>
html{color-scheme:light;background:#fcfbf7}
body{margin:0;padding:2px 28px 28px;font:${size}px/1.6 Georgia,serif;color:#1b2838;overflow-wrap:break-word;overflow-x:auto}
img{max-width:100%;height:auto}a{color:#1f4e9e}pre{white-space:pre-wrap}
blockquote{margin:0 0 0 2px;padding-left:14px;border-left:2px solid #a9bbd6}
::highlight(found){background:#ffe08a;color:#1b2838}
::-webkit-scrollbar{width:12px;height:12px}::-webkit-scrollbar-thumb{background:#8d9eac content-box;border:3px solid transparent;border-radius:6px}
</style></head><body>${html}</body></html>`;

export function HtmlFrame({
  html,
  links,
  size,
  words,
  title,
}: {
  html: string;
  links: string[];
  size: number;
  words: string[];
  title: string;
}) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(200);
  const [loads, setLoads] = useState(0);

  useEffect(() => {
    const doc = frame.current?.contentDocument;
    if (!doc?.body || loads === 0) return;
    const measure = () => {
      // The body's own height, since the page itself is never shorter than its frame.
      const h = Math.ceil(doc.body.getBoundingClientRect().height);
      const bar = doc.body.scrollWidth > doc.body.clientWidth ? 14 : 0;
      setHeight(Math.max(80, Math.min(h + bar, 400_000)));
    };
    const seen = new ResizeObserver(measure);
    seen.observe(doc.body);
    measure();
    const click = (e: MouseEvent) => {
      const a = (e.target as Element | null)?.closest?.("a");
      if (!a) return;
      e.preventDefault();
      const to = a.getAttribute("href") ?? "";
      const n = /^#link-(\d+)$/.exec(to)?.[1];
      if (n) show({ type: "link", url: links[Number(n)] ?? "", shown: a.textContent?.trim() ?? "" });
      else if (to.startsWith("#")) doc.getElementById(to.slice(1))?.scrollIntoView({ block: "start" });
    };
    // Shortcuts keep working while the letter has the focus.
    const key = (e: KeyboardEvent) => {
      const copy = new KeyboardEvent("keydown", {
        key: e.key,
        ctrlKey: e.ctrlKey,
        metaKey: e.metaKey,
        shiftKey: e.shiftKey,
        altKey: e.altKey,
        bubbles: true,
        cancelable: true,
      });
      if (!frame.current?.dispatchEvent(copy)) e.preventDefault();
    };
    doc.addEventListener("click", click);
    doc.addEventListener("auxclick", click);
    doc.addEventListener("keydown", key);
    return () => {
      seen.disconnect();
      doc.removeEventListener("click", click);
      doc.removeEventListener("auxclick", click);
      doc.removeEventListener("keydown", key);
    };
  }, [loads, links]);

  useEffect(() => {
    const w = frame.current?.contentWindow as (Window & typeof globalThis) | null | undefined;
    if (loads && w?.document.body) mark(w, w.document.body, words);
  }, [loads, words]);

  return (
    <iframe
      ref={frame}
      title={title}
      // Without `allow-scripts` nothing in the letter can run, whatever it holds.
      sandbox="allow-same-origin"
      referrerPolicy="no-referrer"
      srcDoc={page(html, size)}
      className="block w-full border-0 bg-[#fcfbf7]"
      style={{ height }}
      onLoad={() => setLoads((n) => n + 1)}
    />
  );
}
