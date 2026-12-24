// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconAlertTriangle, IconX } from "@tabler/icons-react";
import { cx, Spinner, Twine } from "@/components/ui";
import { attempt, copyText } from "@/lib/actions";
import { count, plural, size } from "@/lib/format";
import { type Archive, ipc } from "@/lib/ipc";
import { useLibrary } from "@/lib/queries";
import { hush, show, useStore } from "@/lib/store";

export function readingText(a: Archive) {
  const s = a.status;
  if (s.stage === "waiting") return "Waiting to be read";
  if (s.stage === "reading")
    return s.total ? `Reading letters, ${size(s.done)} of ${size(s.total)}` : "Opening the archive";
  if (s.stage === "attachments") return `Reading inside attachments, ${count(s.done)} of ${count(s.total)}`;
  if (s.stage === "paused") return "Paused";
  if (s.stage === "failed") return s.error?.message ?? "Could not be read";
  return "";
}

/** Everything the app has to say goes here, where it covers nothing. */
export function StatusBar({ empty }: { empty: boolean }) {
  const { notice, jobs } = useStore();
  const lib = useLibrary().data;
  const busy = lib?.archives.filter((a) => a.status.stage === "reading" || a.status.stage === "attachments");
  const reading = busy?.[0];
  const open = lib?.archives ?? [];
  const letters = open.reduce((n, a) => n + a.letters, 0);
  const problems = open.reduce((n, a) => n + a.problems, 0);
  const danger = notice?.tone === "danger";
  return (
    <footer className="flex h-[30px] shrink-0 items-center gap-4 border-t bg-panel px-3 text-12 text-muted">
      <div aria-live="polite" className="flex min-w-0 flex-1 items-center gap-2">
        {notice ? (
          <>
            {danger && <IconAlertTriangle size={14} className="shrink-0 text-red" />}
            <span className="min-w-0 truncate text-ink" title={notice.text}>
              {notice.text}
              {notice.error?.hint && <span className="text-muted"> {notice.error.hint}</span>}
            </span>
            {notice.action && (
              <button
                type="button"
                className="link shrink-0 font-semibold"
                onClick={() => {
                  const f = notice.action?.go;
                  hush();
                  f?.();
                }}
              >
                {notice.action.label}
              </button>
            )}
            {notice.error?.detail && (
              <button
                type="button"
                className="link shrink-0"
                onClick={() => void copyText(`${notice.text}\n${notice.error?.detail}`, "Detail copied.")}
              >
                Copy detail
              </button>
            )}
            <button
              type="button"
              aria-label="Dismiss"
              className="grid size-5 shrink-0 place-items-center hover:text-ink"
              onClick={hush}
            >
              <IconX size={13} />
            </button>
          </>
        ) : (
          <>
            <span className={cx("truncate", empty && "hidden")}>
              {plural(letters, "letter")} in {plural(open.length, "open archive")}
            </span>
            {problems > 0 && (
              <button
                type="button"
                className="link shrink-0"
                onClick={() => show({ type: "problems", archive: null })}
              >
                {plural(problems, "problem")} while reading
              </button>
            )}
          </>
        )}
      </div>
      {jobs.map((j) => (
        <div key={j.job} className="flex min-w-0 items-center gap-2">
          <Spinner size={12} />
          <span className="truncate text-ink">{j.doing}</span>
          <div className="w-[110px] shrink-0">
            <Twine done={j.done} total={j.total} label={j.doing} />
          </div>
          {j.total > 0 && <span className="tabular-nums">{Math.floor((j.done / j.total) * 100)}%</span>}
          <button type="button" className="link" onClick={() => void attempt(() => ipc.cancelJob(j.job))}>
            Stop
          </button>
        </div>
      ))}
      {reading && (
        <div className="flex min-w-0 shrink-0 items-center gap-2">
          <span className="max-w-[340px] truncate">
            {reading.name}: {readingText(reading)}
          </span>
          <div className="w-[90px]">
            <Twine done={reading.status.done} total={reading.status.total} label="Reading" />
          </div>
          <button
            type="button"
            className="link"
            onClick={() => void attempt(() => ipc.pauseArchive(reading.id))}
          >
            Pause
          </button>
        </div>
      )}
    </footer>
  );
}
