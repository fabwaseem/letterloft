// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { keepPreviousData, type QueryKey, useQueries, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { client } from "./actions";
import { type FileAsk, type Item, ipc } from "./ipc";
import { useStore } from "./store";

export const useLibrary = () => useQuery({ queryKey: ["library"], queryFn: ipc.library });

/** The list for the present search. The old one stays on screen until the new one is there. */
export function useList() {
  const ask = useStore((s) => s.ask);
  const revision = useStore((s) => s.revision);
  return useQuery({
    queryKey: ["list", ask, revision],
    queryFn: () => ipc.openList(ask),
    placeholderData: keepPreviousData,
    // The engine keeps only the last few lists, so old answers must be asked for again.
    gcTime: 0,
    staleTime: Number.POSITIVE_INFINITY,
  });
}

const PAGE = 60;
/** Fetches rows by the page and only those that are on screen. */
export function usePages<T>(
  name: string,
  list: number | undefined,
  count: number,
  fetch: (list: number, from: number, count: number) => Promise<T[]>,
) {
  const [range, setRange] = useState<[number, number]>([0, 0]);
  const pages: number[] = [];
  if (list !== undefined)
    for (let p = Math.floor(range[0] / PAGE); p * PAGE < Math.min(range[1], count); p++) pages.push(p);
  const found = useQueries({
    queries: pages.map((p) => ({
      queryKey: [name, list, p] as QueryKey,
      queryFn: () => fetch(list ?? 0, p * PAGE, PAGE),
      staleTime: Number.POSITIVE_INFINITY,
      gcTime: 20_000,
    })),
  });
  const at = (i: number): T | undefined => {
    const n = pages.indexOf(Math.floor(i / PAGE));
    return n < 0 ? undefined : (found[n]?.data as T[] | undefined)?.[i % PAGE];
  };
  return { at, setRange: (a: number, b: number) => setRange((r) => (r[0] === a && r[1] === b ? r : [a, b])) };
}

export const useLetter = (item: Item | null, path: number[]) =>
  useQuery({
    queryKey: ["letter", item?.archive, item?.id, path],
    queryFn: () => ipc.letter(item as Item, path),
    enabled: item !== null,
    gcTime: 60_000,
  });
export const useThread = (item: Item | null) => {
  const revision = useStore((s) => s.revision);
  return useQuery({
    queryKey: ["thread", item?.archive, item?.id, revision],
    queryFn: () => ipc.thread(item as Item),
    enabled: item !== null,
    placeholderData: keepPreviousData,
  });
};
export const useFiles = (ask: FileAsk) => {
  const revision = useStore((s) => s.revision);
  return useQuery({
    queryKey: ["files", ask, revision],
    queryFn: () => ipc.openFiles(ask),
    placeholderData: keepPreviousData,
    gcTime: 0,
  });
};
/** How many letters are missing, counted once every open archive has been read. */
export function useMissingCount() {
  const open = useLibrary().data?.archives;
  const revision = useStore((s) => s.revision);
  const read = !!open?.length && open.every((a) => !["waiting", "reading"].includes(a.status.stage));
  return (
    useQuery({
      queryKey: ["missing", "", revision],
      queryFn: () => ipc.missing(null, ""),
      enabled: read,
      staleTime: Number.POSITIVE_INFINITY,
    }).data?.total ?? 0
  );
}
/** What the newest archive brought back of the letters that were missing without it. */
export function useFoundAgain() {
  const revision = useStore((s) => s.revision);
  const open = useLibrary().data?.archives.filter((a) => !a.sample) ?? [];
  const read = open.length > 1 && open.every((a) => !["waiting", "reading"].includes(a.status.stage));
  return (
    useQuery({
      queryKey: ["found", revision],
      queryFn: ipc.foundAgain,
      enabled: read,
      staleTime: Number.POSITIVE_INFINITY,
    }).data ?? null
  );
}
export const useCases = () => useQuery({ queryKey: ["cases"], queryFn: ipc.cases });
export const useCase = (id: number | null) =>
  useQuery({ queryKey: ["case", id], queryFn: () => ipc.case(id as number), enabled: id !== null });
export const freshCases = () =>
  Promise.all([
    client.invalidateQueries({ queryKey: ["cases"] }),
    client.invalidateQueries({ queryKey: ["case"] }),
    client.invalidateQueries({ queryKey: ["letter"] }),
  ]);
