// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconChevronDown, IconChevronUp } from "@tabler/icons-react";
import { AnimatePresence, motion } from "motion/react";
import { memo, useLayoutEffect, useRef, useState } from "react";
import { cx, IconButton } from "@/components/ui";
import { changeView } from "@/lib/actions";
import { count, jitter, MONTHS, plural, sheets } from "@/lib/format";
import type { Year } from "@/lib/ipc";
import { useLibrary } from "@/lib/queries";
import { ask, useStore } from "@/lib/store";

const STEP = 4.3;

/** One pile of letters. Bright sheets are the ones that match the search. */
const Stack = memo(function Stack({
  seed,
  total,
  found,
  most,
  width,
  limit,
  tied,
}: {
  seed: number;
  total: number;
  found: number;
  most: number;
  width: number;
  limit: number;
  tied: boolean;
}) {
  const n = sheets(total, most, limit);
  const bright = found === 0 ? 0 : Math.max(1, Math.round((found / total) * n));
  const high = limit * STEP + 12;
  const top = high - n * STEP - 1;
  const middle = width / 2;
  return (
    <svg width={width} height={high} aria-hidden="true" className="block">
      {Array.from({ length: n }, (_, i) => {
        const w = width - 7 - jitter(seed + i * 7) * 4;
        const x = 2 + jitter(seed * 3 + i) * (width - w - 3);
        const y = high - (i + 1) * STEP;
        // The matching letters lie on top, where one would pull them out.
        const on = i >= n - bright;
        const edge = i % 4 === seed % 4;
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: sheets have no identity of their own
          <g key={i}>
            <rect
              x={x}
              y={y}
              width={w}
              height={STEP - 0.7}
              rx={0.7}
              fill={on ? "var(--envelope)" : "var(--envelope-dim)"}
              stroke="var(--envelope-edge)"
              strokeWidth={0.6}
            />
            {on && edge && (
              <>
                <rect x={x + w - 8} y={y + 0.6} width={3} height={STEP - 1.9} fill="var(--stripe-red)" />
                <rect x={x + w - 4} y={y + 0.6} width={3} height={STEP - 1.9} fill="var(--stripe-blue)" />
              </>
            )}
          </g>
        );
      })}
      {tied && n > 2 && (
        <g fill="none" stroke="var(--twine)" strokeWidth={1.7} strokeLinecap="round">
          <path d={`M${middle} ${top}V${high}`} />
          <path
            d={`M${middle} ${top}c-4-7-11-6-9-2 1 3 6 3 9 2 4-7 11-6 9-2-1 3-6 3-9 2`}
            strokeWidth={1.4}
          />
        </g>
      )}
    </svg>
  );
});

export function Shelf({ years, loading }: { years: Year[]; loading: boolean }) {
  const year = useStore((s) => s.ask.year);
  const month = useStore((s) => s.ask.month);
  const filtered = useStore((s) => s.ask.text !== "" || s.ask.person !== null || s.ask.folder !== null);
  const folded = useLibrary().data?.settings.view?.shelf === false;
  const box = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(1000);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setWide(el.clientWidth));
    o.observe(el);
    return () => o.disconnect();
  }, []);

  // Letters without a date stand at the end, not at the year zero.
  const order = [...years].sort((a, b) => (a.year || 9999) - (b.year || 9999));
  const most = Math.max(1, ...years.map((y) => y.total));
  const opened = order.find((y) => y.year === year && y.year !== 0);
  const room = wide - 60 - (opened ? 12 * 40 + 24 : 0);
  const each = Math.max(46, Math.min(78, Math.floor(room / Math.max(order.length, 1)) - 8));
  const pull = (y: number) => ask(year === y ? { year: null, month: null } : { year: y, month: null });

  const walk = (e: React.KeyboardEvent) => {
    const all = [...(box.current?.querySelectorAll<HTMLElement>("[data-stack]") ?? [])];
    const i = all.indexOf(document.activeElement as HTMLElement);
    const to = { ArrowLeft: i - 1, ArrowRight: i + 1, Home: 0, End: all.length - 1 }[e.key];
    if (to === undefined || i < 0) return;
    e.preventDefault();
    all[Math.max(0, Math.min(to, all.length - 1))]?.focus();
  };

  const name = (y: Year) => (y.year === 0 ? "No date" : String(y.year));
  const label = (n: string, total: number, found: number) =>
    // It begins with the words that can be seen, for people who speak to their PC.
    filtered ? `${n} ${count(found)} of ${plural(total, "letter")} found` : `${n} ${plural(total, "letter")}`;

  if (folded)
    return (
      <div className="flex h-9 shrink-0 items-center gap-1 overflow-hidden border-b bg-ground px-2" ref={box}>
        <div className="flex min-w-0 flex-1 overflow-x-auto [scrollbar-width:none]">
          {order.map((y) => (
            <button
              key={y.year}
              type="button"
              aria-pressed={year === y.year}
              aria-label={label(name(y), y.total, y.found)}
              className={cx(
                "h-7 shrink-0 rounded-[3px] px-2 font-serif hover:bg-hover",
                year === y.year && "btn-on font-semibold",
                filtered && y.found === 0 && "text-faint",
              )}
              onClick={() => pull(y.year)}
            >
              {name(y)}
            </button>
          ))}
        </div>
        <IconButton label="Unfold the shelf" onClick={() => void changeView({ shelf: true })}>
          <IconChevronDown size={16} />
        </IconButton>
      </div>
    );

  return (
    <section
      aria-label="Letters by year"
      className="relative shrink-0 overflow-hidden border-b bg-ground"
      aria-busy={loading}
    >
      <div ref={box} className="overflow-x-auto overflow-y-hidden pr-12 pl-4" onKeyDown={walk} role="toolbar">
        <div className="relative flex h-[148px] w-max min-w-full items-end">
          <div
            aria-hidden="true"
            className="pointer-events-none absolute right-[-48px] bottom-[34px] z-[1] left-[-16px] h-[7px] border-b-2"
            style={{ background: "var(--board)", borderColor: "var(--board-edge)" }}
          />
          {order.map((y) => {
            const on = year === y.year;
            return (
              <div key={y.year} className="flex items-end">
                <button
                  type="button"
                  data-stack
                  aria-pressed={on}
                  aria-label={label(name(y), y.total, y.found)}
                  title={label(name(y), y.total, y.found)}
                  className={cx(
                    "group relative flex flex-col items-center px-1 pt-2 outline-offset-[-2px]",
                    on ? "bg-soft" : "hover:bg-hover",
                  )}
                  onClick={() => pull(y.year)}
                >
                  <div className="transition-transform duration-150 group-hover:-translate-y-0.5">
                    <Stack
                      seed={y.year}
                      total={y.total}
                      found={y.found}
                      most={most}
                      width={each}
                      limit={20}
                      tied={!on}
                    />
                  </div>
                  <span className="h-[7px]" />
                  <Label
                    name={name(y)}
                    n={filtered ? y.found : y.total}
                    on={on}
                    dim={filtered && y.found === 0}
                  />
                </button>
                <AnimatePresence initial={false}>
                  {on && opened && (
                    <motion.div
                      initial={{ width: 0, opacity: 0 }}
                      animate={{ width: 12 * 40 + 8, opacity: 1 }}
                      exit={{ width: 0, opacity: 0 }}
                      transition={{ duration: 0.2, ease: "easeOut" }}
                      className="mr-1 flex items-end overflow-hidden bg-soft pr-2"
                    >
                      {opened.months.map((n, m) => {
                        const at = month === m + 1;
                        return (
                          <button
                            // biome-ignore lint/suspicious/noArrayIndexKey: months keep their place
                            key={m}
                            type="button"
                            data-stack
                            aria-pressed={at}
                            aria-label={`${MONTHS[m]?.slice(0, 3)} ${plural(n, "letter")}, in ${y.year}`}
                            title={`${MONTHS[m]} ${y.year}, ${plural(n, "letter")}`}
                            disabled={n === 0}
                            className={cx(
                              "flex w-10 shrink-0 flex-col items-center pt-2 outline-offset-[-2px] disabled:text-faint",
                              at ? "bg-raised" : "enabled:hover:bg-hover",
                            )}
                            onClick={() => ask({ month: at ? null : m + 1 })}
                          >
                            <Stack
                              seed={y.year + m * 13}
                              total={n}
                              found={n}
                              most={Math.max(...opened.months, 1)}
                              width={34}
                              limit={15}
                              tied={false}
                            />
                            <span className="h-[7px]" />
                            <Label name={MONTHS[m]?.slice(0, 3) ?? ""} n={n} on={at} dim={n === 0} />
                          </button>
                        );
                      })}
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            );
          })}
        </div>
      </div>
      <IconButton
        label="Fold the shelf"
        className="absolute top-1 right-2"
        onClick={() => void changeView({ shelf: false })}
      >
        <IconChevronUp size={16} />
      </IconButton>
    </section>
  );
}

const Label = ({ name, n, on, dim }: { name: string; n: number; on: boolean; dim: boolean }) => (
  <span
    className={cx("flex h-[34px] flex-col items-center justify-center leading-[1.15]", dim && "text-faint")}
  >
    <span className={cx("font-serif text-13", on && "font-semibold")}>{name}</span>{" "}
    <span className={cx("text-11 tabular-nums", !dim && "text-muted")}>{count(n)}</span>
  </span>
);
