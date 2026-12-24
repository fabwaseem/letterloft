// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Button, Check, Empty, ErrorNotice, Spinner } from "@/components/ui";
import { changeSettings } from "@/lib/actions";
import { count, longDate, plural, size, subjectOf } from "@/lib/format";
import { asError, ipc } from "@/lib/ipc";
import { useLibrary } from "@/lib/queries";
import { jumpTo, useStore } from "@/lib/store";

const PAGE = 25;

export function CopiesView() {
  const revision = useStore((s) => s.revision);
  const lib = useLibrary().data;
  const [from, setFrom] = useState(0);
  const sum = useQuery({
    queryKey: ["copies", revision],
    queryFn: ipc.copies,
    placeholderData: keepPreviousData,
  });
  const groups = useQuery({
    queryKey: ["copyGroups", revision, from],
    queryFn: () => ipc.copyGroups(from, PAGE),
    placeholderData: keepPreviousData,
    enabled: (sum.data?.groups ?? 0) > 0,
  });
  const s = sum.data;
  const error = sum.error ?? groups.error;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto border-t bg-ground">
      <div className="mx-auto flex min-h-full max-w-[980px] flex-col px-6 py-5">
        <header className="mb-4 flex flex-wrap items-end gap-x-6 gap-y-3">
          <div className="min-w-0 flex-1">
            <h1 className="font-serif text-24">
              {s
                ? s.groups
                  ? `${plural(s.extra, "extra copy", "extra copies")}`
                  : "No copies"
                : "Comparing letters"}
            </h1>
            <p className="mt-1 max-w-[70ch] text-muted">
              {s?.groups
                ? `${plural(s.groups, "letter")} ${s.groups === 1 ? "is" : "are"} kept more than once, which takes ${size(s.bytes)}. The archives stay as they are; you can hide the extra copies here and leave them out of exports.`
                : "Letters are compared by sender, date, subject and text, across all open archives."}
            </p>
          </div>
          {s && s.groups > 0 && (
            <Check
              label="Hide extra copies in lists"
              checked={lib?.settings.hideCopies ?? false}
              onChange={(e) => {
                void changeSettings({ hideCopies: e.target.checked }).then(() =>
                  useStore.setState((x) => ({ revision: x.revision + 1 })),
                );
              }}
            />
          )}
        </header>
        {error ? (
          <ErrorNotice error={asError(error)} />
        ) : !s || (s.groups > 0 && !groups.data) ? (
          <div className="grid flex-1 place-items-center">
            <Spinner size={18} />
          </div>
        ) : s.groups === 0 ? (
          <div className="flex-1">
            <Empty title="Every letter is here once">
              Open another archive, such as an old backup, to see what the two have in common.
            </Empty>
          </div>
        ) : (
          <>
            <ol className="flex flex-col gap-3">
              {groups.data?.map((g) => {
                const l = g.letters[0];
                return (
                  l && (
                    <li key={`${l.archive}/${l.id}`} className="border bg-sheet">
                      <div className="flex items-baseline gap-3 border-b px-4 py-2">
                        <span className="min-w-0 flex-1 truncate font-serif text-15">{subjectOf(l)}</span>
                        <span className="shrink-0 text-muted">
                          {g.same
                            ? "Same people, time, words and attachments"
                            : "Same letter, but not the same content"}
                        </span>
                      </div>
                      <div className="px-4 pt-2 text-12 text-muted">
                        {l.from || "Unknown sender"}, {longDate(l.date, l.zone)}
                      </div>
                      <ul className="px-2 pt-1 pb-2">
                        {g.letters.map((c) => (
                          <li key={`${c.archive}/${c.id}`}>
                            <button type="button" className="row" onClick={() => jumpTo(c)}>
                              <span className="min-w-0 flex-1 truncate">{c.place}</span>
                              <span className="shrink-0 text-12 text-muted tabular-nums">{size(c.size)}</span>
                            </button>
                          </li>
                        ))}
                      </ul>
                      {g.total > g.letters.length && (
                        <div className="px-4 pb-2 text-12 text-muted">
                          and {plural(g.total - g.letters.length, "more copy", "more copies")}
                        </div>
                      )}
                    </li>
                  )
                );
              })}
            </ol>
            {s.groups > PAGE && (
              <nav aria-label="Pages" className="mt-4 flex items-center justify-center gap-3">
                <Button disabled={from === 0} onClick={() => setFrom(Math.max(0, from - PAGE))}>
                  Earlier
                </Button>
                <span className="tabular-nums">
                  {count(from + 1)} to {count(Math.min(from + PAGE, s.groups))} of {count(s.groups)}
                </span>
                <Button disabled={from + PAGE >= s.groups} onClick={() => setFrom(from + PAGE)}>
                  Later
                </Button>
              </nav>
            )}
          </>
        )}
      </div>
    </div>
  );
}
