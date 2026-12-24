// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useState } from "react";
import { Button, Check, cx, Dialog, Field } from "@/components/ui";
import { attempt, track } from "@/lib/actions";
import { plural } from "@/lib/format";
import { type Format, ipc, type What } from "@/lib/ipc";
import { dismiss } from "@/lib/store";

const FORMATS: { id: Format; name: string; text: string }[] = [
  {
    id: "pdf",
    name: "PDF",
    text: "To read or print. Letters with page numbers, pictures and a list of contents.",
  },
  {
    id: "eml",
    name: "EML",
    text: "One file for each letter, with headers and attachments. Any mail program opens it.",
  },
  {
    id: "mbox",
    name: "MBOX",
    text: "One mailbox for each folder. For Thunderbird, Apple Mail and archives.",
  },
  { id: "csv", name: "CSV", text: "A table with dates, people, subjects and text. For Excel or a database." },
];
let last = {
  format: "pdf" as Format,
  to: "",
  keepFolders: true,
  separate: false,
  attachments: true,
  skipCopies: false,
};

export function ExportDialog({ what, count }: { what: What; count: number }) {
  const [o, setO] = useState(last);
  const [busy, setBusy] = useState(false);
  const change = (part: Partial<typeof last>) => setO((v) => ({ ...v, ...part }));
  const many = count > 1;
  const choose = async () => {
    const to = await attempt(() => ipc.pickFolder("Where should the letters go?"));
    if (to) change({ to });
    return to;
  };
  const go = async () => {
    const to = o.to || (await choose());
    if (!to) return;
    setBusy(true);
    last = { ...o, to };
    const job = await attempt(() => ipc.export({ ...o, to, what }));
    setBusy(false);
    if (job) {
      dismiss();
      track(job, `Exporting ${plural(count, "letter")}`, "letter");
    }
  };
  return (
    <Dialog
      title={`Export ${plural(count, "letter")}`}
      width={600}
      busy={busy}
      footer={
        <>
          <Button onClick={dismiss}>Cancel</Button>
          <Button variant="primary" disabled={busy} onClick={() => void go()}>
            {o.to ? `Export as ${o.format.toUpperCase()}` : "Choose a folder and export"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <fieldset>
          <legend className="sr-only">Format</legend>
          <div className="grid grid-cols-2 gap-2">
            {FORMATS.map((f) => (
              <label
                key={f.id}
                className={cx(
                  "flex gap-2 rounded-[3px] border p-2.5 has-focus-visible:outline-2 has-focus-visible:outline-blue",
                  o.format === f.id ? "border-blue bg-soft" : "bg-raised hover:border-strong",
                )}
              >
                <input
                  type="radio"
                  name="format"
                  className="mt-[3px] accent-[var(--blue)]"
                  data-autofocus={o.format === f.id || undefined}
                  checked={o.format === f.id}
                  onChange={() => change({ format: f.id })}
                />
                <span>
                  <span className="font-semibold">{f.name}</span>
                  <span className="block text-12 text-muted">{f.text}</span>
                </span>
              </label>
            ))}
          </div>
        </fieldset>
        <div className="flex flex-col gap-2">
          {o.format !== "csv" && many && (o.format !== "pdf" || o.separate) && (
            <Check
              label="Keep the folders of the archive"
              checked={o.keepFolders}
              onChange={(e) => change({ keepFolders: e.target.checked })}
            />
          )}
          {o.format === "pdf" && (
            <>
              {many && (
                <Check
                  label="A separate PDF for each letter"
                  hint="Otherwise they are bound together, 400 letters to a file"
                  checked={o.separate}
                  onChange={(e) => change({ separate: e.target.checked })}
                />
              )}
              <Check
                label="Save the attachments next to the PDF"
                checked={o.attachments}
                onChange={(e) => change({ attachments: e.target.checked })}
              />
            </>
          )}
          {many && (
            <Check
              label="Leave out extra copies"
              checked={o.skipCopies}
              onChange={(e) => change({ skipCopies: e.target.checked })}
            />
          )}
        </div>
        <Field label="Save in" hint="Letterloft makes a new folder there and never writes over anything.">
          {(id) => (
            <div className="flex gap-2">
              <input
                id={id}
                className="input"
                readOnly
                value={o.to}
                placeholder="No folder chosen yet"
                title={o.to}
              />
              <Button onClick={() => void choose()}>Choose</Button>
            </div>
          )}
        </Field>
        {o.format === "pdf" && (
          <p className="text-12 text-muted">
            Letters are set anew for paper. Wide tables and complicated layouts are simplified; EML keeps the
            original.
          </p>
        )}
      </div>
    </Dialog>
  );
}
