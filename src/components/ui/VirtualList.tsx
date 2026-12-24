// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { type ReactNode, type Ref, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";

/** Browsers stop drawing below about 33 million pixels, which half a million rows pass. */
const TALLEST = 12_000_000;

export interface ListHandle {
  reveal: (index: number) => void;
  focus: () => void;
}

/** Rows of one height, of which only the visible ones exist. Very long lists are drawn on a
 *  shorter scale: the scroll bar moves in larger steps and the wheel still moves row by row. */
export function VirtualList({
  ref,
  count,
  height,
  children,
  onRange,
  className,
  ...p
}: {
  ref?: Ref<ListHandle>;
  count: number;
  height: number;
  children: (index: number) => ReactNode;
  onRange?: (from: number, to: number) => void;
  className?: string;
  id?: string;
  role?: string;
  tabIndex?: number;
  "aria-label"?: string;
  "aria-multiselectable"?: boolean;
  "aria-activedescendant"?: string;
  onKeyDown?: (e: React.KeyboardEvent) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(0);
  const [offset, setOffset] = useState(0);
  const exact = useRef(0);
  const full = count * height;
  const drawn = Math.min(full, TALLEST);
  const ratio = drawn > room ? (full - room) / (drawn - room) : 1;
  const scaled = full > TALLEST;
  const live = useRef({ ratio, scaled, full, room });
  live.current = { ratio, scaled, full, room };

  const to = (v: number) => {
    const { ratio, full, room } = live.current;
    const next = Math.max(0, Math.min(v, full - room));
    exact.current = next;
    setOffset(next);
    if (box.current) box.current.scrollTop = next / ratio;
  };

  // biome-ignore lint/correctness/useExhaustiveDependencies: it reads only what `live` holds
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setRoom(el.clientHeight));
    o.observe(el);
    setRoom(el.clientHeight);
    const wheel = (e: WheelEvent) => {
      if (!live.current.scaled || e.ctrlKey) return;
      e.preventDefault();
      to(exact.current + e.deltaY * (e.deltaMode === 1 ? 32 : 1));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      o.disconnect();
      el.removeEventListener("wheel", wheel);
    };
  }, []);

  useImperativeHandle(ref, () => ({
    focus: () => box.current?.focus({ preventScroll: true }),
    reveal: (index) => {
      const top = index * height;
      if (top < exact.current) to(top);
      else if (top + height > exact.current + live.current.room) to(top + height - live.current.room);
    },
  }));

  const from = Math.max(0, Math.floor(offset / height) - 4);
  const until = Math.min(count, Math.ceil((offset + room) / height) + 4);
  // biome-ignore lint/correctness/useExhaustiveDependencies: only the range matters
  useLayoutEffect(() => {
    onRange?.(from, until);
  }, [from, until, count]);

  const scrollTop = scaled ? offset / ratio : offset;
  const rows: ReactNode[] = [];
  for (let i = from; i < until; i++) {
    rows.push(
      <div key={i} className="absolute inset-x-0" style={{ top: i * height - offset + scrollTop, height }}>
        {children(i)}
      </div>,
    );
  }
  return (
    <div
      ref={box}
      className={className}
      style={{ overflowY: "auto", overflowX: "hidden", position: "relative" }}
      onScroll={(e) => {
        const top = e.currentTarget.scrollTop;
        const { ratio, scaled } = live.current;
        // Scrolling that this component did itself is already known exactly.
        if (scaled && Math.abs(top - exact.current / ratio) < 1.5) return;
        exact.current = top * ratio;
        setOffset(exact.current);
      }}
      {...p}
    >
      <div style={{ height: drawn }} />
      {rows}
    </div>
  );
}
