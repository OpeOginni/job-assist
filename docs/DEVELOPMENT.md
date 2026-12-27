# Developing J*b Assist

The app is Rust, with a [Rune](https://github.com/anomalyco/rune) UI. It starts a bundled OpenCode
server, whose skills write JSON files that the app reads.

## Build and run

You need [Rust](https://rustup.rs) 1.99 or newer (the version Rune pins), on a Mac, or on Windows
with Git Bash for the scripts.

```sh
scripts/fetch-sidecars.sh          # downloads the pinned OpenCode, Browse and (on a Mac) Deadbolt
cargo run -p job-search-assistant  # builds and opens the app
```

`fetch-sidecars.sh` downloads the helpers for Macs with Apple chips, Intel Macs and 64-bit Windows,
into `sidecars/<target>/`, where a debug build looks for them. Set `JSA_OPENCODE_BIN`,
`JSA_BROWSE_BIN` or `JSA_DEADBOLT_BIN` to use another copy.

The app keeps its data in your home folder. Set `JSA_DATA_DIR=/some/scratch/folder` to keep a test run
away from your own CV and jobs.

On Linux there are no helpers and no installer, but the code builds and the tests run, as in CI. The
window code needs these packages (Debian and Ubuntu names):

```sh
sudo apt-get install pkg-config libxkbcommon-dev libwayland-dev libudev-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libgl1-mesa-dev libfontconfig1-dev
```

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
| `site/` | The website, in Astro and Tailwind: `npm install`, then `npm run dev` in it. `npm run build` writes the static site to `site/dist`, and `npx wrangler deploy` serves it as a Cloudflare Worker (`wrangler.jsonc`). `shots.sh` redraws its screenshots into `site/public/img`. |

[DECISIONS.md](../DECISIONS.md) explains why it is built this way.

## Test

```sh
cargo test --workspace --locked
node --test tests/gate/gate.test.mjs
cargo clippy --workspace --all-targets --locked -- -D warnings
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
2. If any crate in `Cargo.lock` changed, regenerate the crate part of `THIRD_PARTY_NOTICES.md`, and
   commit it:

   ```sh
   cargo install cargo-about --locked --features cli   # once
   scripts/notices.sh
   ```

   It lists the crates the installers ship, from `about.toml` and `about.hbs`. When a crate's
   licence file changes, cargo-about warns that a clarification in `about.toml` no longer matches:
   read the new file and update the checksum. Edit the part above the marker line by hand when a
   helper, font, icon or other bundled file changes.
3. Check that the `apple-release` GitHub environment allows only `v*` tags. It needs
   `APPLE_P12` (base64 of the Developer ID Application certificate and private key),
   `APPLE_P12_PASSWORD`, `APPLE_API_KEY` (the App Store Connect team key in PEM format),
   `APPLE_KEY_ID` and `APPLE_ISSUER_ID`. Tag builds sign both Mac apps and disk images,
   submit the images to Apple and staple the tickets before publication.
4. Push a matching tag, such as `v0.5.0`.

The Build workflow then makes the installers for Windows, Apple chip Macs and Intel Macs, and publishes
them as a GitHub release with a `SHA256SUMS.txt` file of their checksums. To make one yourself, run
`packaging/macos/build-app.sh` or `packaging/windows/build-installer.ps1`.
