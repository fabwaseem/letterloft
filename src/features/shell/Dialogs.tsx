// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Button, Dialog, ErrorNotice, Field, Spinner } from "@/components/ui";
import { attempt, copyText, fail, refresh } from "@/lib/actions";
import { linkTrick, size } from "@/lib/format";
import { asError, type Item, ipc } from "@/lib/ipc";
import { type DialogState, dismiss, say, useStore } from "@/lib/store";
import { Preview } from "../attachments/Preview";
import { AddToCase, CaseDialog } from "../evidence/CaseDialogs";
import { ExportDialog } from "../export/ExportDialog";
import { Failures, Problems } from "../library/Problems";
import { SettingsDialog } from "../settings/SettingsDialog";
import { Palette } from "./Palette";
import { Shortcuts } from "./Shortcuts";

export function Dialogs() {
  const d = useStore((s) => s.dialog);
  switch (d?.type) {
    case "settings":
      return <SettingsDialog key={d.page} page={d.page} />;
    case "notices":
      return <Notices />;
    case "shortcuts":
      return <Shortcuts />;
    case "palette":
      return <Palette />;
    case "export":
      return <ExportDialog what={d.what} count={d.count} />;
    case "problems":
      return <Problems archive={d.archive} />;
    case "failures":
      return <Failures job={d.job} />;
    case "raw":
      return <Raw item={d.item} path={d.path} />;
    case "link":
      return <Link url={d.url} shown={d.shown} />;
    case "addToCase":
      return <AddToCase what={d.what} count={d.count} />;
    case "case":
      return <CaseDialog id={d.id} />;
    case "preview":
      return <Preview file={d.file} path={d.path} />;
    case "saveSearch":
      return (
        <Name
          title="Save this search"
          label="Name"
          first={d.query}
          action="Save search"
          go={async (name) => {
            await ipc.saveSearch(name, d.query);
            await refresh();
            say("The search is in the list on the left.");
          }}
        />
      );
    case "rename":
      return (
        <Name
          title="Rename the archive"
          label="Name in Letterloft"
          hint="The file itself keeps its name."
          first={d.name}
          action="Rename"
          go={async (name) => {
            await ipc.renameArchive(d.id, name);
            await refresh();
          }}
        />
      );
    case "confirm":
      return <Confirm d={d} />;
    default:
      return null;
  }
}

function Confirm({ d }: { d: Extract<DialogState, { type: "confirm" }> }) {
  return (
    <Dialog
      title={d.title}
      width={440}
      footer={
        <>
          <Button data-autofocus onClick={dismiss}>
            Cancel
          </Button>
          <Button
            variant={d.danger ? "danger" : "primary"}
            onClick={async () => {
              dismiss();
              try {
                await d.go();
              } catch (e) {
                fail(e);
              }
            }}
          >
            {d.action}
          </Button>
        </>
      }
    >
      <p className="break-words">{d.text}</p>
    </Dialog>
  );
}

function Name({
  title,
  label,
  hint,
  first,
  action,
  go,
}: {
  title: string;
  label: string;
  hint?: string;
  first: string;
  action: string;
  go: (name: string) => Promise<void>;
}) {
  const [name, setName] = useState(first);
  const save = async () => {
    if (!name.trim()) return;
    dismiss();
    try {
      await go(name.trim());
    } catch (e) {
      fail(e);
    }
  };
  return (
    <Dialog
      title={title}
      width={420}
      footer={
        <>
          <Button onClick={dismiss}>Cancel</Button>
          <Button variant="primary" disabled={!name.trim()} onClick={() => void save()}>
            {action}
          </Button>
        </>
      }
    >
      <Field label={label} hint={hint}>
        {(id) => (
          <input
            id={id}
            data-autofocus
            className="input"
            maxLength={120}
            value={name}
            onFocus={(e) => e.target.select()}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void save()}
          />
        )}
      </Field>
    </Dialog>
  );
}

function Link({ url, shown }: { url: string; shown: string }) {
  const trick = linkTrick(shown, url);
  const web = /^(https?|mailto):/i.test(url);
  return (
    <Dialog
      title="Open this link?"
      width={560}
      footer={
        <>
          <Button
            onClick={() => {
              dismiss();
              void copyText(url, "Address copied.");
            }}
          >
            Copy address
          </Button>
          <Button data-autofocus onClick={dismiss}>
            Cancel
          </Button>
          {web && (
            <Button
              variant={trick ? "danger" : "primary"}
              onClick={() => {
                dismiss();
                void attempt(() => ipc.openLink(url));
              }}
            >
              Open in the browser
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-3">
        {trick && <div className="notice notice-danger">{trick}</div>}
        <p>It goes to this address. The page there will know that somebody opened it.</p>
        <div className="selectable max-h-[160px] overflow-y-auto border bg-raised p-3 break-all">{url}</div>
        {!web && <p className="text-muted">Letterloft opens only web and mail addresses.</p>}
      </div>
    </Dialog>
  );
}

/** The licences of everything the app is built with. The list is made by tools/notices.mjs. */
function Notices() {
  const { data, error } = useQuery({
    queryKey: ["notices"],
    queryFn: () => fetch("/third-party.txt").then((r) => r.text()),
    gcTime: 0,
  });
  return (
    <Dialog title="Free software in Letterloft" width={820} height={600}>
      {error ? (
        <ErrorNotice error={asError(error)} />
      ) : (
        <pre className="selectable h-full overflow-auto border bg-raised p-3 font-sans break-words whitespace-pre-wrap">
          {data ?? "Opening the list."}
        </pre>
      )}
    </Dialog>
  );
}

function Raw({ item, path }: { item: Item; path: number[] }) {
  const { data, error } = useQuery({
    queryKey: ["raw", item.archive, item.id, path],
    queryFn: () => ipc.raw(item, path),
    gcTime: 0,
  });
  return (
    <Dialog
      title="Source of the letter"
      width={860}
      height={620}
      footer={
        <>
          <Button disabled={!data} onClick={() => void copyText(data?.text ?? "", "Source copied.")}>
            Copy source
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
      ) : (
        <div className="flex h-full flex-col gap-3">
          <p className="text-muted">
            {data.original
              ? "These are the bytes as they are in the archive."
              : "This kind of archive does not keep letters as text. The source below is rebuilt from its fields; the original headers are kept where the archive has them."}
          </p>
          <div>
            <span className="text-12 text-muted">SHA-256 of {size(data.size)}</span>
            <div className="hash selectable">{data.sha256}</div>
          </div>
          <pre className="selectable min-h-0 flex-1 overflow-auto border bg-raised p-3 font-mono text-12 leading-[1.5] break-all whitespace-pre-wrap">
            {data.text}
          </pre>
          {data.cut && (
            <p className="text-12 text-muted">Only the beginning is shown. An EML export has all of it.</p>
          )}
        </div>
      )}
    </Dialog>
  );
}
