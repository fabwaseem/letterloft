// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconAlertTriangle, IconSearch } from "@tabler/icons-react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useDeferredValue, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button, Check, ContextMenu, cx, Empty, ErrorNotice, Spinner } from "@/components/ui";
import { VirtualList } from "@/components/ui/VirtualList";
import { attempt, track } from "@/lib/actions";
import { count, plural, shortDate, size, sortName, zone } from "@/lib/format";
import { asError, type FileAsk, type FileLine, type FileOrder, ipc, type Sort } from "@/lib/ipc";
import { command, LOFT } from "@/lib/platform";
import { useFiles, useLibrary, usePages } from "@/lib/queries";
import { enter, jumpTo, show } from "@/lib/store";
import { openOne, SORT_ICON, saveOne } from "../letters/Files";

const TILE = 172;
const HIGH = 196;
const SORTS = Object.keys(sortName) as Sort[];
/** First words that were already read, by file. */
const pages = new Map<string, string | null>();
const fileKey = (f: { archive: number; file: number }) => `${f.archive}/${f.file}`;

// Kept outside the component, so that the gallery is as it was after a look at a letter.
let kept: FileAsk = {
  text: "",
  archive: null,
  sort: null,
  year: null,
  order: "newest",
  risky: false,
  inline: false,
  zone,
};

export function openFile(f: FileLine) {
  if (f.isMessage) {
    jumpTo({ archive: f.archive, id: f.message });
    enter([f.idx]);
  } else show({ type: "preview", file: f, path: [f.idx] });
}

export function AttachmentsView() {
  const lib = useLibrary().data;
  const [q, setQ] = useState<FileAsk>(kept);
  const [byLetter, setByLetter] = useState(false);
  const change = (part: Partial<FileAsk>) => setQ((now) => ({ ...now, ...part }));
  const asked = useDeferredValue(q);
  useEffect(() => {
    kept = q;
  }, [q]);
  const { data, error, isPlaceholderData } = useFiles(asked);
  const total0 = data?.count ?? 0;
  const { at, setRange } = usePages<FileLine>("files", data?.list, total0, ipc.fileLines);
  const [view, setView] = useState<[number, number]>([0, 0]);
  const near: FileLine[] = [];
  for (let i = view[0]; i < Math.min(view[1], total0); i++) {
    const f = at(i);
    if (f && !f.risk && ["pdf", "document", "sheet", "slides"].includes(f.sort)) near.push(f);
  }
  const names = near.map(fileKey);
  // The small pages come after the list itself, a screen at a time.
  const words = useQuery({
    queryKey: ["words", names],
    queryFn: async () => {
      const found = await ipc.firstWords(near.slice(0, 64));
      for (const [i, w] of found.entries()) pages.set(names[i] ?? "", w);
      return pages.size;
    },
    enabled: names.some((n) => !pages.has(n)),
    placeholderData: keepPreviousData,
  }).data;
  void words;
  const [picked, setPicked] = useState<Map<string, FileLine>>(new Map());
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new list has nothing chosen
  useEffect(() => setPicked(new Map()), [data?.list]);

  const box = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(900);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setWide(el.clientWidth - 28));
    o.observe(el);
    return () => o.disconnect();
  }, []);
  const columns = Math.max(1, Math.floor(wide / TILE));
  const total = total0;

  const toggle = (f: FileLine) =>
    setPicked((now) => {
      const next = new Map(now);
      if (!next.delete(fileKey(f))) next.set(fileKey(f), f);
      return next;
    });
  const save = async () => {
    const files = [...picked.values()].map((f) => ({ archive: f.archive, file: f.file }));
    track(
      await attempt(() => ipc.saveFiles(files.length ? null : (data?.list ?? null), files, byLetter)),
      "Saving attachments",
      "attachment",
    );
  };
  const open = lib?.archives ?? [];
  const reading = open.some((a) => a.status.stage === "reading" || a.status.stage === "waiting");
  const narrowed = q.text !== "" || q.sort !== null || q.year !== null || q.risky || q.archive !== null;

  return (
    <div className="flex min-h-0 flex-1 border-t">
      <aside className="flex w-[210px] shrink-0 flex-col gap-3 overflow-y-auto bg-panel p-3">
        <div>
          <button
            type="button"
            className="row"
            aria-current={q.sort === null && !q.risky}
            onClick={() => change({ sort: null, risky: false })}
          >
            <span className="flex-1">All kinds</span>
          </button>
          {SORTS.map((s) => {
            const Icon = SORT_ICON[s];
            const n = data?.sorts[s] ?? 0;
            return (
              <button
                key={s}
                type="button"
                className={cx("row", n === 0 && q.sort !== s && "text-faint")}
                aria-current={q.sort === s}
                onClick={() => change({ sort: q.sort === s ? null : s, risky: false })}
              >
                <Icon size={16} stroke={1.6} className="text-muted" />
                <span className="flex-1">{sortName[s]}</span>
                <span className="text-12 font-normal text-muted tabular-nums">{n > 0 && count(n)}</span>
              </button>
            );
          })}
          <button
            type="button"
            className={cx("row", !data?.risky && !q.risky && "text-faint")}
            aria-current={q.risky}
            onClick={() => change({ risky: !q.risky, sort: null })}
          >
            <IconAlertTriangle size={16} stroke={1.6} className="text-red" />
            <span className="flex-1">Risky</span>
            <span className="text-12 font-normal text-muted tabular-nums">
              {!!data?.risky && count(data.risky)}
            </span>
          </button>
        </div>
        <label className="flex flex-col gap-1 px-2 text-12 text-muted">
          Year
          <select
            className="input text-13"
            value={q.year ?? ""}
            onChange={(e) => change({ year: e.target.value === "" ? null : Number(e.target.value) })}
          >
            <option value="">All years</option>
            {data?.years.map(([y, n]) => (
              <option key={y} value={y}>
                {y || "No date"} ({count(n)})
              </option>
            ))}
          </select>
        </label>
        {open.length > 1 && (
          <label className="flex flex-col gap-1 px-2 text-12 text-muted">
            Archive
            <select
              className="input text-13"
              value={q.archive ?? ""}
              onChange={(e) => change({ archive: e.target.value === "" ? null : Number(e.target.value) })}
            >
              <option value="">All open archives</option>
              {open.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <div className="px-2">
          <Check
            label="Pictures inside letters"
            hint="Logos, signatures and the like"
            checked={q.inline}
            onChange={(e) => change({ inline: e.target.checked })}
          />
        </div>
      </aside>
      <section aria-label="Attachments" className="flex min-w-0 flex-1 flex-col bg-ground">
        <div className="flex min-h-[46px] shrink-0 flex-wrap items-center gap-2 border-b bg-sheet px-3 py-2">
          <div className="relative w-[230px]">
            <IconSearch size={14} className="absolute top-2 left-2 text-muted" />
            <input
              type="search"
              aria-label="Search attachments"
              placeholder="Name or words inside"
              className="input pl-7"
              value={q.text}
              onChange={(e) => change({ text: e.target.value })}
            />
          </div>
          <span className="tabular-nums" aria-live="polite">
            <b className="font-semibold">{plural(total, "attachment")}</b>
            <span className="text-muted">, {size(data?.bytes ?? 0)}</span>
          </span>
          {isPlaceholderData && <Spinner size={13} />}
          <div className="flex-1" />
          <select
            aria-label="Order"
            className="input w-[130px]"
            value={q.order}
            onChange={(e) => change({ order: e.target.value as FileOrder })}
          >
            <option value="newest">Newest first</option>
            <option value="oldest">Oldest first</option>
            <option value="name">By name</option>
            <option value="largest">Largest first</option>
          </select>
          <Check
            label="A folder for each letter"
            checked={byLetter}
            onChange={(e) => setByLetter(e.target.checked)}
          />
          {picked.size > 0 && (
            <Button variant="plain" onClick={() => setPicked(new Map())}>
              Choose none
            </Button>
          )}
          <Button variant="primary" disabled={total === 0} onClick={() => void save()}>
            {picked.size ? `Save ${count(picked.size)} chosen` : `Save all ${count(total)}`}
          </Button>
        </div>
        <div ref={box} className="flex min-h-0 flex-1 flex-col">
          {error ? (
            <div className="p-4">
              <ErrorNotice error={asError(error)} />
            </div>
          ) : data && total === 0 ? (
            <Empty title={narrowed ? "No attachments match" : "No attachments here"}>
              {narrowed ? (
                <>
                  Try another kind or year.
                  <Button
                    onClick={() =>
                      setQ({ ...kept, text: "", archive: null, sort: null, year: null, risky: false })
                    }
                  >
                    Show all attachments
                  </Button>
                </>
              ) : reading ? (
                "They appear while the archive is read."
              ) : (
                "None of the letters in the open archives has a file attached."
              )}
            </Empty>
          ) : (
            <VirtualList
              className="min-h-0 flex-1 px-3"
              aria-label="Attachments"
              role="grid"
              count={Math.ceil(total / columns)}
              height={HIGH}
              onRange={(a, b) => {
                setRange(a * columns, b * columns);
                setView((v) =>
                  v[0] === a * columns && v[1] === b * columns ? v : [a * columns, b * columns],
                );
              }}
            >
              {(row) => (
                <div
                  role="row"
                  tabIndex={-1}
                  className="grid gap-3 px-3 pt-3"
                  style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
                >
                  {Array.from({ length: Math.min(columns, total - row * columns) }, (_, c) => {
                    const i = row * columns + c;
                    const f = at(i);
                    return (
                      <Tile
                        key={i}
                        f={f}
                        words={f && (pages.get(fileKey(f)) ?? null)}
                        on={f !== undefined && picked.has(fileKey(f))}
                        choosing={picked.size > 0}
                        toggle={toggle}
                      />
                    );
                  })}
                </div>
              )}
            </VirtualList>
          )}
        </div>
      </section>
    </div>
  );
}

function Tile({
  f,
  words,
  on,
  choosing,
  toggle,
}: {
  f: FileLine | undefined;
  words: string | null | undefined;
  on: boolean;
  choosing: boolean;
  toggle: (f: FileLine) => void;
}) {
  const [bad, setBad] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a tile can be reused for another file
  useEffect(() => setBad(false), [f?.archive, f?.file]);
  if (!f) return <div className="h-[184px] bg-hover" aria-hidden="true" />;
  const Icon = SORT_ICON[f.sort];
  const letter = { archive: f.archive, id: f.message };
  return (
    <div role="gridcell" tabIndex={-1}>
      <ContextMenu
        className={cx(
          "group relative flex h-[184px] flex-col overflow-hidden border bg-sheet",
          on ? "border-blue outline-1 outline-blue" : "hover:border-strong",
        )}
        items={() => [
          { label: f.isMessage ? "Open the letter" : "Look at it safely", onSelect: () => openFile(f) },
          { label: "Show the letter it came with", onSelect: () => jumpTo(letter) },
          { label: "Save", onSelect: () => void saveOne(letter, [f.idx], f.name, f.risk) },
          !f.isMessage && {
            label: "Open a copy with its own program",
            disabled: f.risk !== null,
            onSelect: () => void openOne(letter, [f.idx], f.name),
          },
          null,
          { label: on ? "Do not choose" : "Choose", onSelect: () => toggle(f) },
        ]}
      >
        <button
          type="button"
          className="flex min-h-0 flex-1 flex-col text-left outline-offset-[-2px]"
          title={[f.name, f.risk, `From ${f.from}`, f.subject].filter(Boolean).join("\n")}
          onClick={(e) => (command(e) ? toggle(f) : openFile(f))}
        >
          <span className="grid min-h-0 w-full flex-1 place-items-center overflow-hidden bg-hover">
            {f.sort === "picture" && !bad && !f.risk ? (
              <img
                src={`${LOFT}/thumb/${f.archive}/${f.file}/320`}
                alt=""
                loading="lazy"
                draggable={false}
                className="size-full object-contain p-1.5"
                onError={() => setBad(true)}
              />
            ) : f.risk ? (
              <IconAlertTriangle size={38} stroke={1.2} className="text-red" />
            ) : words ? (
              <span className="relative mt-3 block h-[121px] w-[104px] self-start overflow-hidden bg-[#fffefb] px-2 pt-2 font-serif text-[6.5px] leading-[1.5] break-words whitespace-pre-wrap text-[#38465a] shadow-[0_1px_3px_#00000033]">
                {words}
                <Icon
                  size={18}
                  stroke={1.5}
                  className="absolute right-1 bottom-2 bg-[#fffefb] text-[#1f4e9e]"
                />
              </span>
            ) : (
              <Icon size={38} stroke={1.2} className="text-blue" />
            )}
          </span>
          <span className="w-full px-2 pt-1.5 pb-2">
            <span className="block truncate">{f.name}</span>
            <span className="flex gap-2 text-12 text-muted">
              <span className="min-w-0 flex-1 truncate">{f.from || "Unknown sender"}</span>
              <span className="shrink-0">{shortDate(f.date)}</span>
            </span>
          </span>
        </button>
        <input
          type="checkbox"
          aria-label={`Choose ${f.name}`}
          className={cx(
            "absolute top-2 left-2 size-4 accent-[var(--blue)] focus-visible:opacity-100",
            !on && !choosing && "opacity-0 group-hover:opacity-100",
          )}
          checked={on}
          onChange={() => toggle(f)}
        />
      </ContextMenu>
    </div>
  );
}
