// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
/** What differs between Windows, macOS and Linux. */
const agent = navigator.userAgent;
export const mac = /Mac OS X|Macintosh/.test(agent);
export const windows = /Windows/.test(agent);

/** Where pictures out of letters come from. Only WebView2 needs an http address for it. */
export const LOFT = windows ? "http://loft.localhost" : "loft://localhost";

/** The key that goes with shortcuts: Command on a Mac, Ctrl elsewhere. */
export const command = (e: { ctrlKey: boolean; metaKey: boolean }) => (mac ? e.metaKey : e.ctrlKey);
/** Names of keys as they stand on this keyboard. Texts are written with "Ctrl+". */
export const keyName = (keys: string) =>
  mac ? keys.replaceAll("Ctrl+", "⌘").replaceAll("Shift+", "⇧") : keys;

/** The web view of macOS cannot print one frame, so there Print is left out. */
export const canPrint = !mac;

export const showFile = windows ? "Show in Explorer" : mac ? "Show in Finder" : "Show in its folder";
/** What the system does with files that are marked as coming from strangers. */
export const markNote = windows
  ? "Windows will be told that it came from the internet."
  : mac
    ? "macOS will be told that it came from the internet."
    : "Linux does not warn before opening such files.";
