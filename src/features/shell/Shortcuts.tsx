// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useEffect } from "react";
import { Dialog } from "@/components/ui";
import { client, current, pickArchives, print, star } from "@/lib/actions";
import type { Opened } from "@/lib/ipc";
import { canPrint, command, keyName } from "@/lib/platform";
import { go, pick, show, useStore } from "@/lib/store";
import { VIEWS } from "./TitleBar";

const KEYS: [string, [string, string][]][] = [
  [
    "Everywhere",
    [
      ["Ctrl+K", "Find any command, folder or person"],
      ["Ctrl+F", "Search"],
      ["Ctrl+O", "Open archives"],
      ["Ctrl+1 to 6", "Letters, Attachments, People, Copies, Missing, Evidence"],
      ["Ctrl+,", "Settings"],
      ["?", "This list"],
      ["Esc", "Close, or clear the search"],
    ],
  ],
  [
    "Letters",
    [
      ["Up, Down", "Previous and next letter (also K and J)"],
      ["Shift+Down", "Choose several"],
      ["Ctrl+click, Space", "Add a letter to the choice"],
      ["Ctrl+A", "Choose all letters found"],
      ["Enter", "Move into the letter"],
      ["S", "Star"],
      ["Ctrl+E", "Export"],
      ...(canPrint ? ([["Ctrl+P", "Print"]] as [string, string][]) : []),
      ["Ctrl+U", "Source, headers and checksum"],
    ],
  ],
];

export const Shortcuts = () => (
  <Dialog title="Keyboard shortcuts" width={720}>
    <div className="grid grid-cols-2 gap-8">
      {KEYS.map(([name, list]) => (
        <section key={name}>
          <h3 className="mb-2 font-semibold">{name}</h3>
          <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1.5">
            {list.map(([k, what]) => (
              <div key={k} className="contents">
                <dt>
                  <kbd className="font-sans text-blue">{keyName(k)}</kbd>
                </dt>
                <dd className="text-muted">{what}</dd>
              </div>
            ))}
          </dl>
        </section>
      ))}
    </div>
  </Dialog>
);

/** The list on screen, for actions that begin far away from it. */
export function openedNow(): Opened | undefined {
  const { ask, revision } = useStore.getState();
  return client.getQueryData<Opened>(["list", ask, revision]);
}

export function useShortcuts(empty: boolean) {
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      const s = useStore.getState();
      const typing = e.target instanceof HTMLElement && e.target.closest("input, textarea, select") !== null;
      const k = e.key.toLowerCase();
      const act = (f: () => void) => {
        e.preventDefault();
        f();
      };
      if (command(e) && !e.altKey) {
        // The browser's own page search, print and reload would only confuse here.
        if (["r", "g", "j", "h"].includes(k) || (k === "f" && e.shiftKey)) return e.preventDefault();
        if (s.dialog) return ["p", "f", "o", "u", "e"].includes(k) ? e.preventDefault() : undefined;
        if (k === "o") return act(() => void pickArchives(false));
        if (k === ",") return act(() => show({ type: "settings" }));
        if (empty) return;
        if (k === "k") return act(() => show({ type: "palette" }));
        if (k === "f") return act(() => document.getElementById("search")?.focus());
        const v = VIEWS[Number(k) - 1];
        if (v) return act(() => go(v.id));
        if (s.view !== "letters") return k === "p" ? e.preventDefault() : undefined;
        const c = current(openedNow()?.list, openedNow()?.letters ?? 0);
        if (k === "e") return act(() => c && show({ type: "export", ...c }));
        if (k === "p") return act(() => canPrint && c && c.count <= 200 && void print(c.what, s.path));
        if (k === "u") return act(() => s.selected && show({ type: "raw", item: s.selected, path: s.path }));
        return;
      }
      if (s.dialog || typing || e.altKey) return;
      if (e.key === "F5") return e.preventDefault();
      if (e.key === "?") return act(() => show({ type: "shortcuts" }));
      if (empty || s.view !== "letters") return;
      if (k === "s" && s.selected)
        return act(() => {
          const items =
            Array.isArray(s.picks) && s.picks.length > 1 ? s.picks : s.selected ? [s.selected] : [];
          const l = client.getQueriesData<{ starred: boolean; id: number; archive: number }>({
            queryKey: ["letter", items[0]?.archive, items[0]?.id],
          })[0]?.[1];
          void star(items, !(items.length === 1 && l?.starred));
        });
      if (e.key === "Escape" && (s.picks === "all" || s.picks.length)) return act(() => pick([]));
    };
    window.addEventListener("keydown", down);
    return () => window.removeEventListener("keydown", down);
  }, [empty]);
}
