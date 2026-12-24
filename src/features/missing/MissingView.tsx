// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconCopy, IconDeviceFloppy, IconGitCompare, IconMailOpened } from "@tabler/icons-react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useDeferredValue, useEffect, useRef, useState } from "react";
import { Button, Empty, ErrorNotice, Segments, Spinner } from "@/components/ui";
import { type ListHandle, VirtualList } from "@/components/ui/VirtualList";
import { attempt, client, copyText, fail, track } from "@/lib/actions";
import { count, longDate, plural, shortDate, subjectOf } from "@/lib/format";
import { type Altered, asError, type FoundAgain, type GoneLine, ipc, type Line } from "@/lib/ipc";
import { useFoundAgain } from "@/lib/queries";
import { jumpTo, say, startJob, useStore } from "@/lib/store";
import { Ledger } from "./Ledger";

export const goneDate = (g: GoneLine) =>
  g.date !== null
    ? g.day
      ? shortDate(g.date, g.zone)
      : longDate(g.date, g.zone)
    : g.by !== null
      ? `Before ${shortDate(g.by)}`
      : "Date unknown";
export const goneWho = (g: GoneLine) =>
  g.who ? (g.guessed ? `Probably ${g.who}` : g.who) : "Unknown writer";

type Tab = "letters" | "quotes" | "found";

export function MissingView() {
  const revision = useStore((s) => s.revision);
  const open = useStore((s) => s.gone);
  const [text, setText] = useState("");
  const words = useDeferredValue(text.trim());
  const found = useFoundAgain();
  const wantsFound = useStore((s) => s.foundOpen);
  const [chosen, setChosen] = useState<Tab>("letters");
  const tab: Tab = wantsFound && found?.total ? "found" : chosen;
  const setTab = (t: Tab) => {
    useStore.setState({ foundOpen: t === "found" });
    setChosen(t);
  };
  const { data, error, isFetching } = useQuery({
    queryKey: ["missing", words, revision],
    queryFn: () => ipc.missing(null, words),
    placeholderData: keepPreviousData,
    staleTime: Number.POSITIVE_INFINITY,
  });
  const quotes = useQuery({ queryKey: ["altered", revision], queryFn: ipc.alteredQuotes });
  const save = async () => {
    track(await attempt(() => ipc.saveMissing(null)), "Writing down the missing letters", "missing letter");
  };
  if (error)
    return (
      <div className="flex-1 border-t p-4">
        <ErrorNotice error={asError(error)} />
      </div>
    );
  if (!data)
    return (
      <div className="grid flex-1 place-content-center justify-items-center gap-3 border-t bg-ground">
        <Spinner size={18} />
        <span className="text-muted">Following every answer back to its letter</span>
      </div>
    );
  const none = data.total === 0 && words === "";
  return (
    <div className="flex min-h-0 flex-1 flex-col border-t bg-ground">
      <header className="shrink-0 border-b px-5 pt-4">
        <div className="flex flex-wrap items-start gap-x-4 gap-y-2">
          <div className="min-w-0 flex-1 basis-[340px]">
            <h1 className="font-serif text-24 leading-tight">
              {none ? "No letter is missing" : plural(data.total, "missing letter")}
            </h1>
            <p className="mt-1 max-w-[78ch] text-muted">
              {none
                ? `Every letter that others answer or quote is here. ${plural(data.searched, "letter")} looked at.`
                : `Other letters answer or quote ${data.total === 1 ? "it" : "them"}, but no open archive has ${data.total === 1 ? "it" : "them"}. The words of ${data.readable === data.total ? (data.total === 1 ? "it" : "all of them") : count(data.readable)} can still be read.`}
            </p>
          </div>
          {!none && (
            <Button onClick={() => void save()}>
              <IconDeviceFloppy size={16} className="text-muted" />
              Save as PDF and CSV
            </Button>
          )}
        </div>
        <Ledger data={data} />
        <div className="flex items-center gap-3 pb-3">
          <Segments
            label="What to look at"
            value={tab}
            options={[
              { value: "letters", label: `Missing letters (${count(data.total)})` },
              ...(found?.total
                ? [{ value: "found" as const, label: `Found again (${count(found.total)})` }]
                : []),
              {
                value: "quotes",
                label: quotes.data
                  ? `Changed quotes (${count(quotes.data.quotes.length)})`
                  : "Changed quotes",
              },
            ]}
            onChange={setTab}
          />
          {tab === "letters" && !none && (
            <input
              className="input max-w-[260px]"
              type="search"
              aria-label="Find among missing letters"
              placeholder="Writer or subject"
              value={text}
              onChange={(e) => setText(e.target.value)}
            />
          )}
          {isFetching && <Spinner />}
        </div>
      </header>
      {tab === "found" && found ? (
        <Found data={found} />
      ) : tab === "quotes" ? (
        <Quotes data={quotes.data ?? null} />
      ) : none ? (
        <div className="flex-1 bg-sheet">
          <Empty title="The conversations are complete">
            Letters without any answer leave no trace, so Letterloft cannot miss them. Quiet months above are
            worth a look.
          </Empty>
        </div>
      ) : (
        <List lines={data.lines} total={data.total} open={open} />
      )}
    </div>
  );
}

function List({ lines, total, open }: { lines: GoneLine[]; total: number; open: string | null }) {
  const at = lines.findIndex((l) => l.key === open);
  const chosen = lines[at] ?? lines[0];
  const list = useRef<ListHandle>(null);
  useEffect(() => {
    if (at >= 0) list.current?.reveal(at);
  }, [at]);
  const move = (e: React.KeyboardEvent) => {
    const now = Math.max(at, 0);
    const to = { ArrowDown: now + 1, ArrowUp: now - 1, Home: 0, End: lines.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    const l = lines[Math.max(0, Math.min(to, lines.length - 1))];
    if (l) useStore.setState({ gone: l.key });
  };
  if (!chosen)
    return (
      <div className="flex-1 bg-sheet">
        <Empty title="No missing letter fits">Try part of a name, or a word of the subject.</Empty>
      </div>
    );
  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex w-[clamp(290px,32%,420px)] shrink-0 flex-col border-r bg-sheet">
        <VirtualList
          ref={list}
          count={lines.length}
          height={62}
          className="min-h-0 flex-1"
          role="listbox"
          tabIndex={0}
          aria-label="Missing letters"
          aria-activedescendant={`gone-${chosen.key}`}
          onKeyDown={move}
        >
          {(i) => {
            const l = lines[i];
            if (!l) return null;
            const on = l.key === chosen.key;
            return (
              <div
                id={`gone-${l.key}`}
                role="option"
                aria-selected={on}
                aria-setsize={lines.length}
                aria-posinset={i + 1}
                tabIndex={-1}
                className="row h-full items-start gap-3 border-b px-4 pt-2 font-normal!"
                onClick={() => useStore.setState({ gone: l.key })}
                onKeyDown={() => {}}
              >
                <Hollow readable={l.words > 0} />
                <span className="min-w-0 flex-1">
                  <span className="flex gap-2">
                    <span className="min-w-0 flex-1 truncate font-semibold">{goneWho(l)}</span>
                    <span className="shrink-0 text-12 text-muted">
                      {l.date !== null ? shortDate(l.date, l.zone) : l.by !== null && `by ${shortDate(l.by)}`}
                    </span>
                  </span>
                  <span className="block truncate font-serif text-15">{subjectOf(l)}</span>
                </span>
              </div>
            );
          }}
        </VirtualList>
        {total > lines.length && (
          <p className="border-t px-4 py-1.5 text-12 text-muted">
            The first {count(lines.length)} are shown. Search to see others.
          </p>
        )}
      </div>
      <Traced key={chosen.key} of={chosen} />
    </div>
  );
}

function Found({ data }: { data: FoundAgain }) {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto bg-sheet px-5 py-4">
      <p className="mb-3 max-w-[78ch] text-muted">
        {data.total === 1 ? "This letter is" : "These letters are"} in “{data.name}”, the archive you added
        last. Your other archives answer or quote {data.total === 1 ? "it" : "them"} but do not have{" "}
        {data.total === 1 ? "it" : "them"}.
        {data.total > data.letters.length && ` The first ${count(data.letters.length)} are shown.`}
      </p>
      <div className="max-w-[760px] border">
        {data.letters.map((l) => (
          <button
            key={l.id}
            type="button"
            className="row not-first:border-t py-1.5"
            onClick={() => jumpTo(l)}
          >
            <Trace line={l} />
          </button>
        ))}
      </div>
    </div>
  );
}

/** An envelope that is only an outline, open when something of the letter was found. */
const Hollow = ({ readable }: { readable: boolean }) => (
  <svg width="26" height="20" viewBox="0 0 26 20" className="mt-1 shrink-0" aria-hidden="true">
    <path
      d="M1.500 5.500h23v13h-23z"
      fill={readable ? "var(--red-soft)" : "none"}
      stroke="var(--red)"
      strokeWidth="1.300"
      strokeDasharray="3 2"
    />
    <path d="M2 6l11 7 11-7" fill="none" stroke="var(--red)" strokeWidth="1.300" strokeDasharray="3 2" />
  </svg>
);

function Traced({ of }: { of: GoneLine }) {
  const { data, error } = useQuery({ queryKey: ["gone", of.key], queryFn: () => ipc.goneLetter(of.key) });
  const size = useStoreSize();
  const [n, setN] = useState(0);
  if (error)
    return (
      <div className="flex-1 bg-ground p-5">
        <ErrorNotice error={asError(error)} />
      </div>
    );
  const v = data?.versions[n];
  return (
    <section aria-label={subjectOf(of)} className="min-w-0 flex-1 overflow-y-auto bg-ground px-6 py-5">
      <div className="mx-auto flex max-w-[760px] flex-col gap-4">
        {v && (
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="primary" onClick={() => jumpTo(v.line)}>
              <IconMailOpened size={16} />
              Open the letter that quotes it
            </Button>
            <Button onClick={() => void copyText(v.text, "The quoted text was copied.")}>
              <IconCopy size={16} className="text-muted" />
              Copy the text
            </Button>
          </div>
        )}
        <article className="traced px-8 pt-6 pb-8">
          <p className="mb-3 font-semibold text-red">
            {of.words > 0
              ? "Read from a quote. This is not the letter itself."
              : "Only its existence is known."}
          </p>
          <h2 className="selectable font-serif text-24 leading-[1.25] break-words">{subjectOf(of)}</h2>
          <dl className="selectable mt-3 grid grid-cols-[64px_1fr] gap-y-0.5">
            <dt className="text-muted">From</dt>
            <dd className="min-w-0 break-words">
              {goneWho(of)}
              {of.address && of.address !== of.who && <span className="text-muted"> {of.address}</span>}
            </dd>
            {v?.to && (
              <>
                <dt className="text-muted">To</dt>
                <dd className="min-w-0 break-words">{v.to}</dd>
              </>
            )}
            <dt className="text-muted">Written</dt>
            <dd>{goneDate(of)}</dd>
          </dl>
          {!data ? (
            <div className="grid h-24 place-items-center">
              <Spinner size={18} />
            </div>
          ) : v ? (
            <div
              className="selectable mt-5 font-serif leading-[28px] break-words whitespace-pre-wrap"
              style={{ fontSize: size }}
            >
              {v.text}
            </div>
          ) : (
            <p className="mt-5 max-w-[60ch] text-muted">
              {of.named
                ? "Letters that answer it name it by its number, but none quotes its words. Another archive, such as a backup or the mail of the other person, may still have it."
                : "None of its words were kept."}
            </p>
          )}
        </article>
        {data && data.versions.length > 0 && (
          <Where
            title={data.versions.length === 1 ? "Quoted in" : `Quoted in ${data.versions.length} letters`}
          >
            {data.versions.map((x, i) => (
              <button
                key={`${x.line.archive}/${x.line.id}/${x.level}`}
                type="button"
                className="row py-1"
                aria-current={i === n && data.versions.length > 1}
                onClick={() => (data.versions.length > 1 ? setN(i) : jumpTo(x.line))}
              >
                <Trace line={x.line} place={x.place} />
              </button>
            ))}
          </Where>
        )}
        {data && data.answers.length > 0 && (
          <Where title="Answered by">
            {data.answers.map((l) => (
              <button
                key={`${l.archive}/${l.id}`}
                type="button"
                className="row py-1"
                onClick={() => jumpTo(l)}
              >
                <Trace line={l} />
              </button>
            ))}
          </Where>
        )}
      </div>
    </section>
  );
}
const useStoreSize = () => {
  const s = client.getQueryData<{ settings: { textSize: number } }>(["library"])?.settings.textSize ?? 16;
  return Math.min(s, 20);
};
const Where = ({ title, children }: { title: string; children: React.ReactNode }) => (
  <div>
    <h3 className="mb-1 text-muted">{title}</h3>
    <div className="border bg-sheet">{children}</div>
  </div>
);
const Trace = ({ line, place }: { line: Line; place?: string }) => (
  <span className="min-w-0 flex-1 font-normal">
    <span className="flex gap-3">
      <span className="min-w-0 flex-1 truncate font-serif text-15">{subjectOf(line)}</span>
      <span className="shrink-0 text-12 text-muted">{shortDate(line.date, line.zone)}</span>
    </span>
    <span className="block truncate text-12 text-muted">
      {line.from}
      {place && ` in ${place}`}
    </span>
  </span>
);

function Quotes({ data }: { data: Altered | null }) {
  const compare = async () => {
    const job = await attempt(ipc.compareQuotes);
    if (job)
      startJob(job, "Comparing quotes with the letters", async (p) => {
        if (p.error) return fail(p.error);
        await client.invalidateQueries({ queryKey: ["altered"] });
        say(`${plural(p.finished?.letters ?? 0, "quote")} compared.`);
      });
  };
  if (!data)
    return (
      <div className="flex-1 bg-sheet">
        <Empty title="Do the quotes say what the letters said?">
          Letterloft can compare every quoted text with the letter it was taken from and show words that were
          changed, added or taken out. Parts that were only left out are not reported.
          <Button variant="primary" onClick={() => void compare()}>
            <IconGitCompare size={16} />
            Compare all quotes
          </Button>
        </Empty>
      </div>
    );
  if (data.quotes.length === 0)
    return (
      <div className="flex-1 bg-sheet">
        <Empty title="Every quote matches its letter">
          {plural(data.compared, "quote")} compared.
          {data.unreadable > 0 && ` ${plural(data.unreadable, "letter")} could not be read for it.`}
          <Button onClick={() => void compare()}>Compare again</Button>
        </Empty>
      </div>
    );
  return (
    <div className="min-h-0 flex-1 overflow-y-auto bg-sheet">
      <p className="border-b px-5 pt-3 pb-2.5 text-muted">
        {plural(data.compared, "quote")} compared. A difference can be harmless, such as a corrected typing
        error, so read both letters.
      </p>
      <ol>
        {data.quotes.map((q) => (
          <li
            key={`${q.quotedIn.archive}/${q.quotedIn.id}/${q.original.id}`}
            className="grid max-w-[1000px] grid-cols-[minmax(0,1fr)_260px] gap-8 px-5 py-5 not-first:border-t"
          >
            <div className="min-w-0">
              <h2 className="font-serif text-18 leading-snug">{subjectOf(q.original)}</h2>
              {q.changes.map((c) => (
                <p
                  key={c.before + c.quoted}
                  className="selectable mt-2 max-w-[70ch] font-serif text-15 leading-[1.7] break-words"
                >
                  {c.before}{" "}
                  {c.was && (
                    <del className="border-b-2 border-[var(--stripe-blue)] bg-soft px-1 no-underline">
                      <span className="sr-only">Letter: </span>
                      {c.was}
                    </del>
                  )}{" "}
                  {c.quoted ? (
                    <ins className="border-b-2 border-dashed border-red px-1 no-underline">
                      <span className="sr-only">Quote: </span>
                      {c.quoted}
                    </ins>
                  ) : (
                    <span className="font-sans text-12 text-red">left out of the quote</span>
                  )}{" "}
                  {c.after}
                </p>
              ))}
            </div>
            <div className="flex flex-col items-start gap-2 text-12">
              <span>
                <span className="border-b-2 border-[var(--stripe-blue)] bg-soft px-1">The letter</span> by{" "}
                {q.original.from}, {shortDate(q.original.date, q.original.zone)}
              </span>
              <Button onClick={() => jumpTo(q.original)}>Open the letter</Button>
              <span>
                <span className="border-b-2 border-dashed border-red px-1">The quote</span> by{" "}
                {q.quotedIn.from}, {shortDate(q.quotedIn.date, q.quotedIn.zone)}
              </span>
              <Button onClick={() => jumpTo(q.quotedIn)}>Open the quote</Button>
            </div>
          </li>
        ))}
      </ol>
    </div>
  );
}
