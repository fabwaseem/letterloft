<p align="center"><img src="assets/logo.svg" width="112" alt=""></p>
<h1 align="center">Letterloft</h1>
<p align="center">Opens old mail archives, finds any letter in them and shows which letters are missing.</p>
<p align="center">
  <a href="https://github.com/fabwaseem/letterloft/actions/workflows/ci.yml"><img src="https://github.com/fabwaseem/letterloft/actions/workflows/ci.yml/badge.svg" alt="Checks"></a>
  <a href="https://github.com/fabwaseem/letterloft/releases"><img src="https://img.shields.io/github/v/release/fabwaseem/letterloft?include_prereleases" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/fabwaseem/letterloft" alt="Licence: AGPL-3.0"></a>
</p>

![Twelve years of a bakery's mail: a shelf of years, the list of letters and one letter open](docs/screenshots/letters.png)

## Why

Old mail ends up in files that only one program can open: a PST from Outlook, an MBOX from a web mail export. Years later somebody needs
one letter out of a hundred thousand, and the program is gone.

Letterloft opens these files directly, without Outlook and without changing them. It is free, works offline and keeps everything on your
own computer.

## What it does

**Shows letters that are missing.** Replies name and quote letters that nobody kept. Letterloft lists them, reads their words out of the
quotes and points at months that are strangely quiet. Add another archive, and it says which gaps that one closes.

![A letter nobody kept, read from a quote](docs/screenshots/missing.png)

**Searches everything.** Words, people, dates, folders and attachments, including text inside PDF, Word, Excel, PowerPoint and
OpenDocument files. For example `from:samir has:pdf before:2012 "back wall"`.

![Letters found for a search, with the words marked](docs/screenshots/search.png)

**Reads safely.** Scripts in letters never run, pictures from the internet stay blocked, links show where they really lead, and risky
files are marked.

**Puts all attachments in one place**, with previews and saving in bulk.

![Attachments of an archive as a gallery](docs/screenshots/attachments.png)

**Gets your mail out.** PDF, EML, MBOX and CSV, with dates, headers and folders kept.

**Collects evidence.** Put letters in a case, add the rest of their conversations and write a package with numbered pages, SHA-256
checksums, a log and a report. It records what was done. It is not a legal certification.

![A case with its letters](docs/screenshots/case.png)

It also finds copies across archives, shows who wrote when, and compares what a quote says with the letter it quotes.

## Download

Everything is on the [releases page](https://github.com/fabwaseem/letterloft/releases).

| System | File |
| --- | --- |
| Windows 10 and 11, 64-bit | `Letterloft_…_x64-setup.exe` |

The file is not signed, so Windows warns about it. [Installing](docs/INSTALL.md) says what to expect and how to check a
download.

## First steps

1. Open the sample archive to look around. It is the mail of an invented bakery.
2. Press Ctrl+O, or drop a PST, OST, MBOX, EML or MSG file, or a folder of them, on the window.
3. Read while the rest is still being indexed. Search with Ctrl+F.
4. Look at **Missing** to see which letters are not there.

More in the [guide](docs/USER_GUIDE.md).

## Systems

| System | State |
| --- | --- |
| Windows 10 and 11 | supported |
| macOS, Linux | not supported yet; contributions are welcome |

## Limits

This is a first release, and nobody but its maker has used it. It has not been tried by a lawyer, an archivist or with a screen reader.

- Keep the original archive. Letterloft never writes to it, but an export is not a replacement for it.
- Old PST files from before Outlook 2003 are read, but only a file converted for the test was available, not a real one.
- A password on a PST never encrypted anything, so such files open. Files encrypted by the system do not.
- Letters encrypted with S/MIME or PGP are shown as encrypted, not decrypted.
- Text in scanned pictures is not read. Calendar entries, contacts and tasks appear as plain items.

Sizes that were really tested, up to a million letters, are in [Speed](docs/PERFORMANCE.md).

## Privacy

No account, no telemetry and no network calls. [More](docs/PRIVACY.md).

## Build it yourself

You need a current stable Rust, Node 24 or newer, pnpm and the Visual Studio C++ build tools.

```sh
pnpm install
pnpm tauri dev      # run it
pnpm tauri build    # make an installer
```

[Development](docs/DEVELOPMENT.md) has the tests and tools, [Architecture](docs/ARCHITECTURE.md) explains how it fits together.

## Contributing

Reports and changes are welcome; start with [CONTRIBUTING.md](CONTRIBUTING.md). Never attach real mail to an issue. What may come next is in
the [roadmap](ROADMAP.md).

## Licence

Copyright © 2026 [Waseem Anjum](https://fabwaseem.com/). Free software under the [GNU Affero General Public License, version 3](LICENSE)
only. The libraries and fonts in it keep [their own licences](THIRD-PARTY-NOTICES.md).
