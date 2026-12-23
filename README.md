# J*b Assist

A desktop app that helps you look for work, whatever the job. Give it your CV once. It then:

- finds jobs at the employers and on the job sites you choose, or checks a job link you paste;
- tells you how well each job fits your CV, and why;
- writes a CV and cover letter for the job, and checks every line against your CV and your own
  answers, so nothing is made up;
- fills in the application form in your own Chrome, and sends it only when you say so.

It runs on an AI account you already have: a paid ChatGPT plan (Plus or Pro), a paid Claude plan
(Pro or Max, through the Claude Code app on the same computer), or an OpenCode or OpenRouter key.

## Install

Download the installer for your computer and follow [docs/INSTALL.md](docs/INSTALL.md). It shows
what to click on a Mac and on Windows.

## First steps

1. **Connect your AI account.** Click "Continue with ChatGPT" or "Continue with Claude", or open
   "Other AI accounts" to paste a key. Claude needs [Claude Code](https://code.claude.com/docs/en/setup)
   installed; the app signs it in for you if it is not.
2. **Add your CV.** Choose a PDF or Word file, or paste the text.
3. **Find jobs.** On the Jobs screen, paste a job link, or click "Find jobs for me". You can also ask
   the Assistant in plain words, such as "Find jobs near where I live".
4. **Prepare an application.** Pick a job and click "Prepare my application". Your CV and
   cover letter appear when they are ready. Click "Edit text" to correct a line yourself.
5. **Apply.** Have the form filled in, check it, then send it yourself or let the app send it.
   Applications shows where each one stands.

To search job sites (Indeed, Google or any other you name) or fill in forms, the app works in your
own Chrome. Jobs and Assistant show "Connect Chrome" until its extension is added.

In the Assistant you can also attach documents, such as a certificate or a spreadsheet, and ask for new
ones: a CSV of your jobs, a web page of your CV. "Stop" ends what it is doing so you can ask for
something else.

## Where your files are

Everything is in a folder called **Jb Assist** in your home folder, as ordinary files:

- `cv.txt` and `profile.json`: your CV and what you are looking for;
- `answers.json`: the answers you gave the assistant (also shown on the Profile screen, where you
  can change or delete them);
- `Documents/`: the other documents you added, and the ones the assistant made for you;
- `jobs/`: one folder per job, with the posting, the fit, your CV and cover letter as PDFs
  (named like `Amara Okafor CV.pdf`), and a record of what was sent.

Delete a job's folder and it is gone from the app. Profile > "Open my folder" opens it.

## Privacy

- Your files stay on your computer. There is no J*b Assist account or server.
- To do its work, the assistant sends your CV, profile, answers, the job posting and any
  document you ask it about to the AI account you connected (OpenAI, Anthropic, OpenCode or OpenRouter), under
  that account's terms.
- The Chrome extension works in your own browser, where you are signed in. Searching job sites
  only reads pages.
- Nothing is sent to an employer until you approve it. Legal tick-boxes and CAPTCHAs are always
  left for you.
- When an application site needs an account, the assistant makes one with your email and a new
  password, which it never sees. On a Mac the passwords are kept in a [Deadbolt](https://github.com/anomalyco/deadbolt)
  vault of the app's own, on your computer only; Profile > "Job site logins" shows them, and you can
  add a login you already have so the assistant can sign in with it.

## For developers

The app is Rust, with the [Rune](app/src/ui/STYLE.md) UI in `app/src/ui`. It starts a bundled
OpenCode server whose skills (`opencode-config/skills`) write JSON files the app reads. Design
decisions are in [DECISIONS.md](DECISIONS.md).

```sh
scripts/fetch-sidecars.sh          # downloads the pinned OpenCode, browser helper and (macOS) Deadbolt
cargo run -p job-search-assistant  # builds and opens the app
cargo test --workspace
node --test tests/gate/gate.test.mjs
cargo clippy --workspace --all-targets
```

`JSA_DATA_DIR=/some/scratch/folder` keeps all data out of your home folder. To look at a screen
without starting the assistant:

```sh
target/debug/job-search-assistant --list-scenes
target/debug/job-search-assistant --scene documents --snap out.png --size 1000x700
```

Installers are built by `packaging/macos/build-app.sh` and `packaging/windows/build-installer.ps1`.
To release, raise `version` in `Cargo.toml` and push a matching tag (`v0.2.0`): the Build
workflow makes the Windows, Apple chip Mac and Intel Mac (macOS 12 or later) installers and
publishes them as a GitHub release.
