// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import {
  IconArrowBackUp,
  IconChevronDown,
  IconCode,
  IconMessages,
  IconPrinter,
  IconScale,
  IconShare2,
  IconShieldCheck,
  IconStar,
  IconStarFilled,
} from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Button, cx, DropMenu, Empty, ErrorNotice, IconButton, Spinner } from "@/components/ui";
import { copyText, print, star } from "@/lib/actions";
import {
  fullPerson,
  longDate,
  personLabel,
  plural,
  quoted,
  same,
  shortDate,
  stampDate,
  subjectOf,
  zoneName,
} from "@/lib/format";
import { asError, ipc, type Kind, type Letter, type Opened, type Person } from "@/lib/ipc";
import { canPrint } from "@/lib/platform";
import { useCases, useLetter, useLibrary, useThread } from "@/lib/queries";
import { ask, emptyAsk, enter, openCase, openGone, pick, select, show, useStore } from "@/lib/store";
import { Files } from "./Files";
import { HtmlFrame } from "./HtmlFrame";
import { mark } from "./marks";

const KINDS: Partial<Record<Kind, string>> = {
  calendar: "Appointment",
  contact: "Contact",
  task: "Task",
  note: "Note",
  post: "Posting",
  report: "Delivery report",
};
const NO_WORDS: string[] = [];

export function Reader({ opened }: { opened: Opened | undefined }) {
  const { selected, path, picks } = useStore();
  const { data: letter, error, isPending } = useLetter(selected, path);
  const box = useRef<HTMLElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new letter starts at its top
  useLayoutEffect(() => {
    if (box.current) box.current.scrollTop = 0;
  }, [selected?.archive, selected?.id, path]);

  const many = picks === "all" ? (opened?.letters ?? 0) : picks.length;
  if (many > 1) return <Many count={many} opened={opened} />;
  if (!selected)
    return (
      <div className="min-w-0 flex-1 bg-ground">
        <Empty title="Choose a letter">
          <span>
            Pick one from the list, or pull a year from the shelf. Press <b>?</b> for the keys.
          </span>
        </Empty>
      </div>
    );
  return (
    <main
      ref={box}
      id="letter"
      tabIndex={-1}
      aria-label="Letter"
      className="min-w-0 flex-1 overflow-y-auto bg-ground outline-0"
    >
      {error ? (
        <div className="mx-auto max-w-[620px] p-8">
          <ErrorNotice error={asError(error)} />
        </div>
      ) : isPending || !letter ? (
        <Late />
      ) : (
        <Sheet letter={letter} words={opened?.marks ?? NO_WORDS} />
      )}
    </main>
  );
}

/** Most letters open at once; a spinner that flashes up for them would only be noise. */
function Late() {
  const [on, setOn] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setOn(true), 250);
    return () => clearTimeout(t);
  }, []);
  return on ? (
    <Empty title="Opening the letter">
      <Spinner />
    </Empty>
  ) : null;
}

function Postmark({ letter }: { letter: Letter }) {
  if (letter.date === null) return null;
  const d = stampDate(letter.date, letter.zone);
  return (
    <svg
      width="116"
      height="76"
      viewBox="0 0 116 76"
      className="-rotate-6 text-blue opacity-75"
      aria-hidden="true"
    >
      <g fill="none" stroke="currentColor" strokeWidth="1.3">
        <circle cx="38" cy="38" r="35" />
        <circle cx="38" cy="38" r="26" />
        {[20, 29, 38, 47, 56].map((y) => (
          <path key={y} d={`M${y === 20 || y === 56 ? 69 : 73} ${y}q6-5 11 0t11 0t11 0t8 0`} />
        ))}
      </g>
      <g fill="currentColor" textAnchor="middle" className="font-serif">
        <text x="38" y="35" fontSize="13" fontWeight="600">
          {d.day}
        </text>
        <text x="38" y="49" fontSize="13" fontWeight="600">
          {d.year}
        </text>
      </g>
    </svg>
  );
}

function Sheet({ letter: l, words }: { letter: Letter; words: string[] }) {
  const lib = useLibrary().data;
  const cases = useCases().data;
  const size = lib?.settings.textSize ?? 16;
  const [plain, setPlain] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: each letter starts in its own form
  useEffect(() => setPlain(false), [l.archive, l.id, l.path]);
  const html = l.html !== null && !(plain && l.text) ? l.html : null;
  const what = { items: [{ archive: l.archive, id: l.id }] };
  const nested = l.path.length > 0;
  return (
    <article className="mx-auto my-4 w-[calc(100%-32px)] max-w-[860px] bg-sheet shadow-[0_1px_3px_#00000026]">
      <div className="airmail" />
      <div className="flex min-h-10 flex-wrap items-center gap-0.5 border-b px-3">
        {nested ? (
          <Button variant="plain" className="px-2" onClick={() => enter(l.path.slice(0, -1))}>
            <IconArrowBackUp size={16} />
            Back to the letter it came with
          </Button>
        ) : (
          <>
            <IconButton
              label={l.starred ? "Remove star" : "Star"}
              keys="S"
              onClick={() => void star([l], !l.starred)}
            >
              {l.starred ? <IconStarFilled size={16} className="text-twine" /> : <IconStar size={16} />}
            </IconButton>
            <Button variant="plain" className="px-2" onClick={() => show({ type: "export", what, count: 1 })}>
              <IconShare2 size={16} className="text-muted" />
              Export
            </Button>
          </>
        )}
        {canPrint && (
          <Button variant="plain" className="px-2" onClick={() => void print(what, l.path)}>
            <IconPrinter size={16} className="text-muted" />
            Print
          </Button>
        )}
        {!nested && (
          <Button
            variant="plain"
            className="px-2"
            onClick={() => show({ type: "addToCase", what, count: 1 })}
          >
            <IconScale size={16} className="text-muted" />
            Add to a case
          </Button>
        )}
        <div className="flex-1" />
        {l.html !== null && l.text && (
          <Button variant="plain" className="px-2 text-muted" onClick={() => setPlain(!plain)}>
            {plain ? "Show as sent" : "Show plain text"}
          </Button>
        )}
        <IconButton
          label="Source, headers and checksum"
          keys="Ctrl+U"
          onClick={() => show({ type: "raw", item: l, path: l.path })}
        >
          <IconCode size={16} />
        </IconButton>
      </div>

      <header className="px-7 pt-6 pb-4">
        <div className="float-right ml-4 max-[1180px]:hidden">
          <Postmark letter={l} />
        </div>
        <h1 className="selectable font-serif text-24 leading-[1.25] break-words">{subjectOf(l)}</h1>
        <dl className="mt-3 grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1">
          <Who name="From" list={[l.from]} />
          <Who name="To" list={l.to} />
          <Who name="Cc" list={l.cc} />
          <Who name="Bcc" list={l.bcc} />
          {l.replyTo.length > 0 && !l.replyTo.some((p) => p.address === l.from.address) && (
            <Who name="Reply to" list={l.replyTo} />
          )}
          <dt className="text-muted">Date</dt>
          <dd className="selectable">
            {longDate(l.date, l.zone)}{" "}
            <span className="text-12 text-muted">{l.date !== null && zoneName(l.zone)}</span>
          </dd>
          <Fact k="Kept in" v={l.place} />
          {KINDS[l.kind] && <Fact k="Kind" v={KINDS[l.kind] ?? ""} />}
          {l.labels.length > 0 && <Fact k="Labels" v={l.labels.join(", ")} />}
          {l.facts.map(([k, v]) => (
            <Fact key={k} k={k} v={v} />
          ))}
          {l.cases.length > 0 && (
            <>
              <dt className="text-muted">In case</dt>
              <dd className="flex flex-wrap gap-x-3">
                {l.cases.map((id) => (
                  <button key={id} type="button" className="link" onClick={() => openCase(id)}>
                    {cases?.find((c) => c.id === id)?.name ?? "Open the case"}
                  </button>
                ))}
              </dd>
            </>
          )}
        </dl>
      </header>

      <div className="flex flex-col gap-2 px-7 [&:not(:empty)]:pb-4">
        {l.encrypted && (
          <div className="notice">
            This letter is encrypted. Only its cover can be shown. The key belongs to whoever received it.
          </div>
        )}
        {!nested && <Lost letter={l} />}
        {l.problems.map((p) => (
          <div key={p} className="notice">
            {p}
          </div>
        ))}
        {l.blocked > 0 && html !== null && (
          <div className="flex items-center gap-2 text-12 text-muted">
            <IconShieldCheck size={15} className="shrink-0 text-blue" />
            {plural(l.blocked, "picture")} on the internet {l.blocked === 1 ? "was" : "were"} not fetched, so
            the sender learns nothing.
          </div>
        )}
      </div>

      <Files letter={l} />
      {html !== null ? (
        <div className="bg-[#fcfbf7] pt-2">
          <HtmlFrame
            html={html}
            links={l.links}
            size={size}
            words={words}
            title={`Text of ${subjectOf(l)}`}
          />
        </div>
      ) : (
        <Plain text={l.text ?? ""} size={size} words={words} />
      )}
      {!nested && <Thread letter={l} />}
    </article>
  );
}

/** Says when this letter answers or quotes one that no archive has. */
function Lost({ letter: l }: { letter: Letter }) {
  const revision = useStore((s) => s.revision);
  const { data } = useQuery({
    queryKey: ["goneIn", l.archive, l.id, revision],
    queryFn: () => ipc.goneIn(l),
  });
  const g = data?.[0];
  if (!g) return null;
  return (
    <div className="notice notice-danger items-center">
      <span className="min-w-0 flex-1">
        This letter {g.words > 0 ? "quotes" : "answers"} one{" "}
        {g.who ? (g.guessed ? `probably by ${g.who} ` : `by ${g.who} `) : ""}
        that none of the open archives has.
        {data.length > 1 &&
          ` ${plural(data.length - 1, "more")} further back ${data.length === 2 ? "is" : "are"} missing too.`}
      </span>
      <button type="button" className="link shrink-0" onClick={() => openGone(g.key)}>
        {g.words > 0 ? "Read what is left of it" : "See the missing letter"}
      </button>
    </div>
  );
}

const Fact = ({ k, v }: { k: string; v: string }) => (
  <>
    <dt className="text-muted">{k}</dt>
    <dd className="selectable min-w-0 break-words">{v}</dd>
  </>
);

function Who({ name, list }: { name: string; list: Person[] }) {
  const [all, setAll] = useState(false);
  const known = list.filter((p) => p.name || p.address);
  if (known.length === 0 && name !== "From") return null;
  const shown = all ? known : known.slice(0, 6);
  return (
    <>
      <dt className="text-muted">{name}</dt>
      <dd className="min-w-0">
        {known.length === 0 && <span className="text-muted">Unknown sender</span>}
        {shown.map((p, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: one address can be named twice
          <span key={i}>
            <DropMenu
              trigger={
                <button
                  type="button"
                  className="max-w-full rounded-[2px] text-left break-words hover:underline"
                  title={fullPerson(p)}
                >
                  <span className={cx(name === "From" && "font-semibold")}>{personLabel(p)}</span>
                  {name === "From" && p.name && p.address && <span className="text-muted"> {p.address}</span>}
                </button>
              }
              items={[
                {
                  label: "Letters from this person",
                  onSelect: () => ask({ ...emptyAsk, text: `from:${quoted(p.address || p.name)}` }),
                },
                {
                  label: "Letters to this person",
                  onSelect: () => ask({ ...emptyAsk, text: `to:${quoted(p.address || p.name)}` }),
                },
                null,
                { label: "Copy address", onSelect: () => void copyText(fullPerson(p)) },
              ]}
            />
            {i < shown.length - 1 && ", "}
          </span>
        ))}
        {known.length > shown.length && (
          <button type="button" className="link ml-2" onClick={() => setAll(true)}>
            and {known.length - shown.length} more
          </button>
        )}
      </dd>
    </>
  );
}

const URL_LIKE = /(https?:\/\/[^\s<>"]+[^\s<>".,;:!?)\]}'])/g;

/** Plain text with quoted answers set apart and addresses that can be opened. */
function Plain({ text, size, words }: { text: string; size: number; words: string[] }) {
  const box = useRef<HTMLDivElement>(null);
  const parts = useMemo(() => {
    const out: { deep: number; lines: string[] }[] = [];
    for (const line of text.replace(/\r\n?/g, "\n").slice(0, 2_000_000).split("\n")) {
      const deep = Math.min(6, /^(?:>\s?)+/.exec(line)?.[0].replace(/\s/g, "").length ?? 0);
      const last = out.at(-1);
      const body = deep ? line.replace(/^(?:>\s?)+/, "") : line;
      if (last?.deep === deep) last.lines.push(body);
      else out.push({ deep, lines: [body] });
    }
    return out;
  }, [text]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: new text needs new marks
  useEffect(() => {
    if (box.current) mark(window, box.current, words);
    return () => void CSS.highlights?.delete("found");
  }, [words, text]);
  if (!text.trim()) return <p className="px-7 pb-8 text-muted">This letter has no text of its own.</p>;
  return (
    <div
      ref={box}
      className="selectable max-w-[74ch] px-7 pb-8 font-serif leading-[1.6] break-words whitespace-pre-wrap"
      style={{ fontSize: size }}
    >
      {parts.map((p, i) => (
        <div
          // biome-ignore lint/suspicious/noArrayIndexKey: the text never changes order
          key={i}
          className={cx(p.deep > 0 && "my-1 border-l-2 border-strong pl-3 text-muted")}
          style={{ marginLeft: Math.max(0, p.deep - 1) * 14 }}
        >
          {p.lines
            .join("\n")
            .split(URL_LIKE)
            .map((s, n) =>
              n % 2 ? (
                <button
                  // biome-ignore lint/suspicious/noArrayIndexKey: as above
                  key={n}
                  type="button"
                  className="link inline text-left break-all"
                  onClick={() => show({ type: "link", url: s, shown: s })}
                >
                  {s}
                </button>
              ) : (
                s
              ),
            )}
        </div>
      ))}
    </div>
  );
}

function Thread({ letter }: { letter: Letter }) {
  const lines = useThread(letter).data ?? [];
  const [open, setOpen] = useState(true);
  if (lines.length < 2) return null;
  return (
    <section aria-label="Conversation" className="border-t px-4 py-3">
      <button
        type="button"
        aria-expanded={open}
        className="flex h-7 items-center gap-2 px-3 text-muted hover:text-ink"
        onClick={() => setOpen(!open)}
      >
        <IconMessages size={16} />
        Conversation of {plural(lines.length, "letter")}
        <IconChevronDown size={14} className={cx("transition-transform", !open && "-rotate-90")} />
      </button>
      {open && (
        <ol>
          {lines.map((l) => (
            <li key={l.id}>
              <button
                type="button"
                className="row gap-3 px-3"
                aria-current={same(l, letter)}
                onClick={() => select(l)}
              >
                <span className="w-[86px] shrink-0 text-12 font-normal text-muted tabular-nums">
                  {shortDate(l.date, l.zone)}
                </span>
                <span className="w-[150px] shrink-0 truncate">{l.from || "Unknown sender"}</span>
                <span className="min-w-0 flex-1 truncate font-normal text-muted">{l.preview}</span>
              </button>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

function Many({ count, opened }: { count: number; opened: Opened | undefined }) {
  const picks = useStore((s) => s.picks);
  const what = picks === "all" ? { list: opened?.list } : { items: picks };
  return (
    <div className="min-w-0 flex-1 bg-ground">
      <Empty title={`${plural(count, "letter")} chosen`}>
        <div className="flex flex-wrap justify-center gap-2">
          <Button variant="primary" onClick={() => show({ type: "export", what, count })}>
            Export
          </Button>
          <Button onClick={() => show({ type: "addToCase", what, count })}>Add to a case</Button>
          {canPrint && (
            <Button
              disabled={count > 200}
              title={count > 200 ? "At most 200 letters can be printed at once" : undefined}
              onClick={() => void print(what)}
            >
              Print
            </Button>
          )}
          {picks !== "all" && <Button onClick={() => void star(picks, true)}>Star</Button>}
        </div>
        <button type="button" className="link" onClick={() => pick([])}>
          Choose none
        </button>
      </Empty>
    </div>
  );
}
