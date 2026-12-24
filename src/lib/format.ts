// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import type { Item, Line, Person, Sort } from "./ipc";

/** Minutes from UTC here and now, which the shelf uses to turn the years. */
export const zone = -new Date().getTimezoneOffset();
export const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];
const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

export const count = (n: number) => n.toLocaleString("en-US");
export const plural = (n: number, one: string, many = `${one}s`) => `${count(n)} ${n === 1 ? one : many}`;

export function size(n: number) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${Math.round(n / 1024)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}

const two = (n: number) => String(n).padStart(2, "0");
/** The clock on the writer's wall, when the letter says where that was. */
const wall = (secs: number, z: number | null) => new Date((secs + (z ?? zone) * 60) * 1000);

export function longDate(secs: number | null, z: number | null = null) {
  if (secs === null) return "No date";
  const d = wall(secs, z);
  return `${DAYS[d.getUTCDay()]} ${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]} ${d.getUTCFullYear()}, ${two(d.getUTCHours())}:${two(d.getUTCMinutes())}`;
}
export function shortDate(secs: number | null, z: number | null = null) {
  if (secs === null) return "No date";
  const d = wall(secs, z);
  return `${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]?.slice(0, 3)} ${d.getUTCFullYear()}`;
}
export function stampDate(secs: number, z: number | null) {
  const d = wall(secs, z);
  return {
    day: `${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]?.slice(0, 3)}`,
    year: String(d.getUTCFullYear()),
    time: `${two(d.getUTCHours())}:${two(d.getUTCMinutes())}`,
  };
}
export function zoneName(z: number | null) {
  if (z === null) return "";
  const a = Math.abs(z);
  return `UTC${z < 0 ? "-" : "+"}${two(Math.floor(a / 60))}:${two(a % 60)}`;
}
export const monthOf = (m: number) => `${MONTHS[m % 12]?.slice(0, 3)} ${Math.floor(m / 12)}`;

export const personLabel = (p: Person) => p.name || p.address || "Unknown sender";
export const fullPerson = (p: Person) =>
  p.name && p.address && p.name !== p.address ? `${p.name} <${p.address}>` : p.name || p.address;

export const sortName: Record<Sort, string> = {
  picture: "Pictures",
  pdf: "PDF",
  document: "Documents",
  sheet: "Spreadsheets",
  slides: "Presentations",
  message: "Letters",
  media: "Sound and video",
  zip: "Compressed",
  other: "Other",
};

export const key = (i: Item) => `${i.archive}:${i.id}`;
export const same = (a: Item | null, b: Item | null) => a?.archive === b?.archive && a?.id === b?.id;
export const subjectOf = (l: Pick<Line, "subject">) => l.subject || "No subject";

/** A steady pseudo-random number from 0 to 1, so a stack looks the same every time. */
export function jitter(seed: number) {
  const x = Math.sin(seed * 12.9898 + 78.233) * 43758.5453;
  return x - Math.floor(x);
}

/** How many sheets a stack shows. Small years stay visible beside very large ones. */
export const sheets = (n: number, most: number, limit: number) =>
  n === 0 ? 0 : Math.max(1, Math.round(Math.sqrt(n / Math.max(most, 1)) * limit));

const host = (url: string) => {
  try {
    const u = new URL(url);
    return u.protocol === "mailto:" ? u.pathname.split("@")[1] : u.hostname;
  } catch {
    return undefined;
  }
};
/** Says when a link's words name another place than the link goes to. */
export function linkTrick(shown: string, url: string): string | null {
  const named = /(?:https?:\/\/|www\.)?((?:[a-z0-9-]+\.)+[a-z]{2,})/i.exec(shown.trim())?.[1];
  const real = host(url)?.toLowerCase();
  if (!real) return "This address is not written correctly.";
  if (real.startsWith("xn--") || real.includes(".xn--"))
    return "This address uses foreign letters that can look like ordinary ones.";
  if (/^[\d.]+$/.test(real)) return "This link goes to a bare number instead of a name.";
  if (url.includes("@") && !url.startsWith("mailto:"))
    return "This address has a name before an @ sign, which can hide the real place.";
  if (!named) return null;
  const strip = (h: string) => h.toLowerCase().replace(/^www\./, "");
  const [a, b] = [strip(named), strip(real)];
  return a === b || b.endsWith(`.${a}`) || a.endsWith(`.${b}`)
    ? null
    : `The text says ${named}, but the link goes to ${real}.`;
}

/** Puts quotes around a value for the search box when it needs them. */
export const quoted = (s: string) => (/[\s:"]/.test(s) ? `"${s.replaceAll('"', "")}"` : s);
/** Adds a filter to a search, replacing an earlier one of the same name. */
export function withFilter(text: string, name: string, value: string | null) {
  const rest = text
    .replace(new RegExp(`(^|\\s)${name}:("[^"]*"|\\S*)`, "gi"), " ")
    .replace(/\s+/g, " ")
    .trim();
  return value === null ? rest : `${rest} ${name}:${quoted(value)}`.trim();
}
