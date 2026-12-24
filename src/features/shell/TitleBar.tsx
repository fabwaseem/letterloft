// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconMenu2, IconSettings } from "@tabler/icons-react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { cx, IconButton } from "@/components/ui";
import { count } from "@/lib/format";
import { mac } from "@/lib/platform";
import { useMissingCount } from "@/lib/queries";
import { go, show, useStore, type View } from "@/lib/store";
import { SearchBox } from "./SearchBox";

/** The maximise button is covered by a small system window, which reports its state here. */
function useMaximize() {
  const [maximized, setMaximized] = useState(false);
  const [state, setState] = useState("idle");
  useEffect(() => {
    const w = getCurrentWindow();
    const read = () => void w.isMaximized().then(setMaximized);
    read();
    const stops = [w.onResized(read), listen<string>("maximize-button", (e) => setState(e.payload))];
    return () => {
      for (const s of stops) void s.then((f) => f());
    };
  }, []);
  return { maximized, state };
}

export const VIEWS: { id: View; name: string }[] = [
  { id: "letters", name: "Letters" },
  { id: "attachments", name: "Attachments" },
  { id: "people", name: "People" },
  { id: "copies", name: "Copies" },
  { id: "missing", name: "Missing" },
  { id: "evidence", name: "Evidence" },
];

const button =
  "grid h-9 w-[46px] shrink-0 place-items-center text-muted hover:bg-hover hover:text-ink active:bg-press";

export const Mark = ({ size = 18 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true">
    <path d="M1.5 5.5h17v11h-17z" fill="var(--envelope)" stroke="var(--stripe-blue)" strokeWidth="1.6" />
    <path d="M2 6l8 6 8-6" fill="none" stroke="var(--stripe-blue)" strokeWidth="1.4" />
    <path d="M10 5v12" stroke="var(--stripe-red)" strokeWidth="1.6" />
    <path
      d="M10 5C6 1 3.500 4.500 10 5c6.500-.500 4-4 0 0Z"
      fill="none"
      stroke="var(--stripe-red)"
      strokeWidth="1.4"
    />
  </svg>
);

export function TitleBar({ empty }: { empty: boolean }) {
  const w = getCurrentWindow();
  const { maximized, state } = useMaximize();
  const view = useStore((s) => s.view);
  const missing = useMissingCount();
  return (
    <header data-tauri-drag-region className="flex h-9 shrink-0 items-center bg-panel">
      {/* On a Mac the system draws its own three buttons here. */}
      <div
        data-tauri-drag-region
        className={cx("flex h-full shrink-0 items-center gap-2 px-3", mac && "pl-[84px]")}
      >
        <span className="pointer-events-none">
          <Mark />
        </span>
        {empty && (
          <span data-tauri-drag-region className="font-semibold">
            Letterloft
          </span>
        )}
      </div>
      {!empty && (
        <>
          <IconButton
            label="Archives and folders"
            className="mr-1 min-[1100px]:hidden"
            onClick={() => useStore.setState((s) => ({ sideOpen: !s.sideOpen, view: "letters" }))}
          >
            <IconMenu2 size={16} />
          </IconButton>
          <nav aria-label="Views" className="flex shrink-0">
            {VIEWS.map((v) => (
              <button
                key={v.id}
                type="button"
                className="tab"
                aria-current={view === v.id ? "page" : undefined}
                onClick={() => go(v.id)}
              >
                {v.name}
                {v.id === "missing" && missing > 0 && " "}
                {v.id === "missing" && missing > 0 && (
                  <span className="ml-1 text-12 font-normal text-red tabular-nums">{count(missing)}</span>
                )}
              </button>
            ))}
          </nav>
        </>
      )}
      <div data-tauri-drag-region className="h-full min-w-3 flex-1" />
      {!empty && <SearchBox />}
      <div data-tauri-drag-region className="h-full min-w-3 flex-1" />
      <IconButton label="Settings" keys="Ctrl+," className="mr-1" onClick={() => show({ type: "settings" })}>
        <IconSettings size={16} />
      </IconButton>
      {!mac && (
        <>
          <button type="button" aria-label="Minimize" className={button} onClick={() => void w.minimize()}>
            <svg width="10" height="10" aria-hidden="true">
              <path d="M0 5.5h10" stroke="currentColor" />
            </svg>
          </button>
          <button
            type="button"
            aria-label={maximized ? "Restore" : "Maximize"}
            className={cx(
              button,
              state === "hover" && "bg-hover text-ink",
              state === "pressed" && "bg-press text-ink",
            )}
            onClick={() => void w.toggleMaximize()}
          >
            <svg width="10" height="10" fill="none" stroke="currentColor" aria-hidden="true">
              {maximized ? <path d="M2.5 2.5v-2h7v7h-2M.5 2.5h7v7h-7z" /> : <path d="M.5.5h9v9h-9z" />}
            </svg>
          </button>
          <button
            type="button"
            aria-label="Close"
            className={cx(button, "hover:bg-[#c42b1c] hover:text-[#fff] active:bg-[#a52418]")}
            onClick={() => void w.close()}
          >
            <svg width="10" height="10" stroke="currentColor" aria-hidden="true">
              <path d="M0 0l10 10M10 0L0 10" />
            </svg>
          </button>
        </>
      )}
    </header>
  );
}
