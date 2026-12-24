// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconSearch } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useMemo, useRef, useState } from "react";
import { cx, Dialog } from "@/components/ui";
import { changeSettings, changeView, openSample, pickArchives, setGrouped } from "@/lib/actions";
import { quoted, zone } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { useLibrary } from "@/lib/queries";
import { ask, dismiss, emptyAsk, go, openCase, show, useStore } from "@/lib/store";
import { VIEWS } from "./TitleBar";

interface Entry {
  name: string;
  about: string;
  run: () => void;
}

/** Commands, folders, people, searches and cases, found by any part of their name. */
export function Palette() {
  const lib = useLibrary().data;
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const grouped = useStore((s) => s.ask.grouped);
  const people = useQuery({
    queryKey: ["timeline", null, "", "", useStore((s) => s.revision)],
    queryFn: () => ipc.timeline(null, "", "", zone),
  }).data;
  const cases = useQuery({ queryKey: ["cases"], queryFn: ipc.cases }).data;

  const all = useMemo(() => {
    const out: Entry[] = VIEWS.map((v) => ({ name: v.name, about: "View", run: () => go(v.id) }));
    const add = (name: string, about: string, run: () => void) => out.push({ name, about, run });
    add("Open archives", "Command", () => void pickArchives(false));
    add("Open a folder of mail files", "Command", () => void pickArchives(true));
    add("Settings", "Command", () => show({ type: "settings" }));
    add("Export my data", "Command", () => show({ type: "settings", page: "data" }));
    add("Keyboard shortcuts", "Command", () => show({ type: "shortcuts" }));
    add("What could not be read", "Command", () => show({ type: "problems", archive: null }));
    add(grouped ? "Show every letter" : "Group letters into conversations", "Command", () =>
      setGrouped(!grouped),
    );
    add(
      "Fold or unfold the shelf",
      "Command",
      () => void changeView({ shelf: lib?.settings.view?.shelf === false }),
    );
    add("Light theme", "Command", () => void changeSettings({ theme: "light" }));
    add("Dark theme", "Command", () => void changeSettings({ theme: "dark" }));
    if (!lib?.archives.some((a) => a.sample))
      add("Open the sample archive", "Command", () => void openSample());
    add("Starred letters", "Search", () => ask({ ...emptyAsk, text: "is:starred" }));
    add("Letters with risky attachments", "Search", () => ask({ ...emptyAsk, text: "is:risky" }));
    for (const s of lib?.searches ?? [])
      add(s.name, "Saved search", () => ask({ ...emptyAsk, text: s.query }));
    for (const a of lib?.archives ?? []) {
      add(a.name, "Archive", () => ask({ ...emptyAsk, archive: a.id }));
      for (const f of a.folders)
        if (f.name)
          add(f.path, `Folder in ${a.name}`, () => ask({ ...emptyAsk, archive: a.id, folder: f.id }));
    }
    for (const c of cases ?? []) add(c.name, "Case", () => openCase(c.id));
    for (const w of people?.writers ?? [])
      add(w.name ? `${w.name} ${w.address}` : w.address, "Person", () =>
        ask({ ...emptyAsk, text: `from:${quoted(w.address || w.name)}` }),
      );
    return out;
  }, [lib, people, cases, grouped]);

  const found = useMemo(() => {
    const parts = q.toLowerCase().split(/\s+/).filter(Boolean);
    const hit = all.filter((e) => {
      const t = `${e.name} ${e.about}`.toLowerCase();
      return parts.every((p) => t.includes(p));
    });
    const first = parts[0];
    if (first)
      hit.sort((a, b) => +b.name.toLowerCase().startsWith(first) - +a.name.toLowerCase().startsWith(first));
    const out = hit.slice(0, 60);
    if (q.trim())
      out.push({
        name: `Search letters for “${q.trim()}”`,
        about: "Search",
        run: () => ask({ ...emptyAsk, text: q.trim() }),
      });
    return out;
  }, [all, q]);

  const run = (e: Entry | undefined) => {
    if (!e) return;
    dismiss();
    e.run();
  };
  const move = (to: number) => {
    const n = Math.max(0, Math.min(to, found.length - 1));
    setAt(n);
    list.current?.children[n]?.scrollIntoView({ block: "nearest" });
  };
  return (
    <Dialog title="Find a command, folder or person" width={600} height={440} plain>
      <div className="flex h-12 shrink-0 items-center gap-3 border-b px-4">
        <IconSearch size={17} className="text-muted" />
        <input
          data-autofocus
          role="combobox"
          aria-expanded
          aria-controls="palette-list"
          aria-activedescendant={`palette-${at}`}
          aria-label="Find a command, folder or person"
          placeholder="Find a command, folder or person"
          className="h-full flex-1 bg-transparent text-15 outline-0 placeholder:text-faint"
          value={q}
          onChange={(e) => {
            setQ(e.target.value);
            setAt(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              move(at + 1);
            }
            if (e.key === "ArrowUp") {
              e.preventDefault();
              move(at - 1);
            }
            if (e.key === "Enter") run(found[at]);
          }}
        />
      </div>
      <div
        ref={list}
        id="palette-list"
        role="listbox"
        aria-label="Found"
        className="min-h-0 flex-1 overflow-y-auto p-1.5"
      >
        {found.map((e, i) => (
          <div
            // biome-ignore lint/suspicious/noArrayIndexKey: two folders can share a name
            key={i}
            id={`palette-${i}`}
            role="option"
            tabIndex={-1}
            aria-selected={i === at}
            className={cx("flex h-[32px] items-center gap-3 rounded-[2px] px-3", i === at && "bg-soft")}
            onPointerMove={() => setAt(i)}
            onClick={() => run(e)}
            onKeyDown={() => undefined}
          >
            <span className="min-w-0 flex-1 truncate">{e.name}</span>
            <span className="max-w-[45%] shrink-0 truncate text-12 text-muted">{e.about}</span>
          </div>
        ))}
      </div>
    </Dialog>
  );
}
