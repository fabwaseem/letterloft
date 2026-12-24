// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconFolderCheck, IconPackageExport, IconPlus, IconTrash } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { Button, cx, Empty, ErrorNotice, IconButton, Segments, Spinner } from "@/components/ui";
import { attempt, copyText, fail, track } from "@/lib/actions";
import { longDate, plural, shortDate, size, subjectOf } from "@/lib/format";
import { asError, type Case, type CaseItem, ipc, type Progress } from "@/lib/ipc";
import { freshCases, useCase, useCases } from "@/lib/queries";
import { jumpTo, openCase, openGone, say, show, startJob, useStore } from "@/lib/store";
import { goneWho } from "../missing/MissingView";

export function EvidenceView() {
  const cases = useCases();
  const id = useStore((s) => s.caseId);
  const list = cases.data ?? [];
  const current = list.find((c) => c.id === id)?.id ?? list[0]?.id ?? null;
  const add = () => show({ type: "case", id: null });
  if (cases.error)
    return (
      <div className="flex-1 border-t p-4">
        <ErrorNotice error={asError(cases.error)} />
      </div>
    );
  if (!cases.data) return <div className="flex-1 border-t" />;
  if (list.length === 0)
    return (
      <div className="flex-1 border-t bg-ground">
        <Empty title="No cases yet">
          <span>
            A case holds letters you want to show to somebody else. Each gets a checksum and a page number,
            and every step is written into a log. The result is a folder with the letters, a report and a list
            of checksums.
          </span>
          <Button variant="primary" onClick={add}>
            New case
          </Button>
          <span className="text-12">Letterloft records what it did. That is not a legal certification.</span>
        </Empty>
      </div>
    );
  return (
    <div className="flex min-h-0 flex-1 border-t">
      <aside className="flex w-[230px] shrink-0 flex-col overflow-y-auto bg-panel pb-3">
        <div className="flex items-center pt-2 pr-1 pl-3">
          <h2 className="flex-1 text-muted">Cases</h2>
          <IconButton label="New case" onClick={add}>
            <IconPlus size={16} />
          </IconButton>
        </div>
        {list.map((c) => (
          <button
            key={c.id}
            type="button"
            className="row min-h-[44px] pl-3"
            aria-current={c.id === current}
            onClick={() => openCase(c.id)}
          >
            <span className="min-w-0">
              <span className="block truncate">{c.name}</span>
              <span className="block truncate text-12 font-normal text-muted">
                {c.reference ? `${c.reference}, ` : ""}
                {plural(c.letters, "letter")}
              </span>
            </span>
          </button>
        ))}
      </aside>
      {current !== null && <OneCase key={current} id={current} />}
    </div>
  );
}

function OneCase({ id }: { id: number }) {
  const { data: c, error } = useCase(id);
  const [tab, setTab] = useState<"letters" | "story" | "archives" | "log">("letters");
  if (error)
    return (
      <div className="flex-1 p-4">
        <ErrorNotice error={asError(error)} />
      </div>
    );
  if (!c)
    return (
      <div className="grid flex-1 place-items-center bg-ground">
        <Spinner size={18} />
      </div>
    );
  const make = async () => {
    track(await attempt(() => ipc.packageCase(id)), `Making the package for ${c.name}`, "letter");
  };
  const check = async () => {
    const job = await attempt(() => ipc.checkSources(id));
    if (job)
      startJob(job, "Comparing archives with their checksums", (p: Progress) => {
        void freshCases();
        setTab("archives");
        if (p.error) say(p.error.message, { tone: "danger", error: p.error });
        else if (p.finished?.failures)
          say(`${plural(p.finished.failures, "archive")} did not match. See the log.`, { tone: "danger" });
        else say("Every archive is the same as when it was first recorded.");
      });
  };
  const remove = () =>
    show({
      type: "confirm",
      title: `Delete the case ${c.name}?`,
      text: "Its list of letters, notes and log are deleted. Packages you already made and the archives themselves stay.",
      action: "Delete case",
      danger: true,
      go: async () => {
        await ipc.deleteCase(id);
        openCase(null);
        await freshCases();
        say("The case was deleted.");
      },
    });
  return (
    <section aria-label={c.name} className="flex min-w-0 flex-1 flex-col bg-ground">
      <header className="shrink-0 border-b bg-sheet px-6 pt-5 pb-3">
        <div className="flex items-start gap-3">
          <div className="min-w-0 flex-1">
            <h1 className="selectable font-serif text-24 leading-tight break-words">{c.name}</h1>
            <p className="selectable mt-1 text-muted">
              {[
                c.reference && `Reference ${c.reference}`,
                c.examiner && `Prepared by ${c.examiner}`,
                `Begun ${shortDate(c.created)}`,
              ]
                .filter(Boolean)
                .join(". ")}
              .
            </p>
            {c.notes && <p className="selectable mt-2 max-w-[80ch] whitespace-pre-wrap">{c.notes}</p>}
          </div>
          <Button onClick={() => show({ type: "case", id })}>Edit</Button>
          <IconButton label="Delete the case" onClick={remove}>
            <IconTrash size={16} />
          </IconButton>
        </div>
        <div className="mt-4 flex flex-wrap items-center gap-2">
          <Segments
            label="Part of the case"
            value={tab}
            options={[
              { value: "letters", label: `Letters (${c.items.length})` },
              { value: "story", label: "Gaps" },
              { value: "archives", label: `Archives (${c.sources.length})` },
              { value: "log", label: `Log (${c.log.length})` },
            ]}
            onChange={setTab}
          />
          <div className="flex-1" />
          <Button disabled={c.items.length === 0} onClick={() => void check()}>
            <IconFolderCheck size={16} className="text-muted" />
            Check archives
          </Button>
          <Button variant="primary" disabled={c.items.length === 0} onClick={() => void make()}>
            <IconPackageExport size={16} />
            Make the package
          </Button>
        </div>
      </header>
      {!c.logIntact && (
        <div className="notice notice-danger">
          The log has been changed outside Letterloft: at least one line no longer fits the one before it.
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto bg-sheet">
        {tab === "letters" ? (
          <Letters c={c} />
        ) : tab === "story" ? (
          <Gaps c={c} />
        ) : tab === "archives" ? (
          <Sources c={c} />
        ) : (
          <Log c={c} />
        )}
      </div>
      <footer className="shrink-0 border-t bg-panel px-6 py-1.5 text-12 text-muted">
        Letterloft records checksums and steps so that others can repeat the comparison. It is not a legal
        certification.
      </footer>
    </section>
  );
}

function Letters({ c }: { c: Case }) {
  if (c.items.length === 0)
    return (
      <Empty title="No letters in this case">
        Open a letter, or choose several, and click Add to a case.
        <Button onClick={() => useStore.setState({ view: "letters" })}>Go to the letters</Button>
      </Empty>
    );
  return (
    <table className="grid-table">
      <thead>
        <tr>
          <th className="w-10 pl-6 text-right">No.</th>
          <th>Letter</th>
          <th className="w-[30%]">Note for the report</th>
          <th className="w-[250px] max-[1250px]:hidden">Checksum, SHA-256</th>
          <th className="w-10">
            <span className="sr-only">Remove</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {c.items.map((i, n) => (
          <Row key={i.id} c={c} i={i} n={n + 1} />
        ))}
      </tbody>
    </table>
  );
}

function Row({ c, i, n }: { c: Case; i: CaseItem; n: number }) {
  const [note, setNote] = useState(i.note);
  useEffect(() => setNote(i.note), [i.note]);
  const save = async () => {
    if (note === i.note) return;
    await attempt(() => ipc.noteOnItem(c.id, i.id, note));
    await freshCases();
  };
  const remove = async () => {
    try {
      await ipc.removeFromCase(c.id, [i.id]);
    } catch (e) {
      return fail(e);
    }
    await freshCases();
    say("The letter was taken out of the case. The log keeps a line about it.", {
      action: i.available
        ? {
            label: "Undo",
            go: async () => {
              const job = await attempt(() =>
                ipc.addToCase(c.id, { items: [{ archive: i.archive, id: i.message }] }),
              );
              if (job) startJob(job, "Adding the letter", () => void freshCases());
            },
          }
        : undefined,
    });
  };
  return (
    <tr>
      <td className="pl-6 text-right text-muted tabular-nums">{n}</td>
      <td className="min-w-0">
        <button
          type="button"
          disabled={!i.available}
          className={cx("text-left font-serif text-15", i.available && "hover:underline")}
          onClick={() => jumpTo({ archive: i.archive, id: i.message })}
        >
          {subjectOf(i)}
        </button>
        <div className="text-12 text-muted">
          {i.sender || "Unknown sender"}, {longDate(i.date, i.zone)}
          <br />
          {i.place}
          {!i.available && " (this archive is not in the library now)"}
        </div>
      </td>
      <td>
        <textarea
          aria-label={`Note on ${subjectOf(i)}`}
          rows={2}
          className="input"
          placeholder="Why this letter matters"
          value={note}
          onChange={(e) => setNote(e.target.value)}
          onBlur={() => void save()}
        />
      </td>
      <td className="max-[1250px]:hidden">
        <button
          type="button"
          className="hash text-left hover:underline"
          title="Copy"
          onClick={() => void copyText(i.sha256, "Checksum copied.")}
        >
          {i.sha256}
        </button>
      </td>
      <td>
        <IconButton label="Take out of the case" onClick={() => void remove()}>
          <IconTrash size={15} />
        </IconButton>
      </td>
    </tr>
  );
}

/** What the open archives still know about the conversations of a case. */
function Gaps({ c }: { c: Case }) {
  const revision = useStore((s) => s.revision);
  const { data, error } = useQuery({
    queryKey: ["story", c.id, c.items.length, revision],
    queryFn: () => ipc.caseStory(c.id),
  });
  if (c.items.length === 0)
    return (
      <Empty title="Nothing to compare yet">
        Add a letter first. Letterloft then looks for the rest of its conversation in every open archive.
      </Empty>
    );
  if (error)
    return (
      <div className="p-6">
        <ErrorNotice error={asError(error)} />
      </div>
    );
  if (!data)
    return (
      <div className="grid h-full place-items-center">
        <Spinner size={18} />
      </div>
    );
  const add = async () => {
    const job = await attempt(() => ipc.addRest(c.id));
    if (job)
      startJob(job, "Adding letters to the case", (p) => {
        void freshCases();
        if (p.error) return fail(p.error);
        say(`${plural(p.finished?.letters ?? 0, "letter")} added to the case.`);
      });
  };
  return (
    <div className="grid min-h-full grid-cols-2 max-[1150px]:min-h-0 max-[1150px]:grid-cols-1">
      <section className="border-r px-6 py-4 max-[1150px]:border-r-0">
        <div className="flex items-start gap-3">
          <div className="min-w-0 flex-1">
            <h2 className="font-serif text-18">
              {data.restTotal === 0
                ? "The case has every letter there is"
                : `${plural(data.restTotal, "letter")} not in the case yet`}
            </h2>
            <p className="mt-1 text-muted">
              {data.restTotal === 0
                ? "No open archive holds another letter of these conversations."
                : "They belong to the same conversations. Copies from other archives are counted once."}
            </p>
          </div>
          {data.restTotal > 0 && (
            <Button onClick={() => void add()}>
              <IconPlus size={16} className="text-muted" />
              Add {data.restTotal === 1 ? "it" : "them"}
            </Button>
          )}
        </div>
        <ul className="mt-3 border-t">
          {data.rest.map((l) => (
            <li key={`${l.archive}/${l.id}`} className="border-b">
              <button type="button" className="row py-1.5" onClick={() => jumpTo(l)}>
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-serif text-15">{subjectOf(l)}</span>
                  <span className="block truncate text-12 text-muted">{l.from}</span>
                </span>
                <span className="text-12 text-muted">{shortDate(l.date, l.zone)}</span>
              </button>
            </li>
          ))}
        </ul>
      </section>
      <section className="px-6 py-4">
        <h2 className="font-serif text-18">
          {data.missing.length === 0
            ? "No letter is missing"
            : `${plural(data.missing.length, "letter")} missing from every archive`}
        </h2>
        <p className="mt-1 text-muted">
          {data.missing.length === 0
            ? "Every letter that these conversations answer or quote is there."
            : "The package lists them, with the words that others quoted and where each trace was found."}
        </p>
        <ul className="mt-3 border-t">
          {data.missing.map((g) => (
            <li key={g.key} className="border-b">
              <button type="button" className="row py-1.5" onClick={() => openGone(g.key)}>
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-serif text-15">{subjectOf(g)}</span>
                  <span className="block truncate text-12 text-muted">
                    {goneWho(g)}
                    {g.words > 0 ? `, ${plural(g.words, "word")} can be read` : ", nothing was quoted"}
                  </span>
                </span>
                <span className="text-12 text-muted">
                  {g.date !== null ? shortDate(g.date, g.zone) : g.by !== null && `before ${shortDate(g.by)}`}
                </span>
              </button>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}

const Sources = ({ c }: { c: Case }) =>
  c.sources.length === 0 ? (
    <Empty title="No archives recorded">An archive is recorded with the first letter taken from it.</Empty>
  ) : (
    <table className="grid-table">
      <thead>
        <tr>
          <th className="pl-6">Archive file</th>
          <th>Size</th>
          <th>Recorded</th>
          <th>Checksum, SHA-256</th>
        </tr>
      </thead>
      <tbody>
        {c.sources.map((s) => (
          <tr key={s.path}>
            <td className="selectable pl-6 break-all">{s.path}</td>
            <td className="whitespace-nowrap">{size(s.size)}</td>
            <td className="whitespace-nowrap">{longDate(s.hashed)}</td>
            <td className="hash selectable">{s.sha256}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );

const Log = ({ c }: { c: Case }) => (
  <table className="grid-table">
    <thead>
      <tr>
        <th className="pl-6">When</th>
        <th>What</th>
        <th>Detail</th>
        <th>Link to the line before</th>
      </tr>
    </thead>
    <tbody>
      {[...c.log].reverse().map((l) => (
        <tr key={l.hash}>
          <td className="pl-6 whitespace-nowrap">{longDate(l.at)}</td>
          <td className="whitespace-nowrap">{l.action}</td>
          <td className="selectable break-words">{l.detail}</td>
          <td className="hash" title={l.hash}>
            {l.hash.slice(0, 16)}
          </td>
        </tr>
      ))}
    </tbody>
  </table>
);
