// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useState } from "react";
import { Button, Check, cx, Dialog, Segments } from "@/components/ui";
import { attempt, changeSettings, refresh } from "@/lib/actions";
import { plural } from "@/lib/format";
import { ipc, type Library, type Theme } from "@/lib/ipc";
import { useLibrary } from "@/lib/queries";
import { dismiss, say, show, useStore } from "@/lib/store";

const PAGES = [
  { id: "look", name: "Appearance" },
  { id: "reading", name: "Reading and printing" },
  { id: "data", name: "Your data" },
  { id: "about", name: "About" },
] as const;
type Page = (typeof PAGES)[number]["id"];

export function SettingsDialog({ page: first = "look" }: { page?: Page }) {
  const [page, setPage] = useState<Page>(first);
  const lib = useLibrary().data;
  if (!lib) return null;
  return (
    <Dialog title="Settings" width={760} height={520}>
      <div className="flex h-full gap-6 border-t pt-4">
        <nav aria-label="Settings" className="w-[180px] shrink-0">
          {PAGES.map((p) => (
            <button
              key={p.id}
              type="button"
              className="row h-[30px]"
              aria-current={page === p.id}
              onClick={() => setPage(p.id)}
            >
              {p.name}
            </button>
          ))}
        </nav>
        <div className="flex min-w-0 flex-1 flex-col gap-5 overflow-y-auto pr-1 pb-2">
          {page === "look" && <Look lib={lib} />}
          {page === "reading" && <Reading lib={lib} />}
          {page === "data" && <Data lib={lib} />}
          {page === "about" && <About lib={lib} />}
        </div>
      </div>
    </Dialog>
  );
}

const Line = ({ name, children, hint }: { name: string; children: React.ReactNode; hint?: string }) => (
  <div>
    <h3 className="mb-1.5 font-semibold">{name}</h3>
    {children}
    {hint && <p className="mt-1.5 max-w-[60ch] text-12 text-muted">{hint}</p>}
  </div>
);

function Look({ lib }: { lib: Library }) {
  return (
    <>
      <Line name="Theme">
        <Segments<Theme>
          label="Theme"
          value={lib.settings.theme}
          options={[
            { value: "system", label: "Like the system" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
          onChange={(theme) => void changeSettings({ theme })}
        />
      </Line>
      <Line
        name="Size of letter text"
        hint="Letters that set their own size keep it. Everything else in the window stays as it is."
      >
        <div className="flex items-center gap-3">
          <input
            type="range"
            aria-label="Size of letter text"
            min={13}
            max={24}
            step={1}
            className="w-[200px] accent-[var(--blue)]"
            value={lib.settings.textSize}
            onChange={(e) => void changeSettings({ textSize: Number(e.target.value) })}
          />
          <span className="tabular-nums">{lib.settings.textSize} px</span>
        </div>
        <p className="mt-2 border bg-raised p-3 font-serif" style={{ fontSize: lib.settings.textSize }}>
          The rye was late again, so the ferry went without it.
        </p>
      </Line>
    </>
  );
}

function Reading({ lib }: { lib: Library }) {
  return (
    <>
      <Line name="Safety" hint="These cannot be switched off.">
        <ul className="list-disc pl-5 text-muted">
          <li>Pictures on the internet are never fetched.</li>
          <li>Scripts, forms and embedded pages are taken out before a letter is shown.</li>
          <li>Links show their real address before they open.</li>
        </ul>
      </Line>
      <Line name="Search">
        <Check
          label="Read the words inside attachments"
          hint="PDF, Word, Excel, PowerPoint, OpenDocument, text and zip files. Applies to archives opened from now on."
          checked={lib.settings.readAttachments}
          onChange={(e) => void changeSettings({ readAttachments: e.target.checked })}
        />
      </Line>
      <Line name="Lists">
        <Check
          label="Hide extra copies"
          hint="A letter that is in several archives is listed once"
          checked={lib.settings.hideCopies}
          onChange={(e) =>
            void changeSettings({ hideCopies: e.target.checked }).then(() =>
              useStore.setState((s) => ({ revision: s.revision + 1 })),
            )
          }
        />
      </Line>
      <Line name="Paper for PDF">
        <Segments
          label="Paper for PDF"
          value={lib.settings.paper}
          options={[
            { value: "a4", label: "A4" },
            { value: "letter", label: "US Letter" },
          ]}
          onChange={(paper) => void changeSettings({ paper })}
        />
      </Line>
    </>
  );
}

function Data({ lib }: { lib: Library }) {
  const save = async () => {
    const to = await attempt(ipc.exportOwnData);
    if (to) {
      dismiss();
      say("Your data was saved.", {
        action: { label: "Show in folder", go: () => void attempt(() => ipc.showPath(to)) },
      });
    }
  };
  return (
    <>
      <Line
        name="Where Letterloft keeps its index"
        hint="The index, your stars, searches and cases are kept here. Your archives stay where they are and are never copied or changed."
      >
        <div className="flex gap-2">
          <input
            className="input"
            readOnly
            aria-label="Data folder"
            value={lib.dataFolder}
            title={lib.dataFolder}
          />
          <Button onClick={() => void attempt(() => ipc.showPath(null))}>Show</Button>
        </div>
      </Line>
      <Line
        name="Take your data with you"
        hint="Saves the list of archives, stars, saved searches, cases and settings as one JSON file that any program can read."
      >
        <Button onClick={() => void save()}>Export my data</Button>
      </Line>
      <Line name="Recent searches">
        <Button
          disabled={lib.recent.length === 0}
          onClick={() =>
            void attempt(ipc.forgetRecent)
              .then(refresh)
              .then(() => say("Recent searches were forgotten."))
          }
        >
          Forget {plural(lib.recent.length, "search", "searches")}
        </Button>
      </Line>
      <Line
        name="Network"
        hint="Letterloft sends nothing about you or your mail to anyone. It has no accounts and no tracking."
      >
        <p className="text-muted">
          Letterloft makes no connections at all. Web addresses open in your browser, and only when you click
          them.
        </p>
      </Line>
    </>
  );
}

const SOURCE = "https://github.com/fabwaseem/letterloft";

function About({ lib }: { lib: Library }) {
  const web = (url: string, text: string) => (
    <button type="button" className="link" onClick={() => void attempt(() => ipc.openLink(url))}>
      {text}
    </button>
  );
  return (
    <>
      <div>
        <h3 className="font-serif text-18">Letterloft {lib.version}</h3>
        <p className="mt-1 max-w-[60ch] text-muted">
          Reads old mail archives without changing them. Reports and checksums made here record what the
          program did; they are not a legal certification.
        </p>
      </div>
      <Line name="Updates">
        <p className="text-muted">
          Letterloft does not look for updates by itself. New versions are listed under{" "}
          {web(`${SOURCE}/releases`, "releases")}.
        </p>
      </Line>
      <Line name="Made by">{web("https://fabwaseem.com/", "Waseem Anjum")}</Line>
      <Line name="Licence">
        <p className="text-muted">
          Copyright © 2026 Waseem Anjum. Free software under the{" "}
          {web("https://www.gnu.org/licenses/agpl-3.0.html", "GNU AGPL, version 3")}, without any warranty.
        </p>
      </Line>
      <Line name="Source code">{web(SOURCE, "github.com/fabwaseem/letterloft")}</Line>
      <Line name="Built with">
        <button type="button" className="link" onClick={() => show({ type: "notices" })}>
          Free software and its licences
        </button>
      </Line>
      <Line name="Keys">
        <button type="button" className={cx("link")} onClick={() => show({ type: "shortcuts" })}>
          Show all keyboard shortcuts
        </button>
      </Line>
    </>
  );
}
