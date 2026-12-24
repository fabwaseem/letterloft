// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useLayoutEffect, useRef, useState } from "react";
import { monthOf, plural } from "@/lib/format";
import type { Missing } from "@/lib/ipc";
import { ask } from "@/lib/store";

const HIGH = 62;

/** Every month of the archives as a small pile, with outlines where letters are missing and
 *  a mark where the piles stop although letters came before and after. */
export function Ledger({ data }: { data: Missing }) {
  const box = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(900);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setWide(el.clientWidth));
    o.observe(el);
    return () => o.disconnect();
  }, []);
  const n = data.months.length;
  if (n < 2) return <div className="h-3" />;
  const step = wide / n;
  const most = Math.max(...data.months.map((m) => m[0] + m[1]), 1);
  const tall = (v: number) => (v === 0 ? 0 : Math.max(2.5, Math.sqrt(v / most) * (HIGH - 14)));
  const years = [];
  const every = Math.max(1, Math.ceil(44 / (step * 12)));
  for (let i = 0; i < n; i++) {
    const m = data.start + i;
    if (m % 12 === 0 && (m / 12) % every === 0) years.push([i, m / 12] as const);
  }
  const gap = step > 4 ? 1 : 0;
  return (
    <div ref={box} className="relative mt-2 mb-2">
      <svg
        width={wide}
        height={HIGH + 16}
        role="img"
        aria-label={`Letters by month from ${monthOf(data.start)} to ${monthOf(data.start + n - 1)}. ${data.quiet.length ? plural(data.quiet.length, "quiet time") : "No quiet times"}.`}
      >
        {years.map(([i, y]) => (
          <g key={y}>
            <path d={`M${i * step} 4V${HIGH + 3}`} stroke="var(--line)" />
            {i * step < wide - 30 && (
              <text x={i * step + 3} y={HIGH + 13} fontSize="11" fill="var(--muted)">
                {y}
              </text>
            )}
          </g>
        ))}
        {data.months.map(([there, gone], i) => {
          const h = tall(there);
          const g = tall(there + gone) - h;
          const m = data.start + i;
          return (
            <g key={m}>
              <rect
                x={i * step}
                y={HIGH - h}
                width={Math.max(step - gap, 0.8)}
                height={h}
                fill="var(--envelope-edge)"
              />
              {gone > 0 && (
                <rect
                  x={i * step + 0.5}
                  y={HIGH - h - Math.max(g, 5)}
                  width={Math.max(step - gap - 1, 2.5)}
                  height={Math.max(g, 5) - 1}
                  fill="var(--red)"
                />
              )}
            </g>
          );
        })}
        <path d={`M0 ${HIGH + 0.5}H${wide}`} stroke="var(--strong)" />
      </svg>
      {data.quiet.slice(0, 60).map((q) => {
        const x = (q.from - data.start) * step;
        const w = Math.max((q.to - q.from + 1) * step, 6);
        const when = q.from === q.to ? monthOf(q.from) : `${monthOf(q.from)} to ${monthOf(q.to)}`;
        const label = `Quiet: ${when}. ${plural(q.letters, "letter")}, when about ${q.usual} a month were usual. Click to see the time around it.`;
        return (
          <button
            key={q.from}
            type="button"
            aria-label={label}
            title={label}
            className="absolute top-0 border-x border-dashed border-red bg-[repeating-linear-gradient(-45deg,transparent_0_4px,var(--red-soft)_4px_6px)] hover:bg-[var(--red-soft)]"
            style={{ left: x, width: w, height: HIGH }}
            onClick={() =>
              ask({ text: "", folder: null, person: null, year: Math.floor(q.from / 12), month: null })
            }
          />
        );
      })}
      <p className="flex flex-wrap gap-x-5 text-12 text-muted">
        <Key className="bg-[var(--envelope-edge)]">Letters each month</Key>
        <Key className="bg-red">Missing letters</Key>
        {data.quiet.length > 0 && (
          <Key className="border border-dashed border-red bg-[var(--red-soft)]">
            {data.quiet.length === 1
              ? "A time with far fewer letters than usual"
              : "Times with far fewer letters than usual"}
          </Key>
        )}
      </p>
    </div>
  );
}
const Key = ({ className, children }: { className: string; children: React.ReactNode }) => (
  <span className="flex items-center gap-1.5">
    <span aria-hidden="true" className={`swatch h-2.5 w-2.5 ${className}`} />
    {children}
  </span>
);
