# Decisions

Made on 2026-12-07 after reading Rune, Hex, OpenCode 2.4.5, Browse 0.3.1 and career-ops.
The app is named **J*b Assist** (filesystem paths, folders and installer filenames use `Jb Assist` / `JbAssist` because `*` is illegal in Windows paths).

## 1. What comes from career-ops

- **Adapt its prompts, write the code smaller.** career-ops skills lean on about 15,000 lines of Node
  and Playwright, which the person's machine will not have. The prompt text is the proven part.
- **Reused as prompt text (MIT, credited in THIRD_PARTY_NOTICES.md):** the two-pass requirements table
  and 1-5 bands for scoring, the "reword, never invent" tailoring rules, the cover-letter gap
  questions, the per-field form contract, the list of questions only the person may answer, and the
  per-ATS form quirks.
- **Rewritten in Rust instead of vendored:** job-feed scanning, the claim check, the tracker and PDF
  output. They must work with nothing installed, and Rust code is something the app can enforce.
- **Left out:** batch runs, interview and offer prep, outreach, salary research, web-search discovery,
  LaTeX and Canva output, the 23 market folders, analytics.
- **Difference:** career-ops never submits. This app can, behind the gate in decision 6.
- **Anti-AI-speak pass:** the owner's `unslop` skill is the base. Added from blader/humanizer (MIT) the
  "no fact dropped or changed" step, and from career-ops the split between CV rules and letter rules.
  CV bullets keep their fragments, date dashes and "Skills:" labels. The person's base CV and saved
  answers are the voice reference, and a word they already use is never banned.
- **Also borrowed:** Typst for PDF output, and career-ops's employer registry (CC BY 4.0) to turn a
  company name into its job feed.

## 1a. Where jobs come from (changed by the owner on 2026-12-07)

- **Three sources:** public applicant-system feeds (Greenhouse, Lever, Ashby, Workable,
  SmartRecruiters, Recruitee) for the employers the person follows, job sites searched through the
  person's own browser (LinkedIn and Indeed first), and pasted links from anywhere. The owner asked
  for LinkedIn and Indeed, which replaces the brief's earlier "does not automate LinkedIn".
- **Browser search is read-only.** A separate `finder` agent may open pages, read them and click
  through results. It has no typing, filling, uploading or script tools, and the gate plugin holds it
  to the sites it starts from and what they link to.
- **A search is up to 5 missions, 3 at a time (changed by the owner on 2026-12-18).** One recipe per
  site (fixed addresses, four searches, eight postings, the first results page) missed jobs that are
  found another way, such as US companies that hire people abroad, listed on their own careers pages.
  `ja-chat` now plans a search as missions: each a goal in words and the sites it starts from, for
  example one on a remote job board, one on Indeed, and one that finds fitting employers from Google
  or web search and reads their careers pages. The `finder` chooses how to carry each out, within
  about 40 pages; the addresses in `ja-browse-jobs` are tips. The app runs each mission in its own
  `finder` session, with its own tab and file (`browse-found-<n>.json`), 3 at once in the person's
  Chrome and never two on the same site, since Google and LinkedIn show checks to a burst of
  searches. A search without missions runs one per site, as before. The daily run is one mission per
  usual site plus one that looks for employers hiring for the profile's roles. Missions use the
  composer's model. Searches still wait for each other.
- **The finder has web search (added 2026-12-18)** and decides when to use it over Google in the
  browser. It may open the addresses its own web search answered with, as it may a link on a page.
  An address it puts together itself is still refused.
- **It stops at the first wall.** A sign-in page, CAPTCHA or "unusual activity" notice ends the
  search on that site for the day and is shown to the person. Nothing tries to get around it.
- **Any job site, by its results page (added 2026-12-07).** Most work is advertised on sites the
  feeds do not reach (NHS Jobs, Reed, Jobberman, council and government sites). The person can paste
  the link of a search results page on any site; it is read like LinkedIn and Indeed, with that
  link's host as the only site the browser may use for it.
- **Titles differ by employer and country.** The CV import also suggests the other titles
  employers use for each wanted role ("Registered Nurse" for "Staff Nurse"); postings are matched
  against all of them, and the person can edit the list.
- **Connecting Chrome is the only switch (changed by the owner on 2026-12-16).** Each site had a
  tick-box on the Profile screen, off at first; people connected the extension, asked for Indeed and
  got nothing. Indeed was then part of every search (until 2026-12-23, below). The person can name
  any other site, with no list of approved ones. A search page on LinkedIn, Indeed or Google cannot
  be saved as a site to watch, and one saved before is skipped.
- **Research first, and jobs at their source (changed by the owner on 2026-12-23).** LinkedIn's User
  Agreement (8.2), Indeed's terms (updated 2026-09-29) and Google's terms with its robots.txt all
  forbid automated searching. So a search with no site named, and the daily run, are now two research
  missions that start from the engine's web search: who hires for this work there, read on their own
  careers pages, and which jobs are open now, each read on the employer's site. Saved search pages
  are still read. The app also checks the public boards of every employer a mission comes across.
- **LinkedIn is never opened, by any route (2026-12-23).** The gate plugin refuses it even from a link
  or a search result. When the person asks for LinkedIn or pastes a link to it, what web search shows
  is a lead, and the same job is looked for on the employer's own site. If it is not there, the person
  pastes the posting's text. Nothing is done to make the browser look like a person: getting round
  LinkedIn's checks breaks its terms too and puts the person's account at more risk.
- **Indeed and Google are opened only when named (2026-12-23).** A search of Indeed shows a warning
  first. A job found on Indeed or LinkedIn is applied for on the employer's own site, because both
  forbid filling in their forms with an app; when it is not found there, the person applies themselves.
- **The finder may follow links off the named sites (changed 2026-12-16),** because postings found
  with Google are on employers' own pages. It still only reads, in tabs it opened. It opens the named
  sites by address and any other page only through a link that is on the page it shows (or, since
  2026-12-18, in its web search results), so a page that tries to talk it into something cannot send
  the person's details out in an address.
- **The finder reads a page's whole text with `page_text` (added 2026-12-16),** the plugin's own tool,
  only in the tabs it may see. A snapshot leaves out text that is not in headings or paragraphs, so
  postings were dropped for having no description. On Google it uses the ordinary results, not the Jobs
  tab, which is empty in some countries. It turns down cookie boxes and never accepts one.
- **What the person asks of a search in words goes to the finder as they meant it** (`instructions`):
  sites to leave out, pay, hours.
- **The finder's choice stands.** Its results are not filtered again by title and place in the
  Assistant's searches: "Social Media Manager" or a remote job listed as "United States" was lost
  that way. Each is checked against the CV anyway.
- **A search says what it did not do.** A site that was skipped, or read without anything new that
  fits, gets a line under the answer.
- **Applying to a job found there uses the same apply flow and submit gate** as any other form,
  whether "Apply" leads to the employer's site or stays on the job site.
- **Natural-language chat and flexible search (added 2026-12-07):** alongside the structured buttons,
  the person can message the assistant like a normal chat (on the Assistant screen, or by typing a
  plain request into the Jobs bar) — e.g. *"find the best 10 SQL jobs in London"* or *"look for
  remote product roles at Stripe or Monzo"*. The `ja-chat` skill turns the message into a structured
  action (`chat-action.json`), and the app runs the real ATS feeds, browser job sites, and
  scoring itself — keeping every safety gate intact and never inventing postings.

- **A question takes the composer's place (2026-12-23),** as in T3 Code: one part at a time, picked by a
  click or a number key or answered in their own words, and it can be skipped. Errors and the extension's
  steps sit under the newest message, where they are in sight. A stopped or failed turn has "Try again",
  and facts the assistant keeps show in a card that can take them out again. Files can be dropped on the
  chat, on the CV step and on Profile.
- **The Assistant can change the Profile lists (extended 2026-12-23).** Asked outright, it adds to or takes
  out of any list and the change shows under its reply with Undo. When it thinks of something itself, it
  suggests: a card whose entries the person ticks, with "Add" and "No thanks". Nothing changes before
  that, and what they turn down is not suggested again. A site must be a public https link. The agent
  writes only its request; the app checks it and makes the change (`app/src/profile.rs`).
- **The person can stop the chat and ask again (added 2026-12-16):** Stop, or sending a new message,
  ends the running turn with everything under it: the conversation, the browser search and the checks
  against the CV. The next turn starts once the old one has ended, because both use the same files.
  Jobs already found stay.
- **The assistant can read and make documents (added 2026-12-16):** the person attaches files in the
  chat or on Profile, and the assistant writes new ones (CSV, HTML, Markdown, text, JSON), all in
  `Documents/`. It has no shell: web pages it reads could talk it into running something. The app
  lists and opens only document types, never a program. A CV or letter still quotes only `cv.md` and
  `answers.json`, so a fact from a document is saved as an answer first, where the person sees it.

## 2. Starting, talking to and stopping OpenCode

- **A pinned OpenCode (2.6.7) ships inside the app.** The app starts `opencode serve --stdio --port 0`
  with a random password and reads the server address from its first output line. No install step, and
  the version the skills were tested on is the version that runs.
- **Updating the pinned parts (last done 2026-12-23).** Rune takes the commit OpenCode's own desktop
  app ships with, so it has been used in earnest. OpenCode, Browse and Deadbolt are pinned by version
  and hash in `scripts/fetch-sidecars.sh`; compare Browse's tool list before and after, because the
  submit gate refuses tools it does not know. Rust crates wait until a release is a week old.
  OpenCode moves its database forward on first start and cannot go back, so an older app version
  cannot open the data afterwards.
- **It stops by itself.** In `--stdio` mode the server exits when the app's pipe closes, so quitting or
  crashing leaves nothing running.
- **It is kept apart from any OpenCode the person already has.** The app sets its own config, data,
  state and cache folders, so it has its own sign-in and never reads or changes theirs.
- **The app talks to it over local HTTP**: create a session, send a prompt that names a skill, follow
  the event stream. A small hand-written client, as Hex does. No client crate exists.
- **Skills, agents and the submit-gate plugin are compiled into the app** and written to the app's
  OpenCode config folder on every launch, so an app update always brings matching skills.

## 3. Where data lives (changed by the owner on 2026-12-07)

- **The person's data is ordinary files in a folder they can see:** `Jb Assist` in their
  home folder, on macOS and Windows alike (existing `Job Search Assistant` folders are still read
  automatically). No database of our own. The home folder, not Documents,
  because Documents brings a permission prompt for unsigned apps on macOS, can be blocked by
  Windows' controlled folder access, and is often synced to a cloud drive.
- In it: `cv.txt` (their CV as they gave it), `cv.md` (the same with numbered lines, for the
  checks), `profile.json`, `answers.json`, and `jobs/`, one folder per job named after the employer
  and role, such as `jobs/Stripe-Data-Analyst-3f2a/`.
- A job folder holds `job.json` (posting, status, history), `Job posting.txt`, `score.json`,
  optional `logo.png` (cached employer logo from `logo_url` or the employer's domain),
  `cv.json` and `letter.json`, the PDFs named for the person (`Amara Okafor CV.pdf`,
  `Amara Okafor Cover Letter.pdf`, recorded in `documents.json`; older jobs keep `cv.pdf` and
  `letter.pdf`), and after applying `application.json`,
  `application.png` and `What was sent.txt` (every field and value, with the date).
- **The tracker is the `jobs` folder.** The app lists what is there. Deleting a folder by hand
  removes the job from the app.
- **Deleting an application removes everything about it:** the folder and the assistant's
  conversations for that job. OpenCode keeps conversations in its own small database (we cannot
  change that). Scoring, preparing and job-site conversations are deleted as soon as their task
  ends. The one conversation kept per job, the applying one, is recorded in `job.json` and deleted
  with the job; the chat's is in `chat.json`.
- **Search** reads the files: employer, role, posting, CV, letter and what was sent. It is how a
  person finds what they told an employer when a reply arrives.
- OpenCode's own files (sign-in, settings, logs) stay in the system's app-data folder, out of the way.
- `seen.json` lists every posting the app has ever added, so a deleted job is not found again.
- **Files only the app uses sit in `App files/`** (the chat, settings, `seen.json`, the CV import's
  working copies and what the agents hand back), so the top of the folder holds only what a person
  reads or edits. Files left at the top by older versions are moved there on start.

## 4. PDF rendering and preview

- **Other PDFs** (a certificate someone adds) preview as pages through hayro, the PDF renderer Typst already
  brings, the first 10 pages at most. One that can't be drawn shows its text.
- **Typst compiled into the app** turns the CV and letter data into a PDF, and the same compile gives
  page images. Rune shows the images, and "Open PDF" opens the file in the system viewer.
  Pure Rust, no browser engine, same output on Windows and macOS.
- **One single-column template with fonts embedded in the app**, so applicant systems can read the
  text and nothing depends on installed fonts.

## 5. First-run setup

- **One installer carries everything**: the app, OpenCode and the Browse helper.
- **Two steps on the first screen, each ticked off by the app itself:**
  1. "Continue with ChatGPT" opens the browser. The app starts the sign-in through OpenCode's local API
     and waits for it to finish. No terminal. The key accounts sit under a quieter "Use something else".
  2. "Add your CV": choose a PDF or Word file, or paste text. The assistant drafts the profile from it
     and asks about what is missing.
- **The browser extension is asked for where it is needed:** on Jobs and Assistant until Chrome was
  connected once, and when filling a form fails for want of it. "Connect Chrome" runs `browse
  install --agent none`, which opens the Chrome Web Store page and then pairs the extension: added
  from the store alone it never connects. Browse's relay runs only once a tool was called, so the
  app starts it before it asks `browse status` (changed 2026-12-16). It stops that relay when it
  quits, but leaves one that was already running: other agents may be using it.

## 6. Submitting

- **The person chooses for each application, on the review screen, after the form is filled.** The
  default is "I'll submit it myself". There is no standing "always submit" setting in this version,
  because one extra click per application costs little and a wrong default costs a lot.
- **A plugin inside OpenCode enforces it, not a skill instruction.** It checks every browser action
  before it runs. Until the app has marked that application as approved, it refuses anything that can
  send a form: a click on a submit control, Enter in a field, "fill and submit", accepting a dialog.
  The agent cannot mark approval itself: only the app holds the server password.
- **Limits of the gate:** a submit button labelled "Next" or "Continue" counts as moving through the
  form, so one that sends on the last step is let through; an "Apply" control outside any form is not
  counted as sending, because the same label starts an application. Browser actions stay in tabs on the
  application address's site (www.acme.com and acme.com are one site), so a form that moves to another
  site is handed to the person.
- **Ways around the gate are switched off for the applying agent**: running page scripts, shell
  commands, web requests and sub-agents are denied by permission rules.
- **When the person submits themselves**, the agent uses Browse's hand-off: the tab comes to the front
  and waits for their own click.
- **When they choose "Submit it for me"**, the app marks the application approved. From then on the
  gate lets the submit click through and refuses any further typing, so what goes out is what was
  reviewed.
- **Record of what was sent:** before submit, the field values read back from the page and a full-page
  screenshot are saved in `application.json`, with who submitted and when.
- **CAPTCHAs and legal tick-boxes are always handed to the person.**

## 7. Questions in the middle of a task

- **The agent uses OpenCode's built-in question tool.** The app receives it as an event, shows it as a
  card with the suggested answers and a free-text box, and posts the reply back. The task continues.
- **The app saves every answer itself** in `answers.json`. Skills read that file before asking, so a
  question is asked once, and a saved answer can be cited as the source of a claim.

## 8. Packaging

- **macOS:** a script builds the `.app` and a `.dmg`. **Windows:** an Inno Setup installer, per user,
  no admin rights, built in GitHub Actions. Both are Hex's approach.
- **No code signing in this version, because certificates cost money.** On macOS the person opens the
  app once through System Settings > Privacy & Security > Open Anyway. On Windows they click
  "More info > Run anyway" on the SmartScreen prompt. Windows PCs with Smart App Control on will
  refuse the installer until the app is signed.
- **No auto-update.** A new version is a new installer.

## 9. Screens in the first version, and what is out

- **Screens:** Setup (first run), Jobs (found and pasted, with scores, CV/letter preview, and apply),
  Assistant (plain-English chat to find jobs by keywords/location/role/company, check links, or talk
  through the search), Applications (status of each and search), Profile (CV, targets and saved
  answers, which can be changed or deleted). Questions
  appear as a card on whichever screen is open.
- **Made calmer for a public release (2026-12-23).** The people using this are not technical, so each
  screen says one thing once: a verdict in a word instead of a number, a bar and a chip; one box and
  one button on Jobs; one question a screen in Setup; Profile in tabs, not a second sidebar;
  "Needs you" first in Applications. The conversation scrolls under a fixed header. The person can
  pick light or dark. A posting that cannot be opened can be pasted as text, a failed start can be
  tried again from the app, and "New chat" asks before it deletes. `app/src/ui/STYLE.md` has the rules.
- **Checks before a document shows as ready:** the claim check (every line cites a CV line, profile
  field or saved answer, and its numbers, names and dates appear in what it cites), then a second
  reading by the model in a fresh session, then the claim check again before the PDFs. The writer
  loads `ja-voice` with every write and fix, so there is no separate voice pass: on 2026-12-07 two
  runs each with and without it (GPT-6.1 Terra, low) gave the same checks and nothing left out, and
  the pass added 5 to 11 seconds to a one-minute run.
- **A line can be corrected by hand** (Edit text): the app's own checks run on it and the PDFs are
  made again, with no model run.
- **Out of scope:** bulk applying, a standing auto-submit setting, auto-update,
  code signing, interview prep, salary research, follow-up emails, more than one profile, Firefox,
  Workday job search, Intel Macs and Windows on ARM (first builds are Apple silicon and Windows x64).

## 10. Models and providers (built on 2026-12-07)

- **Four AI accounts, all through OpenCode's own `/api/integration` endpoints.** The app keeps no
  tokens or keys and runs no sign-in server of its own. They are listed once, in
  `opencode::PROVIDERS`:
  - ChatGPT (`openai`): sign in in the browser (`chatgpt-token-sharing`).
  - Claude (`claude-agent`, added 2026-12-17): OpenCode's Claude Agent runs the person's own Claude
    Code with its sign-in (method `claude-login`, `connect/external`). "Continue with Claude" finds
    Claude Code (PATH plus its installers' folders, since an app opened from the Finder or Start
    menu has a short PATH), opens its install page when it is missing, runs `claude auth login
    --claudeai` when `claude auth status` says it is signed out, then connects. OpenCode gets the
    same folders on its PATH. Claude's models appear seconds after connecting or starting, so the
    app waits for them before showing the list, and offers only `opus`, `sonnet`, `haiku` and
    `fable`, which always mean the newest of each.
  - OpenRouter (`openrouter`): paste an API key.
  - OpenCode (`opencode` for Zen + `opencode-go` for Go): paste one OpenCode API key, which connects
    both Zen and Go in OpenCode. The field clears as soon as the key is sent and the key is never
    shown again. OpenCode does not check the key when it is saved; a bad key shows up as a failed run.
- **Where.** Setup step 1 ("Connect an AI account") ticks itself off once any account is
  connected. Profile has an "AI accounts" sheet to connect more later.
- **Models.** A model is a provider plus an id (`opencode::ModelRef`). The composer's model menu
  lists the enabled models of every connected provider, grouped by provider when there is more
  than one. Only ChatGPT's list is trimmed to the newest version of each model. OpenRouter lists
  hundreds of models, so the app offers two: `~deepseek/deepseek-flash-latest`, which OpenRouter moves
  to each new DeepSeek Flash release (V4.1 Flash today; a plain id like `deepseek/deepseek-v4-flash`
  stays on one dated release, and `~deepseek/deepseek-v4-flash-latest` was left behind on V4 Flash
  0731), and `~openai/gpt-terra-latest`, the newest GPT Terra (6.1 today), good and cheap. A saved pick that is no longer offered falls
  back to the default. The pick is kept
  in `settings.json` as `{"provider", "model"}`. An older file that holds only `model` is read as
  ChatGPT. `JSA_MODEL` takes `provider/id`, or a bare id for ChatGPT.
- **Reasoning variant.** `medium` (or `JSA_VARIANT`) is sent only when the model lists that
  variant: OpenCode fails a run on a model that does not offer it.
- **Marks.** ChatGPT, OpenCode (also for OpenCode Go) and OpenRouter use their Simple Icons
  marks, in ink.
- **Several accounts per provider (added by the owner on 2026-12-18).** OpenCode keeps any number
  of sign-ins per provider (`/api/credential`) and runs on the active one; signing in or pasting a
  key again adds one and makes it active. Profile lists each account ("ChatGPT · Account 2"),
  marks the one in use, switches with "Use this one" (`/activate`), adds another ChatGPT account
  through the same browser sign-in, and removes an account that is not in use (re-signing in after
  an expiry also adds one). The model menu shows a provider's accounts as chips under its heading.
  The app reads only each account's provider and whether it is active, never its secret. The
  app's OpenCode keeps its own sign-ins, apart from any OpenCode the person uses: since OpenCode
  2.4.5 those live in its database, not `auth.json`, and ChatGPT's token sharing gives each app its
  own tokens, so copying another install's sign-in would sign one of them out.
- **The model menu (changed 2026-12-18):** each provider's mark and name head its group, a search
  field and a "Recent" group (the last three picked, kept in `settings.json`) show from 8 models.
- **Not built:** removing the account in use (the person signs out of a provider entirely).

## 11. Job site logins (added 2026-12-13)

- **Why.** Workday, Taleo, iCIMS, SuccessFactors and many employers' own sites want an account before
  the form. Without one the agent could only hand the tab over, so applying stopped there.
- **Where they are kept: Deadbolt, the app's own vault.** [Deadbolt](https://github.com/anomalyco/deadbolt)
  (Anomaly, MIT, Rust) ships beside the app like OpenCode and Browse, pinned by hash. The app gives it
  its own store, settings and daemon (`DEADBOLT_HOME` and the XDG folders under the app's system
  folder, `deadbolt/`), so a Deadbolt the person installs is never read or changed, and the person
  needs no password manager of their own. One vault, `job-sites`. Deadbolt has no Windows build yet,
  so on Windows there are no saved logins and sign-in pages go to the person, as before.
- **Unlocking.** The app makes the store on first start with a random passphrase kept in
  `deadbolt/key`, readable only by the person's account, and unlocks it for 15 minutes whenever it
  needs a login. Deadbolt locks it again when idle or when the Mac sleeps. The 24-word recovery kit is
  not kept: the key file already opens the store. The key sits outside the data folder, where the
  agents' permissions cannot read. Protection at rest is therefore the account's file permissions and
  FileVault; moving the key to the Keychain waits for a signed app (an unsigned one gets a Keychain
  prompt after every update).
- **The agent never sees a password.** The submit gate plugin adds a `site_password` tool. Given a
  tab and a password field, it checks the field is a real password input on the application's site,
  takes the site from the page the field is on (never from the agent), reads the saved login for that
  exact host or its www twin, and types it through `browse fill` itself. A parent domain's login is
  never used on a subdomain: on a shared host such as myworkdayjobs.com that would hand one
  employer's password to another. Pages must be https (loopback excepted, for tests), and calls run
  one at a time so "password" and "confirm password" filled together make one login. With a
  `username` (the person's email) and no saved login it has Deadbolt make a password to the site's
  own rules, saves it, then fills it. A login the assistant makes is named "<company> · <host>", its
  address is the sign-in page, and its notes give the role, the date and the application's link,
  so the person can find it and sign in themselves later. Its answer names the host and username, never the
  password. The agent's own `fill` and `type` are refused on password fields, so every account's
  password is the one saved.
- **Signing in is not sending.** A submit button whose form has a password field and whose label is
  "Sign in", "Log in", "Sign up", "Create account" or "Register" may be clicked before approval.
  Anything labelled submit, send, apply and the like stays shut, and so does a form that also takes a
  file (a CV upload means it is an application). Limit: a site whose "Register" button also sends
  an application without a file field would get through; none of the common applicant systems does.
- **The person stays in charge.** Codes sent to their email or phone, CAPTCHAs, terms tick-boxes on
  account forms, and sites where their email already has an account are handed to them. Other
  sites' sign-ins (Google, LinkedIn, Microsoft) are theirs.
- **Seeing them.** Profile > "Job site logins" lists every login (company, site and username),
  opens its sign-in page, shows or copies a password on request, deletes one, and adds one the
  person already has. On a host with both, the person's own login is used before one the assistant
  made.

## Build order

1. Window starts OpenCode, scores one pasted job URL, shows the result. Packaged for both systems.
2. Setup screen (sign-in, extension check, CV import) and Profile.
3. Job feeds and the Jobs list.
4. Tailored CV and letter with the claim check, voice pass and PDF preview.
5. Apply: fill, review, submit gate, record.
6. Applications tracker.
