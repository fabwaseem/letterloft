# Guide

Press **?** in the app for all shortcuts.

## Opening archives

Press **Ctrl+O**, or drop files or folders on the window. Letterloft reads PST and OST (Outlook), MBOX (Thunderbird, Google Takeout and
many others), EML and MSG.

You can read letters while the rest is still being indexed. If the app is closed in the middle, it goes on from the same place next time.
Several archives can be open together; searches cover all of them.

The files are only read, never changed. If you move one, the app asks where it went.

Anything that could not be read is listed under the problems of the archive, and you can save that list.

## Letters

The **shelf** at the top shows the years as stacks. Choose a year to see its months. The bright sheets are letters that match the search.

- **Up and Down** (or K and J) move, **Enter** goes into the letter, **S** stars it.
- **Ctrl+click** and **Shift+Down** choose several, **Ctrl+A** all that were found.
- **Ctrl+U** shows the source, the headers and the checksum.
- **Ctrl+K** finds any command, folder or person.

Pictures from the internet stay blocked. A link opens only after a window has shown you where it really leads.

## Searching

Type words, or say where to look:

| Write | To find |
| --- | --- |
| `"back wall"` | these words side by side |
| `from:samir` `to:nora` | people |
| `subject:lease` | words in the subject |
| `before:2012` `after:2010-05` `year:2009` | dates |
| `folder:sent` | a folder |
| `has:attachment` `has:pdf` `filename:invoice` | attachments |
| `larger:5mb` | big letters |
| `-invoice` | letters without this word |

Words inside PDF, Word, Excel, PowerPoint, OpenDocument, RTF and text files count too. A search can be saved with a name.

## Missing

A letter is listed here when somebody answered or quoted it, but no archive holds it.

- What can be recovered comes from quotes. It is marked as such, because it is not the letter itself.
- Months with far fewer letters than usual are hatched. That is only a hint.
- A letter that nobody ever answered leaves no trace, so it cannot be noticed.
- **Do the quotes say what the letters said?** compares quotes with the letters they quote. A difference is often harmless, such as
  a line shortened by hand.

When you add an archive that holds missing letters, the app tells you which ones it found.

## Attachments, People, Copies

**Attachments** shows all files with previews. **People** shows who wrote and when. **Copies** groups letters that exist more than once;
nothing is deleted, but extra copies can be hidden in lists and left out of exports.

## Export

Choose letters, or choose none to take everything in the list, and press **Ctrl+E**.

- **PDF:** one file or one for each letter.
- **EML:** one file for each letter, opens in nearly every mail program.
- **MBOX:** one file for all, for moving to another program.
- **CSV:** a table of the letters.

Letters from EML and MBOX files are copied exactly. Letters from PST, OST and MSG are not stored as mail text, so they are rebuilt, and the
app says so.

## Evidence

1. Make a case and add letters to it.
2. Let the app show which letters of the same conversations are not in the case yet.
3. Write notes, set the order and the text before the page numbers.
4. Write the package: the letters, a PDF with numbered pages, a table, the missing letters, checksums, the log and a report.

The checksums let anyone see later whether a file was changed after the package was written. They say nothing about what happened before.
The package is not a legal certification.

## Settings

Theme, size of letter text, paper size, whether attachments are read for the search, where the data is, and an export of your stars, cases
and saved searches as one JSON file.
