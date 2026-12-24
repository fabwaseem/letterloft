// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import {
  IconAlertTriangle,
  IconCalendar,
  IconChevronDown,
  IconExclamationMark,
  IconLock,
  IconMessages,
  IconPaperclip,
  IconPrinter,
  IconScale,
  IconShare2,
  IconStar,
  IconStarFilled,
  IconUser,
} from "@tabler/icons-react";
import { useEffect, useRef, useState } from "react";
import { Button, ContextMenu, cx, DropMenu, Empty, ErrorNotice, IconButton, Spinner } from "@/components/ui";
import { type ListHandle, VirtualList } from "@/components/ui/VirtualList";
import { attempt, current, print, setGrouped, setOrder, star } from "@/lib/actions";
import { count, key, MONTHS, plural, same, shortDate, subjectOf } from "@/lib/format";
import { asError, type Item, ipc, type Line, type Opened, type Order } from "@/lib/ipc";
import { canPrint, command } from "@/lib/platform";
import { useLibrary, usePages } from "@/lib/queries";
import { ask, emptyAsk, pick, select, show, useStore } from "@/lib/store";

const ROW = 66;
const ORDERS: { id: Order; name: string }[] = [
  { id: "newest", name: "Newest first" },
  { id: "oldest", name: "Oldest first" },
  { id: "sender", name: "By sender" },
  { id: "largest", name: "Largest first" },
  { id: "best", name: "Best match first" },
];

export function LetterList({
  opened,
  error,
  loading,
}: {
  opened: Opened | undefined;
  error: unknown;
  loading: boolean;
}) {
  const where = useStore((s) => s.ask);
  const { selected, picks } = useStore();
  const lib = useLibrary().data;
  const list = opened?.list;
  const total = opened?.count ?? 0;
  const { at, setRange } = usePages<Line>("lines", list, total, ipc.lines);
  const handle = useRef<ListHandle>(null);
  const [cursor, setCursor] = useState(0);
  const anchor = useRef(0);
  const picked = picks === "all" ? null : new Set(picks.map(key));

  // Keeps the open letter in sight when the list around it changes.
  useEffect(() => {
    if (list === undefined) return;
    const { selected } = useStore.getState();
    if (!selected) {
      setCursor(0);
      handle.current?.reveal(0);
      return;
    }
    let live = true;
    void ipc.findInList(list, selected).then(
      (i) => {
        if (!live) return;
        setCursor(i ?? 0);
        anchor.current = i ?? 0;
        handle.current?.reveal(i ?? 0);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [list]);

  const one = async (i: number): Promise<Item | undefined> => {
    const l = at(i);
    if (l || list === undefined) return l;
    return (await attempt(() => ipc.listPart(list, i, i + 1)))?.[0];
  };
  const open = async (i: number) => {
    const to = Math.max(0, Math.min(i, total - 1));
    setCursor(to);
    anchor.current = to;
    handle.current?.reveal(to);
    const l = await one(to);
    if (l) select(l);
  };
  const span = async (i: number) => {
    if (list === undefined) return;
    const to = Math.max(0, Math.min(i, total - 1));
    const [a, b] = [Math.min(anchor.current, to), Math.max(anchor.current, to) + 1];
    setCursor(to);
    handle.current?.reveal(to);
    const part = await attempt(() => ipc.listPart(list, a, b));
    if (part) pick(part);
  };
  const toggle = (l: Line, i: number) => {
    anchor.current = i;
    setCursor(i);
    const now = picks === "all" ? [] : picks.length ? picks : selected ? [selected] : [];
    pick(now.some((p) => same(p, l)) ? now.filter((p) => !same(p, l)) : [...now, l]);
  };
  const actions = () => {
    const c = current(list, opened?.letters ?? 0);
    if (!c) return [];
    const many = c.count > 1;
    const items = c.what.items ?? [];
    const allStarred = items.length > 0 && items.every((i) => (i as Line).starred);
    return [
      {
        label: many ? `Export ${plural(c.count, "letter")}` : "Export",
        icon: <IconShare2 size={15} />,
        keys: "Ctrl+E",
        onSelect: () => show({ type: "export", ...c }),
      },
      ...(canPrint
        ? [
            {
              label: "Print",
              icon: <IconPrinter size={15} />,
              keys: "Ctrl+P",
              disabled: c.count > 200,
              onSelect: () => void print(c.what),
            },
          ]
        : []),
      {
        label: "Add to a case",
        icon: <IconScale size={15} />,
        onSelect: () => show({ type: "addToCase", ...c }),
      },
      items.length > 0 && {
        label: allStarred ? "Remove star" : "Star",
        icon: <IconStar size={15} />,
        keys: "S",
        onSelect: () => void star(items, !allStarred),
      },
      null,
      { label: "Select all", keys: "Ctrl+A", onSelect: () => pick("all") },
    ];
  };

  const keys = (e: React.KeyboardEvent) => {
    const move: Record<string, number> = {
      ArrowDown: cursor + 1,
      ArrowUp: cursor - 1,
      j: cursor + 1,
      k: cursor - 1,
      PageDown: cursor + 8,
      PageUp: cursor - 8,
      Home: 0,
      End: total - 1,
    };
    const to = move[e.key];
    if (to !== undefined && !command(e) && !e.altKey) {
      e.preventDefault();
      void (e.shiftKey ? span(to) : open(to));
    } else if (e.key === "a" && command(e)) {
      e.preventDefault();
      if (total) pick("all");
    } else if (e.key === "Enter") {
      e.preventDefault();
      document.getElementById("letter")?.focus();
    } else if (e.key === " ") {
      e.preventDefault();
      const l = at(cursor);
      if (l) toggle(l, cursor);
    }
  };

  const place: string[] = [];
  const a = lib?.archives.find((x) => x.id === where.archive);
  const f = a?.folders.find((x) => x.id === where.folder);
  if (f || a) place.push(f?.name ?? a?.name ?? "");
  if (where.year !== null)
    place.push(
      where.year === 0
        ? "No date"
        : where.month
          ? `${MONTHS[where.month - 1]} ${where.year}`
          : `${where.year}`,
    );
  if (where.person) place.push(where.person);
  const narrowed = place.length > 0 || where.text !== "";
  const clear = () => ask({ ...emptyAsk, order: where.order, grouped: where.grouped });
  const reading = lib?.archives.some((x) => ["waiting", "reading"].includes(x.status.stage));

  return (
    <section aria-label="Letters found" className="flex min-h-0 flex-1 flex-col bg-sheet">
      <div className="flex h-[38px] shrink-0 items-center gap-1 border-b pr-1 pl-3">
        <div className="min-w-0 flex-1 truncate" aria-live="polite">
          <span className="font-semibold tabular-nums">
            {opened ? plural(opened.letters, "letter") : "Searching"}
          </span>
          {opened && where.grouped && (
            <span className="text-muted"> in {plural(opened.count, "conversation")}</span>
          )}
          {place.length > 0 && <span className="text-muted"> in {place.join(", ")}</span>}
        </div>
        {loading && <Spinner size={13} />}
        {narrowed && (
          <Button variant="plain" className="px-2 text-blue" onClick={clear}>
            Clear
          </Button>
        )}
        <IconButton
          label={where.grouped ? "Show every letter" : "Group into conversations"}
          aria-pressed={where.grouped}
          className={cx(where.grouped && "btn-on")}
          onClick={() => setGrouped(!where.grouped)}
        >
          <IconMessages size={16} />
        </IconButton>
        <DropMenu
          align="end"
          trigger={
            <button
              type="button"
              className="btn btn-plain gap-1 px-2"
              aria-label={`Order: ${ORDERS.find((o) => o.id === where.order)?.name}`}
            >
              <span className="max-[1200px]:hidden">{ORDERS.find((o) => o.id === where.order)?.name}</span>
              <span className="min-[1200px]:hidden">Order</span>
              <IconChevronDown size={13} />
            </button>
          }
          items={ORDERS.map((o) => ({
            label: o.name,
            checked: o.id === where.order,
            onSelect: () => setOrder(o.id),
          }))}
        />
      </div>
      {opened?.problem && <div className="notice m-2">{opened.problem}</div>}
      {(opened?.hiddenCopies ?? 0) > 0 && (
        <div className="border-b px-3 py-1.5 text-12 text-muted">
          {plural(opened?.hiddenCopies ?? 0, "copy", "copies")} hidden.{" "}
          <button type="button" className="link" onClick={() => show({ type: "settings", page: "reading" })}>
            Change
          </button>
        </div>
      )}
      {error ? (
        <div className="p-3">
          <ErrorNotice error={asError(error)} />
        </div>
      ) : opened && total === 0 ? (
        reading ? (
          <Empty title="Opening the first letters">
            <Spinner />
          </Empty>
        ) : narrowed ? (
          <Empty title="No letters match">
            Try fewer words, or part of a name. Words inside attachments are found once they have been read.
            <Button onClick={clear}>Show all letters</Button>
          </Empty>
        ) : (
          <Empty title="This archive holds no letters">Its folders are there, but they are empty.</Empty>
        )
      ) : (
        <ContextMenu className="flex min-h-0 flex-1 flex-col" items={actions}>
          <VirtualList
            ref={handle}
            id="letters"
            role="listbox"
            tabIndex={0}
            aria-label="Letters"
            aria-multiselectable
            aria-activedescendant={`line-${cursor}`}
            className="min-h-0 flex-1 outline-offset-[-2px]"
            count={total}
            height={ROW}
            onRange={setRange}
            onKeyDown={keys}
          >
            {(i) => {
              const l = at(i);
              const on = l
                ? picks === "all" || (picked && picked.size > 0 ? picked.has(key(l)) : same(selected, l))
                : false;
              return (
                <Row
                  l={l}
                  i={i}
                  on={on}
                  cursor={i === cursor}
                  grouped={where.grouped}
                  onPick={(e) => {
                    if (!l) return;
                    if (e.shiftKey) void span(i);
                    else if (command(e)) toggle(l, i);
                    else void open(i);
                  }}
                  onMenu={() => l && !on && void open(i)}
                />
              );
            }}
          </VirtualList>
        </ContextMenu>
      )}
    </section>
  );
}

const KIND = { calendar: IconCalendar, contact: IconUser } as const;

function Row({
  l,
  i,
  on,
  cursor,
  grouped,
  onPick,
  onMenu,
}: {
  l: Line | undefined;
  i: number;
  on: boolean;
  cursor: boolean;
  grouped: boolean;
  onPick: (e: React.MouseEvent) => void;
  onMenu: () => void;
}) {
  if (!l)
    return (
      <div className="flex h-full flex-col justify-center gap-2 border-b px-3" aria-hidden="true">
        <div className="h-2.5 w-2/5 bg-hover" />
        <div className="h-2.5 w-4/5 bg-hover" />
      </div>
    );
  const Kind = KIND[l.kind as keyof typeof KIND];
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the list handles the keys for its rows
    <div
      id={`line-${i}`}
      role="option"
      tabIndex={-1}
      aria-selected={on}
      className={cx(
        "group relative flex h-full flex-col justify-center border-b pr-3 pl-4",
        on ? "bg-soft" : "hover:bg-hover",
        cursor && "in-focus-visible:outline-1 -outline-offset-1 outline-blue",
      )}
      onClick={onPick}
      onContextMenu={onMenu}
    >
      {l.unread && (
        <span title="Was unread" className="absolute top-[13px] left-[5px] size-[6px] rounded-full bg-blue" />
      )}
      <div className="flex items-baseline gap-2">
        <span className={cx("min-w-0 flex-1 truncate", l.from ? "font-semibold" : "text-muted")}>
          {l.from || "Unknown sender"}
        </span>
        <span className="shrink-0 text-12 text-muted tabular-nums">{shortDate(l.date, l.zone)}</span>
      </div>
      <div className="flex items-center gap-1.5">
        {l.important && (
          <IconExclamationMark size={13} className="shrink-0 text-red" aria-label="Important" />
        )}
        {Kind && <Kind size={13} className="shrink-0 text-muted" />}
        {l.encrypted && <IconLock size={13} className="shrink-0 text-muted" aria-label="Encrypted" />}
        <span className="min-w-0 flex-1 truncate font-serif">{subjectOf(l)}</span>
        {grouped && l.letters > 1 && (
          <span className="shrink-0 text-12 text-muted" title={plural(l.letters, "letter")}>
            {count(l.letters)}
          </span>
        )}
        {l.risky ? (
          <IconAlertTriangle size={14} className="shrink-0 text-red" aria-label="Risky attachment" />
        ) : (
          l.files && <IconPaperclip size={14} className="shrink-0 text-muted" aria-label="Has attachments" />
        )}
        {/* For the mouse. The keyboard and screen readers have S and the star above the letter. */}
        <span
          role="img"
          aria-label={l.starred ? "Starred" : undefined}
          aria-hidden={!l.starred}
          title={l.starred ? "Remove star" : "Star"}
          className={cx(
            "grid size-5 shrink-0 place-items-center",
            l.starred ? "text-twine" : "text-faint opacity-0 group-hover:opacity-100",
          )}
          onClick={(e) => {
            e.stopPropagation();
            void star([l], !l.starred);
          }}
        >
          {l.starred ? <IconStarFilled size={14} /> : <IconStar size={14} />}
        </span>
      </div>
      <div className="truncate text-12 text-muted">{l.preview || (l.to ? `To ${l.to}` : " ")}</div>
    </div>
  );
}
