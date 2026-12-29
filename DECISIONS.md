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

## 1a. Where jobs come from (last changed by the owner on 2026-12-23)

- **Four sources:** public applicant-system feeds (Greenhouse, Lever, Ashby, Workable,
  SmartRecruiters, Recruitee) for the employers the person follows; research on the web by a
  `finder` agent, with the engine's web search and the person's own Chrome; the results pages of job
  sites the person saved; and links pasted from anywhere.
- **LinkedIn, Indeed and Google search pages are never opened (2026-12-23).** LinkedIn's User
  Agreement (8.2), Indeed's terms (updated 2026-09-29) and Google's terms with its robots.txt all
  forbid automated searching. The gate plugin keeps the `finder` off every page on LinkedIn and
  on Indeed in every country (uk.indeed.com, indeed.co.uk, indeed.de) and off the `/search` page
  of any google.<tld>, and refuses any agent's web fetch of them (`neverOpened` in
  `submit-gate.js`). A mission that names one of them gets no site to open. Google searches use the
  web search tool instead.
- **Research first (2026-12-25).** Default and daily searches start two missions before saved
  pages. One finds organisations and teams doing the work and checks their vacancies. The other
  searches for openings by duties, specialist terms and local titles. Automatic feed support
  does not limit either search. Chat can pass general terms derived from the person's studies
  and experience. The finder has no access to the CV or answers.
- **Supplementary sources (2026-12-25).** The finder can use web search for LinkedIn and Indeed
  leads without a specific request, subject to the person's source restrictions. The browser
  rules above still apply.
- **Job board links (2026-12-23).** For a LinkedIn or Indeed lead, the assistant uses web search and
  looks for the same vacancy at the employer. A link found only on a job board stays in Jobs as
  "Needs checking". The person can paste its text, prepare documents and apply themselves, on any
  site.
- **Any job site, by its results page (2026-12-07).** Most work is advertised on sites the feeds do
  not reach (NHS Jobs, Reed, Jobberman, council and government sites). The person saves the link of
  a search results page on any site, and searches read it with its filters as they are. A page on
  LinkedIn, Indeed or Google cannot be saved, and one saved before is skipped.
- **Connecting Chrome is the only switch (2026-12-16).** There are no settings per site and no list
  of approved sites.
- **Browser search is read-only.** The `finder` may open pages, read them and click through results.
  It has no typing, filling, uploading or script tools. It reads a page's whole text with
  `page_text`, the plugin's own tool, only in the tabs it may see (added 2026-12-16): a snapshot
  leaves out text that is not in headings or paragraphs, so postings were dropped for having no
  description. It turns down cookie boxes and never accepts one.
- **Where the finder may go (2026-12-16 and 2026-12-18).** It opens a mission's own sites by
  address, and any other page only through a link on the page it shows or an address its own web
  search answered with. An address it puts together itself is refused, so a page that tries to talk
  it into something cannot send the person's details out in an address. It may follow links off the
  mission's sites, because postings are on employers' own pages, but it only reads, in tabs it
  opened.
- **A tab is checked again on every step (2026-12-24).** A looking session reads or acts in a tab
  only while its current address is a public https job page. This is checked on every read and
  click, so a link cannot carry a tab it opened to the person's mail, sign-in pages, cloud files,
  messages or payments; those hosts are on a fixed list (`PERSONAL` in the gate), and banks cannot
  all be listed. Each session's tab list shows only its own tabs.
- **The finder reads only what it needs (2026-12-24):** `profile.json`, `App files/known-jobs.json`
  and its own results file. Not the CV and not the person's answers, so nothing it meets on a page
  can talk it into sending them anywhere.
- **Logos (2026-12-24).** A logo the assistant names is fetched only from the job's own site or a
  known applicant-system logo store: https, no query, fragment or credentials, a short path, and
  every redirect held to the same rule. Hosts that resolve to this computer or the local network
  are never fetched. Anything else falls back to Google's favicon service for the employer's site.
- **A search is up to 5 missions, 3 at a time (2026-12-18).** `ja-chat` plans a search as missions:
  each a goal in words and the sites it starts from. The `finder` chooses how to carry each out,
  within about 40 pages; the addresses in `ja-browse-jobs` are tips. The app runs each mission in its
  own `finder` session, with its own tab and file (`browse-found-<n>.json`), 3 at once in the
  person's Chrome and never two on the same site, since sites show checks to a burst of searches. A
  search without missions runs one per site. Missions use the composer's model. Searches wait for
  each other.
- **It stops at the first wall.** A sign-in page, CAPTCHA or "unusual activity" notice ends the
  search on that site for the day and is shown to the person. Nothing tries to get around it.
- **Titles differ by employer and country.** The CV import also suggests the other titles
  employers use for each wanted role ("Registered Nurse" for "Staff Nurse"); postings are matched
  against all of them, and the person can edit the list.
- **What the person asks of a search in words goes to the finder as they meant it** (`instructions`):
  sites to leave out, pay, hours.
- **The finder's choice stands.** Its results are not filtered again by title and place in the
  Assistant's searches: "Social Media Manager" or a remote job listed as "United States" was lost
  that way. Each is checked against the CV anyway.
- **A search says what it did not do.** A site that was skipped, or read without anything new that
  fits, gets a line under the answer.
- **Applying to a job found there uses the same apply flow and submit gate** as any other form,
  whether "Apply" leads to the employer's site or stays on the job site.
- **Natural-language chat and flexible search (added 2026-12-07).** Alongside the buttons, the person
  can message the assistant like a normal chat (on the Assistant screen, or by typing a plain request
  into the Jobs bar), for example *"find the best 10 SQL jobs in London"* or *"look for remote
  product roles at Stripe or Monzo"*. The `ja-chat` skill turns the message into a structured action
  (`chat-action.json`), and the app runs the feeds, the browser search and the scoring itself, so
  every safety gate stays in place and no posting is made up.

- **The chat proposes applications, a press starts them (2026-12-27).** "Apply to these five" makes
  `ja-chat` list job ids. The app checks each one and shows the job, employer and destination with a
  button that says when forms will be sent automatically. Nothing starts from the assistant's words, and
  each job still asks for its own site to be confirmed. The list is never saved: the next message, another
  chat or a restart takes it away.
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

- **Earlier:**
  - 2026-12-07: the owner asked for LinkedIn and Indeed to be searched in the person's browser, which
    replaced the brief's "does not automate LinkedIn". Each site had a tick-box on the Profile
    screen, off at first.
  - 2026-12-16: people connected the extension, asked for Indeed and got nothing, so the tick-boxes
    went and Indeed was part of every search.
  - 2026-12-18: one recipe per site (fixed addresses, four searches, eight postings, the first
    results page) missed jobs found another way, such as US companies that hire people abroad, so
    searches became missions, for example one on a remote job board, one on Indeed, and one that
    found employers from Google. The daily run was one mission per usual site plus one for employers
    hiring for the profile's roles. On Google the finder used the ordinary results, not the Jobs tab,
    which is empty in some countries.
  - 2026-12-23: LinkedIn, Indeed and Google search pages were taken out of every search, as above.

## 2. Starting, talking to and stopping OpenCode

- **A pinned OpenCode (2.7.0) ships inside the app.** The app starts `opencode serve --stdio --port 0`
  with a random password and reads the server address from its first output line. No install step, and
  the version the skills were tested on is the version that runs.
- **Updating the pinned parts (last done 2026-12-23, OpenCode 2026-12-29).** Rune takes the commit OpenCode's own desktop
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
- **No agent gets Code Mode (`execute`), and the gate plugin brings its own `webfetch` (2026-12-29).**
  OpenCode 2.7 took its `webfetch` tool away in favour of `fetch()` in Code Mode. Code Mode's `file()` and
  `fetch()` never reach a plugin's hooks, so the gate could not check what is read, written or opened. The
  Assistant needs `webfetch` for a pasted job link when Chrome is not connected.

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
  with the job; each chat's is in that chat's file.
- **Search** reads the files: employer, role, posting, CV, letter and what was sent. It is how a
  person finds what they told an employer when a reply arrives.
- OpenCode's own files (sign-in, settings, logs) stay in the system's app-data folder, out of the way.
- `seen.json` lists every posting the app has ever added, so a deleted job is not found again.
- **Files only the app uses sit in `App files/`** (settings, `seen.json`, the CV import's
  working copies and what the agents hand back), so the top of the folder holds only what a person
  reads or edits. Files left at the top by older versions are moved there on start.

- **Each Assistant chat is a file in `chats/`, beside the job site logins and outside the data folder
  (2026-12-27).** Every agent but the finder may read the whole data folder, so a posting that talked one
  into something could have reached the old `chat.json`. The engine refuses files outside that folder,
  except when a folder above is a git repository, so the gate plugin checks every read too. The
  one old chat is moved there on start. Chats share `chat-action.json`, so another one can be opened only
  when no turn is running; work on applications does not matter.

## 4. PDF rendering and preview

- **Other PDFs** (a certificate someone adds) preview as pages through hayro, the PDF renderer Typst already
  brings, the first 10 pages at most. One that can't be drawn shows its text.
- **Darkline reads the text of PDFs people add** (their CV, a certificate), in place of `pdf-extract` since
  2026-12-28. The import may not change a word or its order, so what the reader gets wrong stays wrong in
  the CV. On 35 public CVs `pdf-extract` crashed on one, wrote Arabic backwards and broke 116 words; Darkline
  read them all and broke 27. It adds about 9 MB. It is used by the line, as its paragraphs mix a sidebar
  into the jobs. It is not on crates.io, so `Cargo.toml` pins a commit.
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

- **Review is the default.** Profile > Settings > Applications offers automatic submission for
  newly requested applications. Each still needs a confirmed destination. Switching back to review
  cancels pending automatic approvals. A submission already under way may still complete.
- **A plugin inside OpenCode enforces it, not a skill instruction.** It checks every browser action
  before it runs. Until the app has marked that application as approved, it blocks recognised submit
  controls, Enter in a field, "fill and submit" and accepting a dialog.
  The agent cannot mark approval itself: only the app holds the server password.
- **Limits of the gate:** a site can save answers or upload a file before submission. Labels and
  control types cannot describe every effect of a site's scripts. Browser actions stay in tabs on the
  application address's site (www.acme.com and acme.com are one site), so a form that moves to another
  site is handed to the person.
- **Sending in other languages (2026-12-24).** Send and apply words count in English, German,
  French, Spanish, Portuguese, Italian, Dutch, Polish, Swedish, Danish, Norwegian and Turkish, read
  in each label of a control on its own. The same languages are checked for "Next". Sign-in words
  are still English only.
- **Each session writes only its own files (2026-12-24).** A session writes only the files the app
  reads back for its kind (`WRITES` in the gate): the applier only `application.json`, the scorer
  only `score.json` and the posting. A session of no known kind writes nothing, so a new kind of
  session must be added there.
- **Ways around the gate are switched off for the applying agent**: running page scripts, shell
  commands, web requests and sub-agents are denied by permission rules.
- **When the person submits themselves**, the agent uses Browse's hand-off: the tab comes to the front
  and waits for their own click.
- **When submission is approved**, the gate allows one submission and refuses further typing.
- **Record of what was sent:** before submit, the field values read back from the page and a full-page
  screenshot are saved in `application.json`, with who submitted and when.
- **Interactive human checks and legal tick-boxes are handed to the person.** Passive verification
  can finish on its own.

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
  pick light or dark. A posting that cannot be opened can be pasted as text, and a failed start
  can be tried again from the app. `app/src/ui/STYLE.md` has the rules.
- **Chats are listed in the sidebar, under Assistant (2026-12-27),** one tight line each: the name and how
  long ago, as in T3 Code. Picked from five designs: a timeline by day, two lines with what came of each chat,
  an icon for each kind, and a section of its own with a search were the others. The plus at the end of
  Assistant's row starts a new one, and the list folds away. The latest ten show until all are asked for, with
  pinned ones first. Pin and delete show on a row while the pointer or the keyboard is on it; delete asks
  first. The open chat's name is in the bar over the conversation too.
- **The assistant names each chat (2026-12-27),** in two to four words, in the same file as its first answer
  (`title` in `chat-action.json`), so it costs no extra call. Until then, and for chats from before this,
  the first message is the name. A chat is named once, so it stays where the person remembers it.
- **Checks before a document shows as ready:** the claim check (every line cites a CV line, profile
  field or saved answer, and its numbers, names and dates appear in what it cites), then a second
  reading by the model in a fresh session, then the claim check again before the PDFs. The writer
  loads `ja-voice` with every write and fix, so there is no separate voice pass: on 2026-12-07 two
  runs each with and without it (GPT-6.1 Terra, low) gave the same checks and nothing left out, and
  the pass added 5 to 11 seconds to a one-minute run.
- **A line can be corrected by hand** (Edit text): the app's own checks run on it and the PDFs are
  made again, with no model run.
- **Out of scope:** unattended applications to jobs the person hasn't chosen, auto-update,
  code signing, interview prep, salary research, follow-up emails, more than one profile, Firefox,
  Workday job search and Windows on ARM (the installers are for Macs with Apple chips, Intel Macs
  and Windows x64).

## 10. Models and providers (built on 2026-12-07)

- **Four AI accounts, all through OpenCode's own `/api/integration` endpoints.** The app keeps no
  tokens or keys and runs no sign-in server of its own. They are listed once, in
  `opencode::PROVIDERS`:
  - ChatGPT (`openai`): sign in in the browser (`chatgpt-token-sharing`).
  - Claude (`claude-agent`, added 2026-12-17): OpenCode's Claude Agent runs the person's own Claude
    Code with its sign-in (method `claude-login`, `connect/external`). "Continue with Claude" finds
    Claude Code (PATH plus its installers' folders, since an app opened from the Finder or Start
    menu has a short PATH), opens its install page when it is missing, runs `claude auth login
    --claudeai` when `claude auth status` says it is signed out, then connects. The app checks that
    status when it opens (2026-12-27): on a computer signed in to Claude, setup offers "Use Claude" first,
    which takes one press and no browser. It is not connected unasked, as it uses the person's plan. OpenCode gets the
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
  than one. Every provider's list shows only the newest of each model, from OpenCode's own data
  (`/api/model`, 2026-12-24): two models are versions of one when they share a provider, OpenCode's
  `family` and the words of their ids beyond the family's own, so "-fast", "-pro", "mini" and
  Gemini's Neon and Argon stay apart. The newest has the latest `time.released`, and on the same day
  the higher version. Deprecated models are never shown. There is no "Recommended" mark: OpenCode's
  default is only the model it released last. Someone who has not picked yet starts on that default,
  or, when it is a special version such as "-healthcare" or "-fast", on the newest plain model of
  its family. OpenRouter lists
  hundreds of models, so the app offers two: `~deepseek/deepseek-flash-latest`, which OpenRouter moves
  to each new DeepSeek Flash release (V4.1 Flash today; a plain id like `deepseek/deepseek-v4-flash`
  stays on one dated release, and `~deepseek/deepseek-v4-flash-latest` was left behind on V4 Flash
  0731), and `~openai/gpt-terra-latest`, the newest GPT Terra (6.1 today), good and cheap. A saved
  pick that a newer version replaced moves to it; one with no newer version falls back to the
  default. The pick is kept
  in `settings.json` as `{"provider", "model"}`. An older file that holds only `model` is read as
  ChatGPT. `JSA_MODEL` takes `provider/id`, or a bare id for ChatGPT.
- **Reasoning variant.** `medium` (or `JSA_VARIANT`) is sent only when the model lists that
  variant: OpenCode fails a run on a model that does not offer it.
- **Marks.** ChatGPT and OpenCode (also for OpenCode Go) use their Simple Icons marks, in ink.
  OpenRouter uses the mark from openrouter.ai, in ink, and Claude its Simple Icons mark in its own
  colour. They name each service and are trademarks of their owners.
- **Several accounts per provider (added by the owner on 2026-12-18).** OpenCode keeps any number
  of sign-ins per provider (`/api/credential`) and runs on the active one; signing in or pasting a
  key again adds one and makes it active. Profile lists each account ("ChatGPT · Account 2"),
  marks the one in use, switches with "Use this one" (`/activate`), adds another ChatGPT account
  through the same browser sign-in, and removes an account that is not in use (re-signing in after
  an expiry also adds one). The model menu shows a provider's accounts as chips under its heading.
  The app reads only each account's provider and whether it is active, never its secret. The
  app's OpenCode keeps its own sign-ins, apart from any OpenCode the person uses: since OpenCode
  2.4.5 those live in its database, not `auth.json`, and ChatGPT's token sharing gives each app its
  own tokens, so copying another install's sign-in would sign one of them out. The engine offers no way to
  reuse one either (checked again 2026-12-27), so ChatGPT always takes one browser sign-in.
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
  opens its sign-in page, shows or copies a password on request, deletes one after asking, and adds
  one the person already has. On a host with both, the person's own login is used before one the
  assistant made.
- **Who gets which secret (2026-12-24).** Browse never receives OpenCode's password or the Deadbolt
  settings, and Deadbolt never receives OpenCode's password. A saved password still reaches Browse
  on the command line of one short `browse fill`, because Browse has no stdin or file input for
  `fill`.

## Build order

1. Window starts OpenCode, scores one pasted job URL, shows the result. Packaged for both systems.
2. Setup screen (sign-in, extension check, CV import) and Profile.
3. Job feeds and the Jobs list.
4. Tailored CV and letter with the claim check, voice pass and PDF preview.
5. Apply: fill, review, submit gate, record.
6. Applications tracker.
