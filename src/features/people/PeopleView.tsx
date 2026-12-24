// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useDeferredValue, useLayoutEffect, useRef, useState } from "react";
import { Button, cx, Empty, ErrorNotice, Spinner } from "@/components/ui";
import { VirtualList } from "@/components/ui/VirtualList";
import { count, monthOf, plural, quoted, shortDate, zone } from "@/lib/format";
import { asError, ipc, type Writer } from "@/lib/ipc";
import { useLibrary } from "@/lib/queries";
import { ask, emptyAsk, useStore } from "@/lib/store";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

export function PeopleView() {
  const revision = useStore((s) => s.revision);
  const open = useLibrary().data?.archives ?? [];
  const [archive, setArchive] = useState<number | null>(null);
  const [name, setName] = useState("");
  const [text, setText] = useState("");
  const [who, setWho] = useState<string | null>(null);
  const words = useDeferredValue(text);
  const whom = useDeferredValue(name.trim());
  const { data, error, isPlaceholderData } = useQuery({
    queryKey: ["timeline", archive, words, whom, revision],
    queryFn: () => ipc.timeline(archive, words, whom, zone),
    placeholderData: keepPreviousData,
  });
  const shown = data?.writers ?? [];
  const chosen = data?.writers.find((w) => w.key === who);
  const total = data?.months.reduce((a, b) => a + b, 0) ?? 0;

  if (error)
    return (
      <div className="flex-1 border-t p-4">
        <ErrorNotice error={asError(error)} />
      </div>
    );
  return (
    <div className="flex min-h-0 flex-1 flex-col border-t bg-ground">
      <div className="flex min-h-[46px] shrink-0 flex-wrap items-center gap-2 border-b bg-sheet px-4 py-2">
        <input
          type="search"
          aria-label="Find a person"
          placeholder="Find a person"
          className="input w-[200px]"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <input
          type="search"
          aria-label="Only letters with these words"
          placeholder="Only letters with these words"
          className="input w-[240px]"
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
        {open.length > 1 && (
          <select
            aria-label="Archive"
            className="input w-[200px]"
            value={archive ?? ""}
            onChange={(e) => setArchive(e.target.value === "" ? null : Number(e.target.value))}
          >
            <option value="">All open archives</option>
            {open.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
        )}
        <span className="ml-auto text-muted" aria-live="polite">
          {isPlaceholderData && <Spinner size={13} />} {plural(data?.people ?? 0, "person", "people")} wrote{" "}
          {plural(total, "dated letter")}
        </span>
      </div>
      {data && total === 0 ? (
        <Empty title="Nobody wrote anything here">
          {text
            ? "No letter has these words. Try fewer."
            : "People appear once an archive with letters is open."}
        </Empty>
      ) : data ? (
        <div className="flex min-h-0 flex-1 flex-col">
          <section
            aria-label="When letters were written"
            className="shrink-0 border-b bg-sheet px-4 pt-3 pb-2"
          >
            <div className="flex gap-8 max-[1100px]:gap-4">
              <div className="min-w-0 flex-1">
                <h2 className="mb-1">
                  <b className="font-semibold">{chosen ? chosen.name || chosen.address : "Everyone"}</b>
                  <span className="text-muted">
                    {" "}
                    {chosen
                      ? `${plural(chosen.letters, "letter")}, ${shortDate(chosen.first)} to ${shortDate(chosen.last)}`
                      : "by month. Choose a person below to compare, or click a month to read it."}
                  </span>
                </h2>
                <Bars
                  start={data.start}
                  months={data.months}
                  part={chosen?.months}
                  person={chosen?.key ?? null}
                  archive={archive}
                  words={words}
                />
              </div>
              <Hours hours={data.hours} />
            </div>
          </section>
          <div className="flex h-8 shrink-0 items-center border-b bg-panel px-4 text-12 text-muted">
            <span className="w-[min(340px,calc((100%-58px)*0.34))] shrink-0">Person</span>
            <span className="w-[80px] shrink-0 text-right">Letters</span>
            <span className="w-[190px] shrink-0 pl-6">From, until</span>
            <span className="flex-1 pr-[74px]">
              {monthOf(data.start)} to {monthOf(data.start + data.months.length - 1)}
            </span>
          </div>
          {shown.length === 0 ? (
            <Empty title="No such person">
              Try part of a name or address.
              <Button onClick={() => setName("")}>Show everyone</Button>
            </Empty>
          ) : (
            <VirtualList
              className="min-h-0 flex-1 bg-sheet"
              role="list"
              aria-label="People"
              count={shown.length}
              height={44}
            >
              {(i) => {
                const w = shown[i];
                return (
                  w && <Person w={w} on={w.key === who} choose={() => setWho(w.key === who ? null : w.key)} />
                );
              }}
            </VirtualList>
          )}
        </div>
      ) : (
        <Empty title="Counting letters">
          <Spinner />
        </Empty>
      )}
    </div>
  );
}

function Person({ w, on, choose }: { w: Writer; on: boolean; choose: () => void }) {
  return (
    <div
      role="listitem"
      className={cx("flex h-full items-center border-b px-4", on ? "bg-soft" : "hover:bg-hover")}
    >
      <button
        type="button"
        aria-pressed={on}
        className="flex h-full min-w-0 flex-1 items-center text-left"
        onClick={choose}
      >
        <span className="w-[min(340px,34%)] min-w-0 shrink-0 pr-3">
          <span className="block truncate font-semibold">{w.name || w.address}</span>
          {w.name && <span className="block truncate text-12 text-muted">{w.address}</span>}
        </span>
        <span className="w-[80px] shrink-0 text-right tabular-nums">{count(w.letters)}</span>
        <span className="w-[190px] shrink-0 pl-6 text-12 text-muted tabular-nums">
          {shortDate(w.first)}
          <br />
          {shortDate(w.last)}
        </span>
        <span className="min-w-0 flex-1 pr-4">
          <Spark months={w.months} />
        </span>
      </button>
      <Button
        variant="plain"
        className="w-[58px] px-2 text-blue"
        onClick={() => ask({ ...emptyAsk, text: `from:${quoted(w.address || w.name)}` })}
      >
        Read
      </Button>
    </div>
  );
}

function Spark({ months }: { months: number[] }) {
  const most = Math.max(1, ...months);
  return (
    <svg
      viewBox={`0 0 ${months.length} 26`}
      preserveAspectRatio="none"
      className="block h-[26px] w-full"
      aria-hidden="true"
    >
      {months.map(
        (n, i) =>
          n > 0 && (
            <rect
              // biome-ignore lint/suspicious/noArrayIndexKey: months keep their place
              key={i}
              x={i + 0.08}
              width={0.84}
              y={26 - Math.max(2, (n / most) * 26)}
              height={Math.max(2, (n / most) * 26)}
              fill="var(--stripe-blue)"
            />
          ),
      )}
    </svg>
  );
}

function Bars({
  start,
  months,
  part,
  person,
  archive,
  words,
}: {
  start: number;
  months: number[];
  part: number[] | undefined;
  person: string | null;
  archive: number | null;
  words: string;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(600);
  const [at, setAt] = useState<number | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setWide(el.clientWidth));
    o.observe(el);
    return () => o.disconnect();
  }, []);
  const high = 104;
  const most = Math.max(1, ...months);
  const step = wide / Math.max(months.length, 1);
  const bar = Math.max(1, Math.min(step - (step > 4 ? 1 : 0), 26));
  const year = (i: number) => Math.floor((start + i) / 12);
  const every = Math.max(1, Math.ceil(44 / (step * 12)));
  const h = (n: number) => (n === 0 ? 0 : Math.max(2, (n / most) * high));
  const read = (i: number) =>
    ask({
      ...emptyAsk,
      text: words,
      archive,
      person,
      year: year(i),
      month: ((start + i) % 12) + 1,
    });
  const said = at === null ? null : { n: months[at] ?? 0, p: part?.[at] ?? 0 };
  return (
    <div ref={box} className="relative">
      <div className="absolute top-0 right-0 text-12 text-muted tabular-nums" aria-live="polite">
        {said && at !== null
          ? `${monthOf(start + at)}: ${part ? `${count(said.p)} of ` : ""}${plural(said.n, "letter")}`
          : `At most ${plural(most, "letter")} a month`}
      </div>
      <div
        role="slider"
        tabIndex={0}
        aria-label="Months. Arrow keys move, Enter reads the month."
        aria-valuemin={0}
        aria-valuemax={months.length - 1}
        aria-valuenow={at ?? 0}
        aria-valuetext={
          at === null ? "No month chosen" : `${monthOf(start + at)}, ${plural(months[at] ?? 0, "letter")}`
        }
        className="block"
        onPointerMove={(e) => {
          const x = e.clientX - e.currentTarget.getBoundingClientRect().left;
          setAt(Math.max(0, Math.min(months.length - 1, Math.floor(x / step))));
        }}
        onPointerLeave={() => setAt(null)}
        onClick={() => at !== null && months[at] && read(at)}
        onKeyDown={(e) => {
          const move = { ArrowLeft: -1, ArrowRight: 1, PageUp: -12, PageDown: 12 }[e.key];
          if (move) {
            e.preventDefault();
            setAt((v) => Math.max(0, Math.min(months.length - 1, (v ?? 0) + move)));
          }
          if (e.key === "Enter" && at !== null && months[at]) read(at);
        }}
      >
        <svg width={wide} height={high + 38} className="block" aria-hidden="true">
          <g transform="translate(0 20)">
            {at !== null && (
              <rect x={at * step} y={-2} width={Math.max(step, 2)} height={high + 2} fill="var(--press)" />
            )}
            {months.map((n, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: months keep their place
              <g key={i}>
                <rect
                  x={i * step}
                  y={high - h(n)}
                  width={bar}
                  height={h(n)}
                  fill={part ? "var(--strong)" : "var(--stripe-blue)"}
                  opacity={part ? 0.55 : 1}
                />
                {part && (
                  <rect
                    x={i * step}
                    y={high - h(part[i] ?? 0)}
                    width={bar}
                    height={h(part[i] ?? 0)}
                    fill="var(--stripe-blue)"
                  />
                )}
              </g>
            ))}
            <path d={`M0 ${high + 0.5}H${wide}`} stroke="var(--strong)" />
            {months.map((_, i) =>
              (start + i) % 12 === 0 && year(i) % every === 0 && i * step < wide - 28 ? (
                // biome-ignore lint/suspicious/noArrayIndexKey: as above
                <text key={i} x={i * step} y={high + 15} fontSize={12} fill="var(--muted)">
                  {year(i)}
                </text>
              ) : null,
            )}
          </g>
        </svg>
      </div>
    </div>
  );
}

/** Which hours of the week people wrote in, by the clock where they were. */
function Hours({ hours }: { hours: number[][] }) {
  const most = Math.max(1, ...hours.flat());
  const cell = 11;
  return (
    <figure className="shrink-0 max-[900px]:hidden">
      <figcaption className="mb-1 text-muted">By hour of the week</figcaption>
      <svg width={34 + 24 * cell} height={7 * 14 + 18} role="img" aria-label="Letters by weekday and hour">
        {hours.map((row, d) => (
          <g key={DAYS[d]} transform={`translate(0 ${d * 14})`}>
            <text y={10} fontSize={11} fill="var(--muted)">
              {DAYS[d]}
            </text>
            {row.map((n, x) => (
              <rect
                // biome-ignore lint/suspicious/noArrayIndexKey: hours keep their place
                key={x}
                x={32 + x * cell}
                width={cell - 1}
                height={13}
                fill={n ? "var(--stripe-blue)" : "var(--hover)"}
                opacity={n ? 0.16 + 0.84 * Math.sqrt(n / most) : 1}
              >
                <title>{`${DAYS[d]} ${String(x).padStart(2, "0")}:00, ${plural(n, "letter")}`}</title>
              </rect>
            ))}
          </g>
        ))}
        {[0, 6, 12, 18].map((x) => (
          <text key={x} x={32 + x * cell} y={7 * 14 + 12} fontSize={11} fill="var(--muted)">
            {x}:00
          </text>
        ))}
      </svg>
    </figure>
  );
}
