// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import {
  IconAlertTriangle,
  IconDots,
  IconFile,
  IconFileSpreadsheet,
  IconFileText,
  IconFileTypePdf,
  IconFileZip,
  IconLink,
  IconMail,
  IconMovie,
  IconPhoto,
  IconPresentation,
} from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { cx, DropMenu } from "@/components/ui";
import { attempt, track } from "@/lib/actions";
import { plural, size } from "@/lib/format";
import { type FileLine, type FileView, type Item, ipc, type Letter, type Sort } from "@/lib/ipc";
import { markNote } from "@/lib/platform";
import { enter, say, show } from "@/lib/store";

export const SORT_ICON: Record<Sort, typeof IconFile> = {
  picture: IconPhoto,
  pdf: IconFileTypePdf,
  document: IconFileText,
  sheet: IconFileSpreadsheet,
  slides: IconPresentation,
  message: IconMail,
  media: IconMovie,
  zip: IconFileZip,
  other: IconFile,
};

export async function saveOne(item: Item, path: number[], name: string, risk: string | null) {
  const go = async () => {
    const to = await attempt(() => ipc.saveAttachment(item, path, name));
    if (to)
      say(`${name} was saved.`, {
        action: { label: "Show in folder", go: () => void attempt(() => ipc.showPath(to)) },
      });
  };
  if (!risk) return go();
  show({
    type: "confirm",
    title: "Save a risky file?",
    text: `${name}. ${risk} Save it only if you know who sent it and why. ${markNote}`,
    action: "Save anyway",
    danger: true,
    go,
  });
}

export async function openOne(item: Item, path: number[], name: string) {
  if ((await attempt(() => ipc.openCopy(item, path))) !== undefined)
    say(`A copy of ${name} was opened. The archive was not changed.`);
}

const asLine = (l: Letter, f: FileView, risk: string | null): FileLine => ({
  archive: l.archive,
  file: -1,
  message: l.id,
  idx: f.idx,
  name: f.name,
  size: f.size,
  sort: f.sort,
  risk,
  inline: f.inline,
  isMessage: f.message,
  date: l.date,
  from: l.from.name || l.from.address,
  subject: l.subject,
});

export function Files({ letter }: { letter: Letter }) {
  const shown = letter.files.filter((f) => !f.inline || !letter.html);
  // Names can lie, so the contents are looked at too as soon as the letter is open.
  const checked = useQuery({
    queryKey: ["check", letter.archive, letter.id, letter.path],
    queryFn: () => ipc.checkFiles(letter, letter.path),
    enabled: shown.length > 0,
    gcTime: 60_000,
  }).data;
  if (shown.length === 0) return null;
  const riskOf = (f: FileView) => checked?.[f.idx] ?? f.risk;
  const risky = shown.filter(riskOf);
  return (
    <section aria-label="Attachments" className="mx-7 mb-5 border-y py-2.5">
      <div className="mb-1.5 flex items-center gap-3 text-12 text-muted">
        {plural(shown.length, "attachment")}, {size(shown.reduce((n, f) => n + f.size, 0))}
        {shown.length > 1 && letter.path.length === 0 && (
          <button
            type="button"
            className="link"
            onClick={async () =>
              track(await attempt(() => ipc.saveLetterFiles(letter)), "Saving attachments", "attachment")
            }
          >
            Save all
          </button>
        )}
      </div>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(230px,1fr))] gap-x-3 gap-y-1">
        {shown.map((f) => {
          const risk = riskOf(f);
          const Icon = risk ? IconAlertTriangle : SORT_ICON[f.sort];
          const path = [...letter.path, f.idx];
          const open = () => {
            if (f.link) show({ type: "link", url: f.link, shown: f.name });
            else if (f.message) enter(path);
            else show({ type: "preview", file: asLine(letter, f, risk), path });
          };
          const about = f.problem
            ? "Could not be read"
            : risk
              ? `Risky, ${size(f.size)}`
              : f.link
                ? "Kept on the internet"
                : size(f.size);
          return (
            <div key={f.idx} className="flex min-w-0 items-center gap-1">
              <button
                type="button"
                className="flex min-w-0 flex-1 items-center gap-2 rounded-[3px] px-1.5 py-1 text-left hover:bg-hover"
                title={[f.name, risk, f.problem].filter(Boolean).join("\n")}
                onClick={open}
              >
                <Icon size={20} stroke={1.5} className={cx("shrink-0", risk ? "text-red" : "text-blue")} />
                <span className="min-w-0">
                  <span className="block truncate">{f.name}</span>
                  <span
                    className={cx("block truncate text-12", risk || f.problem ? "text-red" : "text-muted")}
                  >
                    {about}
                  </span>
                </span>
              </button>
              <DropMenu
                align="end"
                trigger={
                  <button
                    type="button"
                    aria-label={`Actions for ${f.name}`}
                    className="btn btn-plain btn-icon"
                  >
                    <IconDots size={15} />
                  </button>
                }
                items={
                  f.link
                    ? [{ label: "Show the address", icon: <IconLink size={15} />, onSelect: open }]
                    : [
                        { label: f.message ? "Open the letter" : "Look at it safely", onSelect: open },
                        { label: "Save", onSelect: () => void saveOne(letter, path, f.name, risk) },
                        !f.message && {
                          label: "Open a copy with its own program",
                          disabled: risk !== null,
                          onSelect: () => void openOne(letter, path, f.name),
                        },
                      ]
                }
              />
            </div>
          );
        })}
      </div>
      {risky.length > 0 && (
        <div className="notice notice-danger mt-2">
          <IconAlertTriangle size={16} className="mt-px shrink-0 text-red" />
          <div className="min-w-0">
            {risky.slice(0, 3).map((f) => (
              <div key={f.idx} className="break-words">
                <strong className="font-semibold">{f.name}</strong>: {riskOf(f)}
              </div>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}
