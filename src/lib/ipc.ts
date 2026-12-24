// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { invoke } from "@tauri-apps/api/core";

export type ErrorKind = "gone" | "unreadable" | "cancelled" | "input" | "io" | "network" | "internal";
export interface AppError {
  kind: ErrorKind;
  message: string;
  hint?: string;
  detail?: string;
}
export interface Item {
  archive: number;
  id: number;
}
export type Stage = "waiting" | "reading" | "attachments" | "ready" | "paused" | "failed";
export interface Status {
  stage: Stage;
  done: number;
  total: number;
  bytes: boolean;
  error: AppError | null;
}
export interface Folder {
  id: number;
  parent: number | null;
  name: string;
  path: string;
  letters: number;
}
export interface Archive {
  id: number;
  name: string;
  path: string;
  sample: boolean;
  format: string;
  size: number;
  letters: number;
  files: number;
  problems: number;
  first: number | null;
  last: number | null;
  status: Status;
  missing: boolean;
  changed: boolean;
  folders: Folder[];
}
export type Theme = "system" | "light" | "dark";
export interface ViewSizes {
  side?: number;
  list?: number;
  shelf?: boolean;
  grouped?: boolean;
  order?: Order;
}
export interface Settings {
  theme: Theme;
  textSize: number;
  readAttachments: boolean;
  hideCopies: boolean;
  paper: "a4" | "letter";
  active: number | null;
  view: ViewSizes | null;
}
export interface SavedSearch {
  id: number;
  name: string;
  query: string;
}
export interface Library {
  archives: Archive[];
  settings: Settings;
  searches: SavedSearch[];
  recent: string[];
  stars: number;
  dataFolder: string;
  version: string;
}
export type Order = "newest" | "oldest" | "sender" | "largest" | "best";
export interface Ask {
  text: string;
  typing: boolean;
  archive: number | null;
  folder: number | null;
  year: number | null;
  month: number | null;
  person: string | null;
  order: Order;
  grouped: boolean;
  hideCopies: boolean;
  zone: number;
}
export interface Year {
  year: number;
  total: number;
  found: number;
  months: number[];
}
export interface Opened {
  list: number;
  count: number;
  letters: number;
  years: Year[];
  marks: string[];
  problem: string | null;
  hiddenCopies: number;
}
export type Kind = "mail" | "calendar" | "contact" | "task" | "note" | "post" | "report" | "other";
export interface Line extends Item {
  subject: string;
  from: string;
  address: string;
  to: string;
  preview: string;
  labels: string;
  date: number | null;
  zone: number | null;
  kind: Kind;
  files: boolean;
  unread: boolean;
  important: boolean;
  risky: boolean;
  encrypted: boolean;
  problem: boolean;
  recovered: boolean;
  starred: boolean;
  size: number;
  letters: number;
}
export interface Person {
  name: string;
  address: string;
}
export type Sort =
  "picture" | "pdf" | "document" | "sheet" | "slides" | "message" | "media" | "zip" | "other";
export interface FileView {
  idx: number;
  name: string;
  mime: string;
  size: number;
  sort: Sort;
  risk: string | null;
  inline: boolean;
  message: boolean;
  link: string | null;
  problem: string | null;
}
export interface Letter extends Item {
  path: number[];
  kind: Kind;
  subject: string;
  from: Person;
  to: Person[];
  cc: Person[];
  bcc: Person[];
  replyTo: Person[];
  date: number | null;
  zone: number | null;
  received: number | null;
  html: string | null;
  text: string | null;
  links: string[];
  blocked: number;
  files: FileView[];
  labels: string[];
  facts: [string, string][];
  problems: string[];
  encrypted: boolean;
  place: string;
  original: boolean;
  starred: boolean;
  cases: number[];
}
export interface Raw {
  text: string;
  cut: boolean;
  original: boolean;
  size: number;
  sha256: string;
}
export interface FileItem {
  archive: number;
  file: number;
}
export type FileOrder = "newest" | "oldest" | "name" | "largest";
export interface FileAsk {
  text: string;
  archive: number | null;
  sort: Sort | null;
  year: number | null;
  order: FileOrder;
  risky: boolean;
  inline: boolean;
  zone: number;
}
export interface OpenedFiles {
  list: number;
  count: number;
  bytes: number;
  sorts: Partial<Record<Sort, number>>;
  risky: number;
  years: [number, number][];
}
export interface FileLine extends FileItem {
  message: number;
  idx: number;
  name: string;
  size: number;
  sort: Sort;
  risk: string | null;
  inline: boolean;
  isMessage: boolean;
  date: number | null;
  from: string;
  subject: string;
}
export interface Writer {
  key: string;
  name: string;
  address: string;
  letters: number;
  first: number;
  last: number;
  months: number[];
}
/** A letter that others answer or quote and no open archive holds. */
export interface GoneLine {
  key: string;
  who: string;
  address: string;
  guessed: boolean;
  subject: string;
  date: number | null;
  /** Only the day is known. */
  day: boolean;
  zone: number | null;
  by: number | null;
  named: boolean;
  words: number;
  letters: number;
}
export interface Quiet {
  from: number;
  to: number;
  letters: number;
  usual: number;
}
export interface FoundAgain {
  archive: number;
  name: string;
  total: number;
  letters: Line[];
}
export interface Missing {
  lines: GoneLine[];
  total: number;
  readable: number;
  quiet: Quiet[];
  searched: number;
  start: number;
  /** Letters that are there, and letters that are missing, for every month. */
  months: [number, number][];
}
export interface GoneLetter {
  gone: GoneLine;
  versions: { line: Line; place: string; text: string; name: string; to: string; level: number }[];
  answers: Line[];
}
export interface Altered {
  compared: number;
  unreadable: number;
  quotes: {
    original: Line;
    quotedIn: Line;
    changes: { before: string; was: string; quoted: string; after: string }[];
  }[];
}
export interface Story {
  missing: GoneLine[];
  rest: Line[];
  restTotal: number;
}

export interface Timeline {
  start: number;
  months: number[];
  writers: Writer[];
  people: number;
  hours: number[][];
}
export interface Copies {
  groups: number;
  extra: number;
  bytes: number;
  similar: number;
}
export interface CopyGroup {
  same: boolean;
  total: number;
  letters: (Line & { place: string })[];
}
export interface Problem {
  archive: number;
  place: string;
  what: string;
  message: number | null;
}
export interface What {
  list?: number;
  items?: Item[];
}
export type Format = "pdf" | "eml" | "mbox" | "csv";
export interface ExportAsk {
  what: What;
  format: Format;
  to: string;
  keepFolders: boolean;
  separate: boolean;
  attachments: boolean;
  skipCopies: boolean;
}
export interface Outcome {
  folder: string;
  files: number;
  letters: number;
  bytes: number;
  failed: { what: string; why: string }[];
  failures: number;
  skippedCopies: number;
  rebuilt: number;
}
export interface Progress {
  job: number;
  done: number;
  total: number;
  doing: string;
  finished: Outcome | null;
  error: AppError | null;
}
export interface CaseLine {
  id: number;
  name: string;
  reference: string;
  created: number;
  letters: number;
}
export interface CaseFacts {
  name: string;
  reference: string;
  examiner: string;
  notes: string;
  prefix: string;
}
export interface CaseItem {
  id: number;
  archive: number;
  message: number;
  note: string;
  added: number;
  subject: string;
  sender: string;
  date: number | null;
  zone: number | null;
  place: string;
  sha256: string;
  available: boolean;
}
export interface Case extends CaseFacts {
  id: number;
  created: number;
  items: CaseItem[];
  sources: { path: string; size: number; sha256: string; hashed: number }[];
  log: { at: number; action: string; detail: string; hash: string }[];
  logIntact: boolean;
}
export type LoftEvent =
  | { type: "reading"; archive: number; status: Status; letters: number; problems: number }
  | { type: "library" }
  | ({ type: "job" } & Progress)
  | { type: "open"; paths: string[] };

const at = (i: Item): Item => ({ archive: i.archive, id: i.id });

export const ipc = {
  library: () => invoke<Library>("library"),
  waitingPaths: () => invoke<string[]>("waiting_paths"),
  addPaths: (paths: string[]) =>
    invoke<{ ids: number[]; errors: [string, AppError][] }>("add_paths", { paths }),
  pickArchives: (folder: boolean) => invoke<string[]>("pick_archives", { folder }),
  pickFolder: (title: string) => invoke<string | null>("pick_folder", { title }),
  openSample: () => invoke<number>("open_sample"),
  renameArchive: (id: number, name: string) => invoke<void>("rename_archive", { id, name }),
  removeArchive: (id: number) => invoke<void>("remove_archive", { id }),
  pauseArchive: (id: number) => invoke<void>("pause_archive", { id }),
  continueArchive: (id: number) => invoke<void>("continue_archive", { id }),
  readAgain: (id: number) => invoke<void>("read_again", { id }),
  findArchive: (id: number, folder: boolean) => invoke<boolean>("find_archive", { id, folder }),
  problems: (archive: number | null, from: number, count: number) =>
    invoke<{ total: number; lines: Problem[] }>("problems", { archive, from, count }),
  saveProblems: (archive: number | null) => invoke<string | null>("save_problems", { archive }),
  openList: (ask: Ask) => invoke<Opened>("open_list", { ask }),
  lines: (list: number, from: number, count: number) => invoke<Line[]>("lines", { list, from, count }),
  findInList: (list: number, item: Item) => invoke<number | null>("find_in_list", { list, item: at(item) }),
  listPart: (list: number, from: number, to: number) => invoke<Item[]>("list_part", { list, from, to }),
  letter: (item: Item, path: number[]) => invoke<Letter>("letter", { item: at(item), path }),
  thread: (item: Item) => invoke<Line[]>("thread", { item: at(item) }),
  checkFiles: (item: Item, path: number[]) =>
    invoke<(string | null)[]>("check_files", { item: at(item), path }),
  raw: (item: Item, path: number[]) => invoke<Raw>("raw_letter", { item: at(item), path }),
  lookInside: (item: Item, path: number[]) => invoke<string>("look_inside", { item: at(item), path }),
  saveAttachment: (item: Item, path: number[], name: string) =>
    invoke<string | null>("save_attachment", { item: at(item), path, name }),
  openCopy: (item: Item, path: number[]) => invoke<string>("open_copy", { item: at(item), path }),
  saveLetterFiles: (item: Item) => invoke<number | null>("save_letter_files", { item: at(item) }),
  saveFiles: (list: number | null, files: FileItem[], byLetter: boolean) =>
    invoke<number | null>("save_files", { list, files, byLetter }),
  openFiles: (ask: FileAsk) => invoke<OpenedFiles>("open_files", { ask }),
  fileLines: (list: number, from: number, count: number) =>
    invoke<FileLine[]>("file_lines", { list, from, count }),
  timeline: (archive: number | null, text: string, who: string, zone: number) =>
    invoke<Timeline>("timeline", { archive, text, who, zone }),
  missing: (archive: number | null, text: string) => invoke<Missing>("missing", { archive, text }),
  goneLetter: (key: string) => invoke<GoneLetter>("gone_letter", { key }),
  goneIn: (item: Item) => invoke<GoneLine[]>("gone_in", { item: { archive: item.archive, id: item.id } }),
  saveMissing: (archive: number | null) => invoke<number | null>("save_missing", { archive }),
  compareQuotes: () => invoke<number>("compare_quotes"),
  foundAgain: () => invoke<FoundAgain | null>("found_again"),
  alteredQuotes: () => invoke<Altered | null>("altered_quotes"),
  caseStory: (id: number) => invoke<Story>("case_story", { case: id }),
  addRest: (id: number) => invoke<number>("add_rest", { case: id }),
  firstWords: (files: FileItem[]) =>
    invoke<(string | null)[]>("first_words", {
      files: files.map((f) => ({ archive: f.archive, file: f.file })),
    }),
  copies: () => invoke<Copies>("copies"),
  copyGroups: (from: number, count: number) => invoke<CopyGroup[]>("copy_groups", { from, count }),
  star: (items: Item[], on: boolean) => invoke<void>("star", { items: items.map(at), on }),
  saveSearch: (name: string, query: string) => invoke<number>("save_search", { name, query }),
  deleteSearch: (id: number) => invoke<void>("delete_search", { id }),
  usedSearch: (query: string) => invoke<void>("used_search", { query }),
  forgetRecent: () => invoke<void>("forget_recent"),
  changeSettings: (part: Partial<Settings>) => invoke<Settings>("change_settings", { part }),
  export: (ask: ExportAsk) => invoke<number>("export", { ask }),
  cancelJob: (id: number) => invoke<void>("cancel_job", { id }),
  printPage: (what: What, path: number[]) => invoke<string>("print_page", { ask: { what, path } }),
  cases: () => invoke<CaseLine[]>("cases"),
  case: (id: number) => invoke<Case>("case", { id }),
  newCase: (facts: CaseFacts) => invoke<number>("new_case", { facts }),
  changeCase: (id: number, facts: CaseFacts) => invoke<void>("change_case", { id, facts }),
  deleteCase: (id: number) => invoke<void>("delete_case", { id }),
  addToCase: (id: number, what: What) => invoke<number>("add_to_case", { id, what }),
  removeFromCase: (id: number, items: number[]) => invoke<void>("remove_from_case", { id, items }),
  noteOnItem: (id: number, item: number, note: string) => invoke<void>("note_on_item", { id, item, note }),
  checkSources: (id: number) => invoke<number>("check_sources", { id }),
  packageCase: (id: number) => invoke<number | null>("package_case", { id }),
  exportOwnData: () => invoke<string | null>("export_own_data"),
  openLink: (url: string) => invoke<void>("open_link", { url }),
  showPath: (path: string | null) => invoke<void>("show_path", { path }),
};

export function asError(e: unknown): AppError {
  if (e && typeof e === "object" && "message" in e && "kind" in e) return e as AppError;
  return { kind: "internal", message: "Something went wrong.", detail: String(e) };
}
