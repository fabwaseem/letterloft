// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { IconArchive, IconFolderOpen } from "@tabler/icons-react";
import { useState } from "react";
import { Button, Spinner } from "@/components/ui";
import { openSample, pickArchives } from "@/lib/actions";
import { jitter } from "@/lib/format";

/** The loft before anything is in it: tied letters on a shelf, and three ways to begin. */
export function Welcome() {
  const [busy, setBusy] = useState(false);
  return (
    <main className="flex min-h-0 flex-1 flex-col overflow-y-auto border-t bg-ground">
      <div className="mx-auto flex w-full max-w-[820px] flex-1 flex-col justify-center px-8 py-8">
        <Loft />
        <div className="bg-sheet">
          <div className="airmail" />
          <div className="px-10 pt-7 pb-8">
            <h1 className="font-serif text-24">Open an old mail archive</h1>
            <p className="mt-2 max-w-[62ch] text-muted">
              Letterloft reads PST, OST, MBOX, EML and MSG files, and whole folders of them. You do not need
              Outlook. The files are only read, never changed, and nothing leaves this computer.
            </p>
            <div className="mt-5 flex flex-wrap gap-2">
              <Button variant="primary" onClick={() => void pickArchives(false)}>
                <IconArchive size={16} />
                Open archives
              </Button>
              <Button onClick={() => void pickArchives(true)}>
                <IconFolderOpen size={16} className="text-muted" />
                Open a folder
              </Button>
              <Button
                variant="plain"
                disabled={busy}
                onClick={async () => {
                  setBusy(true);
                  await openSample();
                  setBusy(false);
                }}
              >
                {busy && <Spinner />}
                Look around with a sample
              </Button>
            </div>
            <p className="mt-4 text-12 text-muted">
              You can also drop files anywhere in this window. The sample is an invented bakery's mail from
              2003 to 2014.
            </p>
          </div>
        </div>
      </div>
    </main>
  );
}

function Loft() {
  const stacks = [7, 12, 9, 17, 14, 21, 11, 16, 8, 13];
  return (
    <svg viewBox="0 0 756 134" className="block w-full" aria-hidden="true">
      {stacks.map((n, s) => {
        const left = 14 + s * 74;
        const top = 122 - n * 5;
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: a fixed picture
          <g key={s}>
            {Array.from({ length: n }, (_, i) => {
              const w = 56 - jitter(s * 31 + i) * 5;
              const x = left + jitter(s * 17 + i * 3) * 5;
              const y = 122 - (i + 1) * 5;
              return (
                // biome-ignore lint/suspicious/noArrayIndexKey: a fixed picture
                <g key={i}>
                  <rect
                    x={x}
                    y={y}
                    width={w}
                    height={4.3}
                    rx={0.8}
                    fill="var(--envelope)"
                    stroke="var(--envelope-edge)"
                    strokeWidth={0.6}
                  />
                  {(i + s) % 4 === 0 && (
                    <>
                      <rect x={x + w - 10} y={y + 0.8} width={3.5} height={2.8} fill="var(--stripe-red)" />
                      <rect x={x + w - 5} y={y + 0.8} width={3.5} height={2.8} fill="var(--stripe-blue)" />
                    </>
                  )}
                </g>
              );
            })}
            <g fill="none" stroke="var(--twine)" strokeWidth={1.8} strokeLinecap="round">
              <path d={`M${left + 28} ${top}V122`} />
              <path
                d={`M${left + 28} ${top}c-5-8-13-7-11-2 1 3 7 3 11 2 5-8 13-7 11-2-1 3-7 3-11 2`}
                strokeWidth={1.5}
              />
            </g>
          </g>
        );
      })}
      <rect y={122} width={756} height={9} fill="var(--board)" />
      <rect y={131} width={756} height={3} fill="var(--board-edge)" />
    </svg>
  );
}
