// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { create } from "zustand";
import { zone } from "./format";
import type { AppError, Ask, FileLine, Item, Progress, What } from "./ipc";

export type View = "letters" | "attachments" | "people" | "copies" | "missing" | "evidence";
export type DialogState =
  | { type: "settings"; page?: "look" | "reading" | "data" | "about" }
  | { type: "shortcuts" }
  | { type: "notices" }
  | { type: "palette" }
  | { type: "export"; what: What; count: number }
  | { type: "problems"; archive: number | null }
  | { type: "raw"; item: Item; path: number[] }
  | { type: "link"; url: string; shown: string }
  | { type: "addToCase"; what: What; count: number }
  | { type: "case"; id: number | null }
  | { type: "saveSearch"; query: string }
  | { type: "rename"; id: number; name: string }
  | { type: "preview"; file: FileLine; path: number[] }
  | {
      type: "confirm";
      title: string;
      text: string;
      action: string;
      danger?: boolean;
      go: () => unknown;
    }
  | { type: "failures"; job: Progress };

export interface Notice {
  id: number;
  text: string;
  tone: "plain" | "danger";
  error?: AppError;
  action?: { label: string; go: () => void };
}
export interface JobState extends Progress {
  title: string;
}

export const emptyAsk: Ask = {
  text: "",
  typing: false,
  archive: null,
  folder: null,
  year: null,
  month: null,
  person: null,
  order: "newest",
  grouped: false,
  hideCopies: false,
  zone,
};

interface State {
  view: View;
  ask: Ask;
  selected: Item | null;
  /** Attachments opened inside the letter, one inside the other. */
  path: number[];
  /** More than one letter chosen: some by name, or the whole list. */
  picks: Item[] | "all";
  dialog: DialogState | null;
  notice: Notice | null;
  jobs: JobState[];
  /** Goes up when archives have new letters, so that lists are asked for again. */
  revision: number;
  caseId: number | null;
  /** The missing letter that is open in its view. */
  gone: string | null;
  /** Archives opened since the start, whose finds are still to be told. */
  fresh: number[];
  /** Its view shows the letters that a new archive brought back. */
  foundOpen: boolean;
  /** The folded side list is shown over the page on narrow windows. */
  sideOpen: boolean;
  /** A finished page on its way to the printer. */
  printing: string | null;
}

export const useStore = create<State>(() => ({
  view: "letters",
  ask: emptyAsk,
  selected: null,
  path: [],
  picks: [],
  dialog: null,
  notice: null,
  jobs: [],
  revision: 0,
  caseId: null,
  gone: null,
  fresh: [],
  foundOpen: false,
  sideOpen: false,
  printing: null,
}));
const { setState: set, getState: get } = useStore;

export const go = (view: View) => set({ view, sideOpen: false });
/** Another place, time or person puts the open letter away. Widening the list again keeps it. */
const elsewhere = (part: Partial<Ask>) =>
  !!(part.archive || part.folder || part.year || part.month || part.person || (part.text && !part.typing));
export const ask = (part: Partial<Ask>) =>
  set((s) => ({
    ask: { ...s.ask, ...part },
    picks: [],
    view: "letters",
    ...(elsewhere(part) && { selected: null, path: [] }),
  }));
export const select = (selected: Item | null) => set({ selected, path: [], picks: [] });
export const pick = (picks: Item[] | "all") => set({ picks });
export const enter = (path: number[]) => set({ path });
export const show = (dialog: DialogState) => set({ dialog });
export const dismiss = () => set({ dialog: null });
export const openCase = (caseId: number | null) => set({ caseId, view: "evidence" });

export const openFound = () => set({ foundOpen: true, view: "missing" });
export const openGone = (gone: string) => set({ gone, foundOpen: false, view: "missing", dialog: null });

/** Opens one letter from another view and shows everything around it. */
export const jumpTo = (item: Item) =>
  set((s) => ({
    view: "letters",
    selected: item,
    path: [],
    picks: [],
    dialog: null,
    ask: { ...emptyAsk, order: s.ask.order, grouped: s.ask.grouped },
  }));

let last = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
export function say(text: string, o: Partial<Omit<Notice, "id" | "text">> = {}) {
  clearTimeout(timer);
  const id = ++last;
  set({ notice: { id, text, tone: "plain", ...o } });
  // Bad news stays until it is dismissed or something newer happens.
  if (o.tone !== "danger")
    timer = setTimeout(() => get().notice?.id === id && set({ notice: null }), o.action ? 12_000 : 6_000);
}
export const hush = () => set({ notice: null });

const early = new Map<number, Progress>();
export function startJob(job: number, title: string, done?: (p: Progress) => void) {
  set((s) => ({
    jobs: [...s.jobs, { job, title, done: 0, total: 0, doing: title, finished: null, error: null }],
  }));
  callbacks.set(job, done);
  // Short work can be over before the page hears its number.
  const p = early.get(job);
  if (p) onJob(p);
}
const callbacks = new Map<number, ((p: Progress) => void) | undefined>();
export function onJob(p: Progress) {
  if (!callbacks.has(p.job)) {
    early.set(p.job, p);
    return;
  }
  early.delete(p.job);
  const over = p.finished !== null || p.error !== null;
  if (over) {
    const f = callbacks.get(p.job);
    callbacks.delete(p.job);
    set((s) => ({ jobs: s.jobs.filter((j) => j.job !== p.job) }));
    f?.(p);
  } else {
    set((s) => ({ jobs: s.jobs.map((j) => (j.job === p.job ? { ...j, ...p } : j)) }));
  }
}
