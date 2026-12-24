// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconBookmarkPlus, IconHistory, IconSearch, IconX } from "@tabler/icons-react";
import { useEffect, useRef, useState } from "react";
import { cx } from "@/components/ui";
import { attempt, client, library, refresh } from "@/lib/actions";
import { ipc } from "@/lib/ipc";
import { keyName } from "@/lib/platform";
import { ask, show, useStore } from "@/lib/store";

const HELP: [string, string][] = [
  ["from:", "who wrote it"],
  ["to:", "who received it"],
  ["subject:", "words in the subject"],
  ["after:2004-06", "sent since"],
  ["before:2005", "sent earlier than"],
  ["in:", "folder name"],
  ["has:attachment", "with a file attached"],
  ["has:pdf", "with a PDF, picture, sheet"],
  ["file:", "attachment name"],
  ["larger:2mb", "by size"],
  ["is:starred", "with your star"],
  ["is:risky", "with a risky attachment"],
];

export function SearchBox() {
  // The other views have their own filters, so a search is only shown where it counts.
  const text = useStore((s) => (s.view === "letters" ? s.ask.text : ""));
  const typing = useStore((s) => s.ask.typing);
  const [value, setValue] = useState(text);
  const [open, setOpen] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const all = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const recent = library()?.recent ?? [];

  // Searches started elsewhere, such as from the People view, appear here too.
  useEffect(() => {
    if (!typing) setValue(text);
  }, [text, typing]);

  const search = (v: string, unfinished: boolean) => {
    clearTimeout(timer.current);
    ask({ text: v, typing: unfinished });
  };
  const finish = (v: string) => {
    setValue(v);
    search(v, false);
    setOpen(false);
    if (v.trim()) void attempt(() => ipc.usedSearch(v)).then(refresh);
  };
  const insert = (w: string) => {
    const next = `${value.trimEnd()}${value.trim() ? " " : ""}${w}`;
    setValue(next);
    if (!w.endsWith(":")) search(`${next} `, true);
    input.current?.focus();
  };

  /** The arrow keys move through the suggestions, so that Tab can go on to the next thing. */
  const walk = (e: React.KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    const items = [...(all.current?.querySelectorAll<HTMLElement>("#search-help button") ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Escape" && at >= 0) {
      e.stopPropagation();
      input.current?.focus();
    }
    if (!step || items.length === 0) return;
    e.preventDefault();
    const next = at + step;
    if (next < 0) input.current?.focus();
    else items[Math.min(next, items.length - 1)]?.focus();
  };

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: it only hears keys of the controls inside
    <div
      ref={all}
      className="relative w-[420px] min-w-[190px] shrink"
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false);
      }}
      onKeyDown={walk}
    >
      <search className="flex h-[28px] items-center gap-2 rounded-[3px] border border-strong bg-raised pr-1 pl-2 focus-within:outline-2 focus-within:-outline-offset-1 focus-within:outline-blue">
        <IconSearch size={14} className="shrink-0 text-muted" />
        <input
          ref={input}
          id="search"
          aria-label="Search letters"
          aria-expanded={open}
          aria-controls="search-help"
          role="combobox"
          autoComplete="off"
          spellCheck={false}
          placeholder="Search words, people, dates, attachments"
          className="min-w-0 flex-1 bg-transparent outline-0 placeholder:text-faint"
          value={value}
          onFocus={() => setOpen(true)}
          onClick={() => setOpen(true)}
          onChange={(e) => {
            const v = e.target.value;
            setValue(v);
            setOpen(v.trim() === "");
            clearTimeout(timer.current);
            timer.current = setTimeout(() => search(v, true), 130);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") finish(value);
            if (e.key === "Escape") {
              e.stopPropagation();
              if (value) {
                setValue("");
                search("", false);
              } else input.current?.blur();
              setOpen(false);
            }
            if (e.key === "ArrowDown" && !open) {
              e.preventDefault();
              document.getElementById("letters")?.focus();
            }
          }}
        />
        {value ? (
          <>
            <button
              type="button"
              aria-label="Save this search"
              title="Save this search"
              className="grid size-6 place-items-center text-muted hover:text-ink"
              onClick={() => show({ type: "saveSearch", query: value.trim() })}
            >
              <IconBookmarkPlus size={15} />
            </button>
            <button
              type="button"
              aria-label="Clear search"
              title="Clear search"
              className="grid size-6 place-items-center text-muted hover:text-ink"
              onClick={() => {
                setValue("");
                search("", false);
                input.current?.focus();
              }}
            >
              <IconX size={15} />
            </button>
          </>
        ) : (
          <span className="kbd pr-1">{keyName("Ctrl+F")}</span>
        )}
      </search>
      {open && (
        <div
          id="search-help"
          className="popup absolute inset-x-0 top-[32px] z-30 p-1"
          // The box keeps the focus while something here is clicked.
          onPointerDown={(e) => e.preventDefault()}
        >
          {recent.length > 0 && (
            <>
              <div className="flex items-center px-2 pt-1 pb-0.5 text-12 text-muted">
                Recent
                <button
                  type="button"
                  tabIndex={-1}
                  className="link ml-auto min-h-6"
                  onClick={() => {
                    client.setQueryData(["library"], (l: object | undefined) => l && { ...l, recent: [] });
                    void attempt(ipc.forgetRecent);
                  }}
                >
                  Forget these
                </button>
              </div>
              {recent.slice(0, 5).map((r) => (
                <button
                  key={r}
                  type="button"
                  tabIndex={-1}
                  className="menu-item w-full hover:bg-soft"
                  onClick={() => finish(r)}
                >
                  <IconHistory size={14} className="shrink-0 text-faint" />
                  <span className="truncate">{r}</span>
                </button>
              ))}
              <div className="menu-rule" />
            </>
          )}
          <div className="px-2 pt-1 pb-0.5 text-12 text-muted">Narrow it down</div>
          <div className="grid grid-cols-2">
            {HELP.map(([w, what], i) => (
              <button
                key={w}
                type="button"
                tabIndex={-1}
                className={cx("menu-item min-w-0 hover:bg-soft", i % 2 === 0 && "mr-1")}
                onClick={() => insert(w)}
              >
                <span className="shrink-0 text-blue">{w}</span>
                <span className="truncate text-12 text-muted">{what}</span>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
