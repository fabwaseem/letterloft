// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconAlertTriangle } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Button, Dialog, ErrorNotice, Spinner } from "@/components/ui";
import { longDate, size, subjectOf } from "@/lib/format";
import { asError, type FileLine, ipc } from "@/lib/ipc";
import { LOFT } from "@/lib/platform";
import { dismiss, jumpTo, useStore } from "@/lib/store";
import { openOne, SORT_ICON, saveOne } from "../letters/Files";

/** Shows an attachment without starting the program it belongs to. */
export function Preview({ file: f, path }: { file: FileLine; path: number[] }) {
  const letter = { archive: f.archive, id: f.message };
  const [bad, setBad] = useState(false);
  const picture = f.sort === "picture" && !bad;
  const inside = useQuery({
    queryKey: ["inside", f.archive, f.message, path],
    queryFn: () => ipc.lookInside(letter, path),
    enabled: !picture && !f.risk,
    gcTime: 60_000,
  });
  // The name alone does not tell: what the file holds is looked at as well.
  const checked = useQuery({
    queryKey: ["check", f.archive, f.message, path.slice(0, -1)],
    queryFn: () => ipc.checkFiles(letter, path.slice(0, -1)),
  });
  const risk = checked.data?.[f.idx] ?? f.risk;
  const Icon = SORT_ICON[f.sort];
  const here = useStore((s) => s.view === "letters" && s.selected?.id === f.message);
  return (
    <Dialog
      title={f.name}
      width={820}
      height={620}
      footer={
        <>
          <span className="mr-auto min-w-0 truncate text-12 text-muted">
            {size(f.size)}, with “{subjectOf(f)}” of {longDate(f.date)}
          </span>
          {!here && <Button onClick={() => jumpTo(letter)}>Show the letter</Button>}
          <Button
            disabled={risk !== null || checked.isPending}
            title={risk ? "Risky files are not opened from here" : undefined}
            onClick={() => void openOne(letter, path, f.name)}
          >
            Open a copy
          </Button>
          <Button
            variant="primary"
            data-autofocus
            onClick={() => {
              dismiss();
              void saveOne(letter, path, f.name, risk);
            }}
          >
            Save
          </Button>
        </>
      }
    >
      <div className="flex h-full flex-col gap-3">
        {risk && (
          <div className="notice notice-danger">
            <IconAlertTriangle size={16} className="mt-px shrink-0 text-red" />
            <div>This file is risky. {risk} It was not opened, and Letterloft will not start it.</div>
          </div>
        )}
        {picture ? (
          <div className="grid min-h-0 flex-1 place-items-center overflow-hidden bg-hover">
            <img
              src={`${LOFT}/part/${f.archive}/${f.message}/${path.join("-")}`}
              alt={f.name}
              className="max-h-full max-w-full object-contain"
              onError={() => setBad(true)}
            />
          </div>
        ) : inside.isLoading ? (
          <div className="grid flex-1 place-items-center">
            <Spinner size={18} />
          </div>
        ) : inside.error ? (
          <ErrorNotice error={asError(inside.error)} />
        ) : inside.data ? (
          <>
            <div className="text-12 text-muted">
              The words inside, without layout, pictures or macros. Open a copy to see it as it was made.
            </div>
            <pre className="selectable min-h-0 flex-1 overflow-auto border bg-raised p-4 font-serif text-15 leading-[1.55] break-words whitespace-pre-wrap">
              {inside.data}
            </pre>
          </>
        ) : (
          <div className="grid flex-1 place-items-center text-center text-muted">
            <div>
              <Icon size={44} stroke={1.2} className="mx-auto mb-2 text-blue" />
              {risk
                ? "The contents of risky files are not shown."
                : "There are no words to show in this kind of file."}
            </div>
          </div>
        )}
      </div>
    </Dialog>
  );
}
