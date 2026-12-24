// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { QueryClient as Client, type QueryClient } from "@tanstack/react-query";
import { plural, same } from "./format";
import {
  type AppError,
  asError,
  type Item,
  ipc,
  type Library,
  type Order,
  type Progress,
  type Settings,
  type ViewSizes,
  type What,
} from "./ipc";
import { hush, say, select, show, startJob, useStore } from "./store";

export const client: QueryClient = new Client({
  defaultOptions: { queries: { retry: false, staleTime: 60_000, refetchOnWindowFocus: false } },
});
export const library = () => client.getQueryData<Library>(["library"]);
export const refresh = () => client.invalidateQueries({ queryKey: ["library"] });

export function fail(e: unknown) {
  const error: AppError = asError(e);
  if (error.kind === "cancelled") return say("Stopped. Nothing was left behind.");
  say(error.message, { tone: "danger", error });
}
/** Runs something and shows what went wrong, if anything did. */
export async function attempt<T>(f: () => Promise<T>): Promise<T | undefined> {
  try {
    return await f();
  } catch (e) {
    fail(e);
    return undefined;
  }
}

export async function addPaths(paths: string[]) {
  if (paths.length === 0) return;
  const r = await attempt(() => ipc.addPaths(paths));
  if (!r) return;
  await refresh();
  useStore.setState((s) => ({ fresh: [...s.fresh, ...r.ids] }));
  const first = r.ids[0];
  if (first !== undefined) {
    // Older bad news and an open list of searches would cover the new letters.
    hush();
    (document.activeElement as HTMLElement | null)?.blur();
    select(null);
    useStore.setState((s) => ({
      view: "letters",
      ask: { ...s.ask, text: "", archive: null, folder: null, year: null, month: null, person: null },
    }));
  }
  const bad = r.errors[0];
  if (bad) {
    const name = bad[0].split(/[\\/]/).pop();
    say(`${name}: ${bad[1].message}`, { tone: "danger", error: bad[1] });
  }
}
export const pickArchives = async (folder: boolean) =>
  addPaths((await attempt(() => ipc.pickArchives(folder))) ?? []);
export async function openSample() {
  const id = await attempt(ipc.openSample);
  if (id !== undefined) {
    useStore.setState({ view: "letters" });
    await refresh();
  }
}

export async function changeSettings(part: Partial<Settings>) {
  client.setQueryData<Library>(["library"], (l) => l && { ...l, settings: { ...l.settings, ...part } });
  await attempt(() => ipc.changeSettings(part));
}
export const changeView = (part: ViewSizes) =>
  changeSettings({ view: { ...library()?.settings.view, ...part } });
export function setOrder(order: Order) {
  useStore.setState((s) => ({ ask: { ...s.ask, order }, picks: [] }));
  if (order !== "best") void changeView({ order });
}
export function setGrouped(grouped: boolean) {
  useStore.setState((s) => ({ ask: { ...s.ask, grouped }, picks: [] }));
  void changeView({ grouped });
}

/** Lines and letters already on screen take the change at once. */
function paintStars(items: Item[], on: boolean) {
  const hit = (l: Item) => items.some((i) => same(i, l));
  for (const k of ["lines", "thread"])
    client.setQueriesData<(Item & { starred: boolean })[]>({ queryKey: [k] }, (v) =>
      v?.map((l) => (hit(l) ? { ...l, starred: on } : l)),
    );
  client.setQueriesData<Item & { starred: boolean }>({ queryKey: ["letter"] }, (l) =>
    l && hit(l) ? { ...l, starred: on } : l,
  );
}
export async function star(items: Item[], on: boolean, undoable = true) {
  paintStars(items, on);
  try {
    await ipc.star(items, on);
    void refresh();
    if (undoable && (!on || items.length > 1))
      say(
        on
          ? `${plural(items.length, "letter")} starred.`
          : `Star removed from ${plural(items.length, "letter")}.`,
        {
          action: { label: "Undo", go: () => void star(items, !on, false) },
        },
      );
  } catch (e) {
    paintStars(items, !on);
    fail(e);
  }
}

export async function copyText(text: string, what = "Copied.") {
  await navigator.clipboard.writeText(text);
  say(what);
}

const saved = (p: Progress, noun: string) => {
  if (p.error) return fail(p.error);
  const o = p.finished;
  if (!o) return;
  const parts = [`${plural(noun === "attachment" ? o.files : o.letters, noun)} saved.`];
  if (o.skippedCopies) parts.push(`${plural(o.skippedCopies, "copy", "copies")} left out.`);
  if (o.failures) {
    say(`${parts[0]} ${plural(o.failures, "item")} could not be saved.`, {
      tone: "danger",
      action: { label: "See which", go: () => show({ type: "failures", job: p }) },
    });
  } else {
    say(parts.join(" "), {
      action: { label: "Show in folder", go: () => void attempt(() => ipc.showPath(o.folder)) },
    });
  }
};
export const track = (job: number | null | undefined, title: string, noun: string) => {
  if (job)
    startJob(job, title, (p) => {
      saved(p, noun);
      // A package adds to the log of its case.
      void client.invalidateQueries({ queryKey: ["case"] });
    });
};

/** The letters an action is about: the ones picked, or the one that is open. */
export function current(list: number | undefined, letters: number): { what: What; count: number } | null {
  const { picks, selected } = useStore.getState();
  if (picks === "all") return list === undefined ? null : { what: { list }, count: letters };
  if (picks.length > 1) return { what: { items: picks }, count: picks.length };
  return selected ? { what: { items: [selected] }, count: 1 } : null;
}

export async function print(what: What, path: number[] = []) {
  const html = await attempt(() => ipc.printPage(what, path));
  if (html) useStore.setState({ printing: html });
}
