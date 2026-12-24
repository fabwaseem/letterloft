// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { Tooltip } from "@base-ui/react/tooltip";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { ErrorNotice } from "@/components/ui";
import { addPaths, client, fail, refresh } from "@/lib/actions";
import { plural } from "@/lib/format";
import { asError, ipc, type Library, type LoftEvent } from "@/lib/ipc";
import { useFoundAgain, useLibrary } from "@/lib/queries";
import { onJob, openFound, say, useStore } from "@/lib/store";
import { AttachmentsView } from "../attachments/AttachmentsView";
import { CopiesView } from "../copies/CopiesView";
import { EvidenceView } from "../evidence/EvidenceView";
import { LettersView } from "../letters/LettersView";
import { Welcome } from "../library/Welcome";
import { MissingView } from "../missing/MissingView";
import { PeopleView } from "../people/PeopleView";
import { Dialogs } from "./Dialogs";
import { useShortcuts } from "./Shortcuts";
import { StatusBar } from "./StatusBar";
import { TitleBar } from "./TitleBar";

const VIEW = {
  letters: LettersView,
  attachments: AttachmentsView,
  people: PeopleView,
  copies: CopiesView,
  missing: MissingView,
  evidence: EvidenceView,
};

let due: ReturnType<typeof setTimeout> | undefined;
/** Lists are asked for again at most every two seconds while an archive is being read. */
function renew(soon = false) {
  if (due && !soon) return;
  clearTimeout(due);
  due = setTimeout(
    () => {
      due = undefined;
      void refresh();
      useStore.setState((s) => ({ revision: s.revision + 1 }));
    },
    soon ? 60 : 2000,
  );
}

function hear(e: LoftEvent) {
  if (e.type === "job") onJob(e);
  if (e.type === "open") void addPaths(e.paths);
  if (e.type === "library") renew(true);
  if (e.type === "reading") {
    const before = client.getQueryData<Library>(["library"])?.archives.find((a) => a.id === e.archive);
    client.setQueryData<Library>(
      ["library"],
      (l) =>
        l && {
          ...l,
          archives: l.archives.map((a) =>
            a.id === e.archive ? { ...a, status: e.status, letters: e.letters, problems: e.problems } : a,
          ),
        },
    );
    if (before?.status.stage !== e.status.stage) renew(true);
    else if (before.letters !== e.letters || e.status.stage === "attachments") renew();
  }
}

let started = false;

export function App() {
  const { data: lib, error } = useLibrary();
  const [dark, setDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches);
  const [over, setOver] = useState(false);
  const view = useStore((s) => s.view);
  const empty = lib !== undefined && lib.archives.length === 0;
  useShortcuts(empty || !lib);

  useEffect(() => {
    if (started) return;
    started = true;
    const mq = matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", () => setDark(mq.matches));
    void listen<LoftEvent>("loft", (e) => hear(e.payload))
      .then(() => ipc.waitingPaths())
      .then(addPaths)
      .catch(fail);
    void getCurrentWindow().onDragDropEvent((e) => {
      setOver(e.payload.type === "enter" || e.payload.type === "over");
      if (e.payload.type === "drop") void addPaths(e.payload.paths);
    });
  }, []);

  const ready = lib !== undefined || error !== null;
  const shown = useRef(false);
  useEffect(() => {
    if (!ready || shown.current) return;
    shown.current = true;
    const v = client.getQueryData<Library>(["library"])?.settings.view;
    if (v)
      useStore.setState((s) => ({
        ask: { ...s.ask, order: v.order ?? "newest", grouped: v.grouped ?? false },
      }));
    setTimeout(() => void getCurrentWindow().show(), 0);
  }, [ready]);

  // An archive that closes gaps of the others says so, once.
  const found = useFoundAgain();
  const fresh = useStore((s) => s.fresh);
  useEffect(() => {
    if (!found?.total || !fresh.includes(found.archive)) return;
    useStore.setState({ fresh: fresh.filter((id) => id !== found.archive) });
    say(`${found.name} has ${plural(found.total, "letter")} that your other archives were missing.`, {
      action: { label: "See them", go: openFound },
    });
  }, [found, fresh]);

  const theme = lib?.settings.theme ?? "system";
  const look = theme === "system" ? (dark ? "dark" : "light") : theme;
  useEffect(() => {
    document.documentElement.dataset.theme = look;
  }, [look]);

  const View = VIEW[view];
  return (
    <Tooltip.Provider delay={450} closeDelay={0}>
      <div className="flex h-full flex-col">
        <TitleBar empty={empty || !lib} />
        {error ? (
          <div className="grid flex-1 place-items-center p-8">
            <div className="w-[520px]">
              <ErrorNotice error={asError(error)} />
            </div>
          </div>
        ) : !lib ? (
          <div className="flex-1" />
        ) : empty ? (
          <Welcome />
        ) : (
          <View />
        )}
        {lib && <StatusBar empty={empty} />}
      </div>
      {over && (
        <div className="pointer-events-none fixed inset-2 z-50 grid place-items-center border-2 border-dashed border-blue bg-[var(--scrim)]">
          <div className="bg-sheet px-6 py-4 font-serif text-18">Drop to open. The files are only read.</div>
        </div>
      )}
      <Dialogs />
      <Printer />
    </Tooltip.Provider>
  );
}

/** Holds the finished page while the system asks where to print it. */
function Printer() {
  const html = useStore((s) => s.printing);
  if (!html) return null;
  return (
    <iframe
      title="Page to print"
      sandbox="allow-same-origin allow-modals"
      srcDoc={html}
      className="fixed top-0 left-[-9999px] h-[1000px] w-[800px]"
      onLoad={(e) => {
        const w = e.currentTarget.contentWindow;
        if (!w) return;
        w.addEventListener("afterprint", () => useStore.setState({ printing: null }));
        w.focus();
        w.print();
      }}
    />
  );
}
