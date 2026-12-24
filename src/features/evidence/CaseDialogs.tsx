// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useState } from "react";
import { Button, Dialog, Field, Spinner } from "@/components/ui";
import { fail } from "@/lib/actions";
import { plural } from "@/lib/format";
import { type CaseFacts, ipc, type What } from "@/lib/ipc";
import { freshCases, useCase, useCases } from "@/lib/queries";
import { dismiss, openCase, say, startJob } from "@/lib/store";

const blank: CaseFacts = { name: "", reference: "", examiner: "", notes: "", prefix: "" };

function Facts({ f, set }: { f: CaseFacts; set: (f: CaseFacts) => void }) {
  const text = (k: keyof CaseFacts) => ({
    className: "input",
    value: f[k],
    onChange: (e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) =>
      set({ ...f, [k]: e.target.value }),
  });
  return (
    <div className="grid grid-cols-2 gap-3">
      <Field label="Name of the case" className="col-span-2">
        {(id) => <input id={id} data-autofocus maxLength={120} {...text("name")} />}
      </Field>
      <Field label="Reference">{(id) => <input id={id} maxLength={80} {...text("reference")} />}</Field>
      <Field label="Prepared by">{(id) => <input id={id} maxLength={120} {...text("examiner")} />}</Field>
      <Field label="Before page numbers" hint={`Pages read ${f.prefix || ""}000001 and so on`}>
        {(id) => <input id={id} maxLength={16} placeholder="Such as SMITH-" {...text("prefix")} />}
      </Field>
      <Field label="Notes for the report" className="col-span-2">
        {(id) => <textarea id={id} rows={3} {...text("notes")} />}
      </Field>
    </div>
  );
}

export function CaseDialog({ id }: { id: number | null }) {
  const old = useCase(id).data;
  if (id !== null && !old)
    return (
      <Dialog title="Edit the case">
        <Spinner />
      </Dialog>
    );
  return <Edit id={id} first={old ?? blank} />;
}

function Edit({ id, first }: { id: number | null; first: CaseFacts }) {
  const [f, setF] = useState<CaseFacts>({
    name: first.name,
    reference: first.reference,
    examiner: first.examiner,
    notes: first.notes,
    prefix: first.prefix,
  });
  const save = async () => {
    try {
      if (id === null) openCase(await ipc.newCase(f));
      else await ipc.changeCase(id, f);
      await freshCases();
      dismiss();
    } catch (e) {
      dismiss();
      fail(e);
    }
  };
  return (
    <Dialog
      title={id === null ? "New case" : "Edit the case"}
      width={540}
      footer={
        <>
          <Button onClick={dismiss}>Cancel</Button>
          <Button variant="primary" disabled={!f.name.trim()} onClick={() => void save()}>
            {id === null ? "Make the case" : "Save"}
          </Button>
        </>
      }
    >
      <Facts f={f} set={setF} />
    </Dialog>
  );
}

export function AddToCase({ what, count }: { what: What; count: number }) {
  const cases = useCases().data;
  const [to, setTo] = useState<number | "new" | null>(null);
  const [f, setF] = useState(blank);
  const chosen = to ?? cases?.[0]?.id ?? "new";
  const add = async () => {
    try {
      const id = chosen === "new" ? await ipc.newCase(f) : chosen;
      const job = await ipc.addToCase(id, what);
      dismiss();
      startJob(job, `Adding ${plural(count, "letter")} to the case`, (p) => {
        void freshCases();
        if (p.error) fail(p.error);
        else
          say(`${plural(p.finished?.letters ?? 0, "letter")} added with checksums.`, {
            action: { label: "Open the case", go: () => openCase(id) },
          });
      });
      await freshCases();
    } catch (e) {
      dismiss();
      fail(e);
    }
  };
  if (!cases) return null;
  return (
    <Dialog
      title={`Add ${plural(count, "letter")} to a case`}
      width={540}
      footer={
        <>
          <Button onClick={dismiss}>Cancel</Button>
          <Button variant="primary" disabled={chosen === "new" && !f.name.trim()} onClick={() => void add()}>
            Add to the case
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {cases.length > 0 && (
          <Field label="Case">
            {(id) => (
              <select
                id={id}
                className="input"
                value={chosen}
                onChange={(e) => setTo(e.target.value === "new" ? "new" : Number(e.target.value))}
              >
                {cases.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
                <option value="new">New case</option>
              </select>
            )}
          </Field>
        )}
        {chosen === "new" && <Facts f={f} set={setF} />}
        <p className="text-12 text-muted">
          Letterloft takes a checksum of each letter and of the whole archive file. For a large archive this
          takes a while.
        </p>
      </div>
    </Dialog>
  );
}
