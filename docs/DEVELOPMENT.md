# Developing J*b Assist

The app is Rust, with a [Rune](https://github.com/anomalyco/rune) UI. It starts a bundled OpenCode
server, whose skills write JSON files that the app reads.

## Build and run

You need stable [Rust](https://rustup.rs) on a Mac, or on Windows with Git Bash for the scripts.

```sh
scripts/fetch-sidecars.sh          # downloads the pinned OpenCode, Browse and (on a Mac) Deadbolt
cargo run -p job-search-assistant  # builds and opens the app
```

The app keeps its data in your home folder. Set `JSA_DATA_DIR=/some/scratch/folder` to keep a test run
away from your own CV and jobs.

## Where things are

| Path | What it holds |
| --- | --- |
| `app/` | The app. Screens are in `app/src/ui`, and [STYLE.md](../app/src/ui/STYLE.md) says how they should look. |
| `crates/feeds` | Reads employers' job boards and matches jobs to the search. |
| `crates/doc` | The shape of a written CV and cover letter, with the source of each line. |
| `crates/render` | Turns them into PDFs. |
| `crates/checks` | Checks that what they say comes from the person's own CV and answers. |
| `opencode-config/` | The assistant's skills and agents, and the plugin that stops it sending a form without approval. They are built into the app, so rebuild after a change. |
| `tests/gate` | Tests for that plugin, with local application forms that are safe to submit. |
| `packaging/` | Scripts that make the installers. |

[DECISIONS.md](../DECISIONS.md) explains why it is built this way.

## Test

```sh
cargo test --workspace
node --test tests/gate/gate.test.mjs
cargo clippy --workspace --all-targets
cargo fmt --all --check
```

Some tests are ignored by default because they use a real AI account, live job boards or your Chrome.
The comment above each one says how to run it.

## Look at one screen

A debug build can draw any screen to a picture without starting the assistant:

```sh
target/debug/job-search-assistant --list-scenes
target/debug/job-search-assistant --scene documents --theme dark --snap out.png --size 1000x700
```

## Release

1. Raise `version` in `Cargo.toml`.
2. Push a matching tag, such as `v0.4.0`.

The Build workflow then makes the installers for Windows, Apple chip Macs and Intel Macs, and publishes
them as a GitHub release. To make one yourself, run `packaging/macos/build-app.sh` or
`packaging/windows/build-installer.ps1`.
