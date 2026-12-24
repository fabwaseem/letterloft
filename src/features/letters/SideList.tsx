// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import {
  IconArchive,
  IconBookmark,
  IconChevronRight,
  IconFolder,
  IconFolderPlus,
  IconInbox,
  IconPlus,
  IconStar,
} from "@tabler/icons-react";
import { useMemo, useState } from "react";
import { ContextMenu, cx, DropMenu, type Item as MenuItem, Twine } from "@/components/ui";
import { attempt, copyText, openSample, pickArchives, refresh } from "@/lib/actions";
import { count, plural, shortDate, size } from "@/lib/format";
import { type Archive, type Folder, ipc, type SavedSearch } from "@/lib/ipc";
import { showFile } from "@/lib/platform";
import { useLibrary } from "@/lib/queries";
import { ask, emptyAsk, say, select, show, useStore } from "@/lib/store";
import { readingText } from "../shell/StatusBar";

interface Node extends Folder {
  inside: Node[];
  sum: number;
}
function tree(folders: Folder[]): Node[] {
  const all = new Map<number, Node>(folders.map((f) => [f.id, { ...f, inside: [], sum: f.letters }]));
  const roots: Node[] = [];
  for (const n of all.values()) (n.parent === null ? roots : (all.get(n.parent)?.inside ?? roots)).push(n);
  const add = (n: Node): number => {
    n.sum = n.letters + n.inside.reduce((s, c) => s + add(c), 0);
    return n.sum;
  };
  roots.forEach(add);
  return roots;
}

export const archiveMenu = (a: Archive): MenuItem[] => {
  const s = a.status.stage;
  return [
    { label: "Rename", onSelect: () => show({ type: "rename", id: a.id, name: a.name }) },
    {
      label: showFile,
      disabled: a.missing,
      onSelect: () => void attempt(() => ipc.showPath(a.path)),
    },
    { label: "Copy path", onSelect: () => void copyText(a.path) },
    null,
    (s === "reading" || s === "attachments" || s === "waiting") && {
      label: "Pause reading",
      onSelect: () => void attempt(() => ipc.pauseArchive(a.id)),
    },
    (s === "paused" || s === "failed") && {
      label: s === "paused" ? "Go on reading" : "Try again",
      onSelect: () => void attempt(() => ipc.continueArchive(a.id)),
    },
    {
      label: "Read again from the start",
      disabled: a.missing,
      onSelect: () => void attempt(() => ipc.readAgain(a.id)),
    },
    {
      label: "Find the file",
      onSelect: () => void findFile(a),
    },
    {
      label: "What could not be read",
      disabled: a.problems === 0,
      onSelect: () => show({ type: "problems", archive: a.id }),
    },
    null,
    { label: "Remove from Letterloft", danger: true, onSelect: () => remove(a) },
  ];
};

async function findFile(a: Archive) {
  const folder = !/\.(pst|ost|mbox|mbx|eml|msg)$/i.test(a.path) && a.format.includes("EML");
  if (await attempt(() => ipc.findArchive(a.id, folder))) say(`${a.name} was found.`);
}

function remove(a: Archive) {
  show({
    type: "confirm",
    title: `Remove ${a.name}?`,
    text: "Letterloft forgets this archive with its stars. The archive file itself stays where it is, untouched. Letters already in a case keep their record there.",
    action: "Remove",
    danger: true,
    go: async () => {
      select(null);
      ask({ archive: null, folder: null });
      await ipc.removeArchive(a.id);
      await refresh();
      say(`${a.name} was removed. Its file was not touched.`);
    },
  });
}

export function SideList() {
  const lib = useLibrary().data;
  const where = useStore((s) => s.ask);
  const [open, setOpen] = useState<Record<string, boolean>>({});
  if (!lib) return null;
  const everything =
    where.archive === null && where.text === "" && where.person === null && where.year === null;
  const starred = where.text === "is:starred";
  const flip = (k: string, now: boolean) => setOpen((o) => ({ ...o, [k]: !now }));
  return (
    <nav aria-label="Archives and folders" className="flex min-h-0 flex-1 flex-col overflow-y-auto pb-3">
      <button
        type="button"
        className="row mt-2 h-[30px]"
        aria-current={everything}
        onClick={() => ask({ ...emptyAsk, order: where.order, grouped: where.grouped })}
      >
        <IconInbox size={16} className="text-muted" />
        <span className="flex-1">All letters</span>
      </button>
      <button
        type="button"
        className="row h-[30px]"
        aria-current={starred}
        onClick={() => ask({ ...emptyAsk, order: where.order, grouped: where.grouped, text: "is:starred" })}
      >
        <IconStar size={16} className="text-twine" />
        <span className="flex-1">Starred</span>
        <span className="text-12 font-normal text-muted tabular-nums">
          {lib.stars > 0 && count(lib.stars)}
        </span>
      </button>
      {lib.searches.map((s) => (
        <Search key={s.id} s={s} on={where.text === s.query} />
      ))}
      <div className="mt-3 flex items-center pr-1 pl-3">
        <h2 className="flex-1 text-muted">Archives</h2>
        <DropMenu
          align="end"
          trigger={
            <button type="button" aria-label="Open an archive" className="btn btn-plain btn-icon">
              <IconPlus size={16} />
            </button>
          }
          items={[
            {
              label: "Open archives",
              keys: "Ctrl+O",
              icon: <IconArchive size={15} />,
              onSelect: () => void pickArchives(false),
            },
            {
              label: "Open a folder",
              icon: <IconFolderPlus size={15} />,
              onSelect: () => void pickArchives(true),
            },
            null,
            !lib.archives.some((a) => a.sample) && {
              label: "Open the sample archive",
              onSelect: () => void openSample(),
            },
          ]}
        />
      </div>
      {lib.archives.map((a) => (
        <ArchiveRow
          key={a.id}
          a={a}
          open={open}
          flip={flip}
          current={where.archive === a.id && where.folder === null}
          folder={where.archive === a.id ? where.folder : null}
        />
      ))}
    </nav>
  );
}

function Search({ s, on }: { s: SavedSearch; on: boolean }) {
  return (
    <ContextMenu
      items={() => [
        { label: "Search", onSelect: () => ask({ text: s.query, typing: false }) },
        {
          label: "Delete search",
          danger: true,
          onSelect: async () => {
            await attempt(() => ipc.deleteSearch(s.id));
            await refresh();
            say(`The search “${s.name}” was deleted.`, {
              action: {
                label: "Undo",
                go: () => void attempt(() => ipc.saveSearch(s.name, s.query)).then(refresh),
              },
            });
          },
        },
      ]}
    >
      <button
        type="button"
        className="row h-[30px]"
        aria-current={on}
        title={s.query}
        onClick={() =>
          ask({ text: s.query, typing: false, archive: null, folder: null, year: null, month: null })
        }
      >
        <IconBookmark size={16} className="shrink-0 text-muted" />
        <span className="truncate">{s.name}</span>
      </button>
    </ContextMenu>
  );
}

function ArchiveRow({
  a,
  open,
  flip,
  current,
  folder,
}: {
  a: Archive;
  open: Record<string, boolean>;
  flip: (k: string, now: boolean) => void;
  current: boolean;
  folder: number | null;
}) {
  const roots = useMemo(() => tree(a.folders), [a.folders]);
  const k = `a${a.id}`;
  const shown = open[k] ?? true;
  const busy = ["reading", "attachments", "waiting"].includes(a.status.stage);
  const choose = () => ask({ archive: a.id, folder: null });
  const span = a.first !== null && a.last !== null ? `${shortDate(a.first)} to ${shortDate(a.last)}` : "";
  return (
    <div className="mt-0.5">
      <ContextMenu items={() => archiveMenu(a)}>
        <div className="row h-[32px] pl-1" aria-current={current}>
          <button
            type="button"
            aria-label={shown ? `Fold ${a.name}` : `Unfold ${a.name}`}
            aria-expanded={shown}
            className="grid size-5 shrink-0 place-items-center text-muted"
            onClick={() => flip(k, shown)}
          >
            <IconChevronRight size={14} className={cx("transition-transform", shown && "rotate-90")} />
          </button>
          <button
            type="button"
            className="h-full min-w-0 flex-1 truncate text-left font-semibold"
            title={[a.path, a.format, size(a.size), span].filter(Boolean).join("\n")}
            onClick={choose}
          >
            {a.name}
          </button>
          <span className="text-12 font-normal text-muted tabular-nums">{count(a.letters)}</span>
        </div>
      </ContextMenu>
      {(a.missing || a.changed || a.status.stage === "failed" || a.status.stage === "paused" || busy) && (
        <div className="mr-2 mb-1 ml-6 text-12 text-muted">
          {a.missing ? (
            <Note text="Its file is not where it was." action="Find the file" go={() => void findFile(a)} />
          ) : a.status.stage === "failed" ? (
            <Note
              text={`${a.status.error?.message ?? "It could not be read."} ${a.status.error?.hint ?? ""}`}
              action="Try again"
              go={() => void attempt(() => ipc.continueArchive(a.id))}
              bad
            />
          ) : a.status.stage === "paused" ? (
            <Note
              text="Reading is paused."
              action="Go on"
              go={() => void attempt(() => ipc.continueArchive(a.id))}
            />
          ) : a.changed && !busy ? (
            <Note
              text="The file has changed since it was read."
              action="Read again"
              go={() => void attempt(() => ipc.readAgain(a.id))}
            />
          ) : (
            <div title={readingText(a)}>
              <Twine done={a.status.done} total={a.status.total} label={readingText(a)} />
            </div>
          )}
        </div>
      )}
      {shown &&
        roots.map((f) => (
          <FolderRow key={f.id} f={f} a={a} depth={0} open={open} flip={flip} folder={folder} />
        ))}
    </div>
  );
}

const Note = ({ text, action, go, bad }: { text: string; action: string; go: () => void; bad?: boolean }) => (
  <>
    <span className={cx(bad && "text-red")}>{text}</span>{" "}
    <button type="button" className="link" onClick={go}>
      {action}
    </button>
  </>
);

function FolderRow({
  f,
  a,
  depth,
  open,
  flip,
  folder,
}: {
  f: Node;
  a: Archive;
  depth: number;
  open: Record<string, boolean>;
  flip: (k: string, now: boolean) => void;
  folder: number | null;
}) {
  const k = `${a.id}/${f.id}`;
  const shown = open[k] ?? depth < 1;
  return (
    <>
      <div
        className="row"
        aria-current={folder === f.id}
        style={{ paddingLeft: 18 + Math.min(depth, 8) * 14 }}
      >
        {f.inside.length > 0 ? (
          <button
            type="button"
            aria-label={shown ? `Fold ${f.name}` : `Unfold ${f.name}`}
            aria-expanded={shown}
            className="grid size-5 shrink-0 place-items-center text-muted"
            onClick={() => flip(k, shown)}
          >
            <IconChevronRight size={13} className={cx("transition-transform", shown && "rotate-90")} />
          </button>
        ) : (
          <span className="size-5 shrink-0" />
        )}
        <button
          type="button"
          className="flex h-7 min-w-0 flex-1 items-center gap-1.5 text-left"
          title={`${f.path}, ${plural(f.sum, "letter")}`}
          onClick={() => ask({ archive: a.id, folder: f.id })}
        >
          <IconFolder size={15} className="shrink-0 text-faint" />
          <span className="truncate">{f.name || "No name"}</span>
        </button>
        <span className="text-12 font-normal text-muted tabular-nums">{f.sum > 0 && count(f.sum)}</span>
      </div>
      {shown &&
        f.inside.map((c) => (
          <FolderRow key={c.id} f={c} a={a} depth={depth + 1} open={open} flip={flip} folder={folder} />
        ))}
    </>
  );
}
