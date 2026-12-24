# Safety

Letterloft opens files made by strangers. This page says what could go wrong, what is done about it and what was tested. It is a self-assessment. Nobody outside has reviewed it.

## What is protected

The person's mail, their computer, and the archive files themselves.

## Attacks and answers

| Attack | Answer | Tested |
|---|---|---|
| A letter loads a tracker or phones home | HTML is cleaned in Rust, then shown in a sandboxed frame without scripts and with its own policy that allows pictures only from inside the letter | Seven hostile letters against a local server that counts visits: none came (`e2e/run.mjs`) |
| A letter runs a script, sends a form or covers the window | Scripts, forms, event handlers, frames, fixed layers and `javascript:` links are removed. The frame has no script permission as a second wall. | Same test in the debug and release builds, plus unit tests of the cleaner |
| A link pretends to be another place | Links never open by themselves. A dialog shows the real address and names tricks. | e2e and unit tests |
| A damaged or made-up file crashes the app or fills the memory | Own readers with limits on depth, size and count; each letter is read behind a barrier; documents are read in a separate process with a time limit and a memory limit. Letters over 512 MB are cut. | About 62,000 damaged PST, MSG, winmail, mail, RTF, HTML and quote inputs without a crash (`tests/hostile.rs`) |
| An attachment is a program in disguise | Marked by name, double ending and content. Risky files are never opened from the app. | e2e and unit tests |
| A saved name escapes the folder, or overwrites a file | Names are made safe, every export goes into a new folder | Engine tests |
| The archive is changed | Files are opened for reading only | Checksums and dates before and after, on generated and published archives |
| Someone edits a case log later | Each line's checksum covers the line before, and the package shows if the chain is broken | Engine test |

## Network

None. A web address opens in your browser only after you click it and confirm. There is no telemetry and no update check.

## Known limits

- The index of an archive holds its text, unencrypted, in the user's own app folder. Remove the archive to delete it, and use disk encryption on a shared computer.
- A changed quote is a hint, not proof of intent. Checksums show that files did not change after they were recorded; they say nothing about before.
- "Open a copy" hands the file to the program your system uses for it.
- Letters encrypted with S/MIME or PGP are shown as encrypted, not decrypted.
- The installer is not signed, so Windows warns.
