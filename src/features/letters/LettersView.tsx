// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useState } from "react";
import { Splitter } from "@/components/ui";
import { changeView } from "@/lib/actions";
import { useLibrary, useList } from "@/lib/queries";
import { useStore } from "@/lib/store";
import { LetterList } from "./LetterList";
import { Reader } from "./Reader";
import { Shelf } from "./Shelf";
import { SideList } from "./SideList";

const within = (v: number, a: number, b: number) => Math.max(a, Math.min(v, b));

export function LettersView() {
  const list = useList();
  const view = useLibrary().data?.settings.view;
  const sideOpen = useStore((s) => s.sideOpen);
  const [side, setSide] = useState(view?.side ?? 230);
  const [wide, setWide] = useState(view?.list ?? 370);
  const keep = (part: { side?: number; list?: number }) => {
    clearTimeout(timer);
    timer = setTimeout(() => void changeView({ side, list: wide, ...part }), 400);
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <Shelf years={list.data?.years ?? []} loading={list.isFetching} />
      <div className="relative flex min-h-0 flex-1">
        <div className="flex shrink-0 bg-panel max-[1099px]:hidden" style={{ width: side }}>
          <SideList />
        </div>
        <div className="flex max-[1099px]:hidden">
          <Splitter
            axis="x"
            label="Width of the archive list"
            onMove={(d) => {
              const next = within(side + d, 170, 420);
              setSide(next);
              keep({ side: next });
            }}
          />
        </div>
        {sideOpen && (
          <>
            <button
              type="button"
              aria-label="Close the archive list"
              className="absolute inset-0 z-20 bg-[var(--scrim)] min-[1100px]:hidden"
              onClick={() => useStore.setState({ sideOpen: false })}
            />
            <div className="absolute inset-y-0 left-0 z-20 flex w-[260px] bg-panel shadow-[var(--shadow)] min-[1100px]:hidden">
              <SideList />
            </div>
          </>
        )}
        <div className="flex shrink-0" style={{ width: `min(${wide}px, 45%)` }}>
          <LetterList opened={list.data} error={list.error} loading={list.isPlaceholderData} />
        </div>
        <Splitter
          axis="x"
          label="Width of the letter list"
          onMove={(d) => {
            const next = within(wide + d, 260, 640);
            setWide(next);
            keep({ list: next });
          }}
        />
        <Reader opened={list.data} />
      </div>
    </div>
  );
}
let timer: ReturnType<typeof setTimeout> | undefined;
