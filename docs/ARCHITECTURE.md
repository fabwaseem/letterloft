# Architecture

Letterloft is a [Tauri 2](https://v2.tauri.app/) app: Rust does the work, a React page shows it. The page has no access to files or the
network; it can only call the commands in `src-tauri/src/commands.rs`.

## Rust, `src-tauri/src`

| Folder | What it does |
| --- | --- |
| `core` | Readers and writers without state: PST and OST (`pst`), MBOX, EML, MSG, winmail.dat, RTF, cleaning HTML, quotes, the search language, PDF pages |
| `db` | SQLite: opening, migrations |
| `service` | The library: archives and their indexes, search, missing letters, export, evidence, the helper process |
| `platform` | What differs between systems |

## How an archive is read

1. **Outline.** One pass finds every letter and its place in the file: MBOX by scanning, PST by its own tables. The archive can be browsed
   as soon as the first letters are in.
2. **Letters.** Several threads read the letters. Facts go into memory, words into a full-text index (SQLite FTS5).
3. **Attachments.** Their text is read by a second copy of the program, started with `--read-documents`.

Progress is saved with each batch, so a stop or a crash loses nothing. Letters are always read again from the archive when they are shown.
The index holds no copy of attachments.

## Missing letters

Every reply names the letters before it in `In-Reply-To` and `References`, and usually quotes them. `core/quotes.rs` splits a letter into
its own words and what it quotes, in many languages. `service/missing.rs` collects the names and quotes that no archive holds and joins
those that mean the same letter.

## Files from strangers

Everything in an archive is untrusted. [Safety](SAFETY.md) lists the attacks and the answers. The main ones: readers with limits, HTML
cleaned in Rust and shown in a frame without scripts, documents read in a separate process, and pictures served by the app's own `loft`
address, which can return nothing but pictures.

## Page, `src`

`features` has one folder for each view. `lib/ipc.ts` has the types of all commands, `lib/store.ts` the state of the window, `lib/platform.ts`
the differences between systems. Lists are virtual: the page asks for the few rows it shows. The look is described in [Design](DESIGN.md).
