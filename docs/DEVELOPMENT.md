# Development

You need a current stable Rust, Node 24 or newer and pnpm. On Windows also the Visual Studio C++ build tools.
macOS and Linux are not supported yet.

```sh
pnpm install
pnpm tauri dev
```

## Checks

```sh
pnpm typecheck
pnpm lint
pnpm test
node tools/headers.mjs
cd src-tauri
cargo clippy --all-targets -- -D warnings
cargo test
```

On Windows there are also tests that drive the real app:

```sh
cargo build --manifest-path src-tauri/Cargo.toml   # with pnpm dev running
pnpm e2e                                           # add --shots for pictures
node e2e/sizes.mjs                                 # five window sizes
pnpm tauri build && node e2e/release.mjs           # the release build
```

If a build takes too much of your computer, set `CARGO_BUILD_JOBS=1`.

## Test mail

Only invented mail may be in this repository. Never add a real letter, not even from an archive that is public.

- Tests write their own archives. `src-tauri/sample/sample.zip` is the invented bakery that also ships as the sample.
- To change the sample, run `node tools/sample.mjs` (it uses Microsoft Edge for a few PDF files), then
  `cargo run --example pack -- ../.fixtures/sample ../.fixtures/sample.pst sample/sample.zip` in `src-tauri`. Copy
  `.fixtures/sample-lost` to `src-tauri/tests/data/lost`.
- `cargo run --release --example big` writes archives of any size, and `--example measure` times them.

Some tests also use published test files if you put them in `.fixtures/published`, which git ignores. Without them those parts are
skipped, and the test says so.

| Folder | From |
| --- | --- |
| `libpst` | [java-libpst](https://github.com/rjohnsondev/java-libpst) |
| `pstx` | [pst-extractor](https://github.com/epfromer/pst-extractor) |
| `ms` | [outlook-pst-rs](https://github.com/microsoft/outlook-pst-rs) |
| `tika`, `poi` | [Apache Tika](https://github.com/apache/tika), [Apache POI](https://github.com/apache/poi) |

`outlook-pst`, Microsoft's own reader, checks ours in a test. It is not part of the app.

## Other tools

- `node tools/headers.mjs --fix` adds the licence lines to new files.
- `node tools/notices.mjs` writes the list of libraries again. Run it after changing a dependency.
- `LETTERLOFT_DATA_DIR` makes the app use another data folder.
