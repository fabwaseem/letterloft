# Privacy

Letterloft has no account, no telemetry, no advertising and no crash reports. It makes no network calls.

## Where your data is

The folder is `%APPDATA%\com.letterloft.desktop`. It holds an index of each archive **with the text of its letters**, your stars, cases, notes and settings. It is **not encrypted**: whoever
can use your account can read it. On a shared computer, use the disk encryption of your system.

Your archives stay where they are. Taking an archive out of Letterloft deletes its index. A copy of an attachment made for opening is
deleted when the app starts again.

Set the environment variable `LETTERLOFT_DATA_DIR` to keep the data somewhere else.

## What leaves your computer

Only what you send yourself: files you save and share, and pages you print.

Letters are shown without contacting their senders. Pictures from the internet stay blocked, so nobody learns that you opened a letter. A
link opens in your browser only after you confirmed it, and then that website sees your visit.

Letterloft draws its window with the browser part of your system, WebView2 from Microsoft. That part belongs to the system and
follows the system's own privacy settings. The Windows installer downloads WebView2 from Microsoft if it is missing.
