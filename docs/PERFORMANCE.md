# Speed

Only Windows was measured. The version was the one just before 0.1.0, with the same engine.

Measured on 24 December 2026 with the release build on Windows 11, Ryzen 7 9800X3D (8 cores), 62 GB of memory, on a drive shared with about twenty other builds. The processor was at 100% from other work all the time, so a quiet PC should do better and an old laptop worse. All letters were generated.

## Large archives

| | MBOX | PST |
|---|---|---|
| Letters | 1,000,000 | 100,000, some with attachments |
| Size | 2.9 GB | 7.1 GB |
| Ready to search | 189 s | 23 s |
| Search for a word | 88 to 117 ms, 254,063 found | 10 to 15 ms |
| Search for a sender | 25 to 28 ms | 3 ms |
| Finding all missing letters | 2.9 s, 1,335 found | 0.4 s, 135 found |
| Slowest of 200 letters opened across the archive | 32 ms | 20 ms |
| Most memory used by the engine | 475 MB | 378 MB |

In the MBOX, 2,021 letters were left out on purpose. A lost letter can only be noticed if somebody answered it, which is expected for about two in three. That fits the 1,335 found.

**A 24 GB MBOX** holding 80,000 letters with empty space between them was read in 21 s. This shows that positions far beyond 4 GB work. It is not a test of 24 GB of real mail. It also showed that one impossible 8 GB "letter" could fill 7.9 GB of memory. Letters over 512 MB are now cut and named as a problem; a test with a 2 GB one covers that. The 24 GB file was not measured again.

**Ended by force** after 45 s in the middle of the million, the next start went on from the 262,336th letter and finished with exactly 1,000,000.

## The window, with the million letters open

| Action | Goal | Measured |
|---|---|---|
| Start until the list is shown | 3 s | 2.2 s; 10.3 s the first time, before Windows had the 1.9 GB index in memory |
| Search until the new count is shown | 200 ms | 61 to 128 ms |
| Open a letter | 200 ms | 80 ms |
| Scrolling | 50 frames a second | 118, slowest frame 58 ms |
| Open Missing | 1 s | 0.3 s; 10.7 s the first time, for the same reason |
| Open People | 1 s | 34 ms |
| Tasks that block the window for over 50 ms | none | none |

## Start and rest, empty library

| | Goal | Measured |
|---|---|---|
| First content | 1.5 s | Eight starts over two builds: 454 to 2,806 ms, half of them under 1.4 s. On this overloaded PC the goal is missed about half the time |
| Memory at rest | 350 MB | 273 to 314 MB private (about 390 MB working set) in 7 processes, nearly all of it WebView2 |

## Measure again

```powershell
cargo run --release --manifest-path src-tauri/Cargo.toml --example big -- mbox big.mbox 1000000
cargo run --release --manifest-path src-tauri/Cargo.toml --example measure -- data big.mbox "some words"
node e2e/release.mjs
```
