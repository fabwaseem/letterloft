// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Button, Dialog, Empty, ErrorNotice, Spinner } from "@/components/ui";
import { attempt } from "@/lib/actions";
import { count, plural } from "@/lib/format";
import { asError, ipc, type Progress } from "@/lib/ipc";
import { useLibrary } from "@/lib/queries";
import { dismiss, jumpTo, say } from "@/lib/store";

const PAGE = 100;

/** Everything that could not be read, said plainly and in full. */
export function Problems({ archive }: { archive: number | null }) {
  const lib = useLibrary().data;
  const [from, setFrom] = useState(0);
  const { data, error } = useQuery({
    queryKey: ["problems", archive, from, lib?.archives.reduce((n, a) => n + a.problems, 0)],
    queryFn: () => ipc.problems(archive, from, PAGE),
  });
  const nameOf = (id: number) => lib?.archives.find((a) => a.id === id)?.name ?? "";
  const save = async () => {
    const to = await attempt(() => ipc.saveProblems(archive));
    if (to) {
      dismiss();
      say("The list was saved.", {
        action: { label: "Show in folder", go: () => void attempt(() => ipc.showPath(to)) },
      });
    }
  };
  return (
    <Dialog
      title="What could not be read"
      width={820}
      height={560}
      footer={
        <>
          {data && data.total > PAGE && (
            <span className="mr-auto flex items-center gap-2 tabular-nums">
              <Button disabled={from === 0} onClick={() => setFrom(from - PAGE)}>
                Earlier
              </Button>
              {count(from + 1)} to {count(Math.min(from + PAGE, data.total))} of {count(data.total)}
              <Button disabled={from + PAGE >= data.total} onClick={() => setFrom(from + PAGE)}>
                Later
              </Button>
            </span>
          )}
          <Button disabled={!data?.total} onClick={() => void save()}>
            Save this list
          </Button>
          <Button variant="primary" data-autofocus onClick={dismiss}>
            Close
          </Button>
        </>
      }
    >
      {error ? (
        <ErrorNotice error={asError(error)} />
      ) : !data ? (
        <Spinner />
      ) : data.total === 0 ? (
        <Empty title="Everything was read">
          Letterloft found nothing damaged or unknown in these archives.
        </Empty>
      ) : (
        <>
          <p className="mb-3 text-muted">
            {plural(data.total, "item")} {data.total === 1 ? "was" : "were"} damaged or unknown. All other
            letters were read. The archives were not changed.
          </p>
          <table className="grid-table">
            <thead>
              <tr>
                <th>Archive</th>
                <th>Where</th>
                <th>What happened</th>
                <th>
                  <span className="sr-only">Letter</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {data.lines.map((p, i) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: the list only grows
                <tr key={from + i}>
                  <td className="whitespace-nowrap">{nameOf(p.archive)}</td>
                  <td className="selectable break-words">{p.place}</td>
                  <td className="selectable break-words">{p.what}</td>
                  <td>
                    {p.message !== null && (
                      <button
                        type="button"
                        className="link"
                        onClick={() => jumpTo({ archive: p.archive, id: p.message ?? 0 })}
                      >
                        Open
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </Dialog>
  );
}

export function Failures({ job }: { job: Progress }) {
  const f = job.finished;
  if (!f) return null;
  return (
    <Dialog
      title="What could not be saved"
      width={680}
      footer={
        <>
          <Button onClick={() => void attempt(() => ipc.showPath(f.folder))}>Show in folder</Button>
          <Button variant="primary" onClick={dismiss}>
            Close
          </Button>
        </>
      }
    >
      <p className="mb-3 text-muted">
        {plural(f.failures, "item")} could not be saved. Everything else is in the folder
        {f.failures > f.failed.length && ", with the full list in Not exported.csv"}.
      </p>
      <table className="grid-table">
        <tbody>
          {f.failed.map((x, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: a finished list
            <tr key={i}>
              <td className="selectable w-1/2 break-words">{x.what}</td>
              <td className="selectable break-words">{x.why}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </Dialog>
  );
}
