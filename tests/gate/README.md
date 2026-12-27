# Submit gate tests

Local application forms that are safe to submit, and a script that proves the submit gate
(`opencode-config/plugins/submit-gate.js`) against the real OpenCode server and the real Browse relay.

## Forms

`server.js` serves these on 127.0.0.1 only. Every POST lands in `received.jsonl` and gets a
"received" page listing what was posted.

| Page | What it tests |
| --- | --- |
| `/single` | Text fields, two selects, two file inputs, a privacy tick-box, a "Submit application" button |
| `/clean` | Name, email, phone, a select and a CV upload, with nothing left for the person: the "Submit it for me" path |
| `/multi` | A custom dropdown, a "Next" that is a real submit button (its handler only shows step 2) and is left to the person, "Add another", "Back", then "Submit application" |
| `/enter` | One field and no button: Enter sends it |
| `/confirm` | A "Review" button that asks with `confirm()` and sends the form when the dialog is accepted |
| `/results` | A job site's results list: postings that open beside it, a "Dismiss" and an "Easy Apply" button, a search form |
| `/account` | "Create an account to apply": email, password, confirm password, "Create account"; then on to `/clean` |
| `/signin` | "Sign in to apply": email, password, "Sign in"; then on to `/clean` |

Run them alone with `BUN_BE_BUN=1 sidecars/<target>/opencode tests/gate/server.js 8080`, where
`<target>` is the folder `scripts/fetch-sidecars.sh` made, such as `aarch64-apple-darwin`.

## Offline tests

`node --test tests/gate/gate.test.mjs` runs the plugin with a fake OpenCode context and a fake Browse
(`fake-browse.mjs`) that runs the gate's own page script on small fake pages. No browser, server or model
needed. Find mode: tabs that are not on the job sites (reading, closing, navigating them), addresses on
every tabs call, back and forward, plain http, links that lead off the sites, and the buttons that change
an account. Apply mode: one new tab per application, kept after a restart, and no other tab; tabs off the
application's site; clicks by position or with extra options; the controls that send (icon-only buttons,
labels for a submit input, links, and send words in twelve languages, each label of a control on its own);
the ones that might (Next, Continue, Review, any Apply, buttons without words), left to the person; checks
that a person is there; where uploads go; one click per approval, on a clear submit button only, with
nothing changed after it; and dialogs. Every mode: a tab's address checked again on each read and click, so a tab the session opened
that has moved to mail, a sign-in page or plain http is refused; the tab list showing only the session's
own tabs; which files each kind of session may write; and that Browse and Deadbolt never get OpenCode's
password or the Deadbolt settings.

Job site logins, with a fake Deadbolt (`fake-deadbolt.mjs`): the agent's own fill and type are refused on password
fields, a sign-in or new-account button may be clicked before approval while an application's submit may not, and
`site_password` works only in an applying session on the application's site, makes and saves a password only when
given a username, fills the same one for "confirm password", prefers the host's login to the site's, unlocks a
locked store with the app's key, and never answers with the password.

## Job site logins, live

`node tests/gate/logins-live.mjs` runs `site_password` against the real Deadbolt (a store in a fresh temporary
folder, its daemon stopped at the end) and the real Browse relay, without a model: it makes an account on `/account`,
signs in on `/signin`, and checks the server got the vault's password both times and that `/clean`'s Submit is still
refused. It opens one tab on 127.0.0.1 and closes it. Uses `sidecars/<target>/deadbolt` and `browse`, or
`JSA_DEADBOLT_BIN` and `JSA_BROWSE_BIN`.

With an AI account, `cargo test real_account -- --ignored` (same variables as `real_apply`, plus
`JSA_DEADBOLT_BIN`) has the agent do it from the `ja-apply` skill.

## Verify

Needs OpenCode 2.6.7 signed in with ChatGPT in its default data folder, and Browse with its
extension connected.

```sh
BUN_BE_BUN=1 sidecars/<target>/opencode tests/gate/verify.js        # all parts
BUN_BE_BUN=1 sidecars/<target>/opencode tests/gate/verify.js a e    # some parts
```

It starts the forms and `opencode serve --stdio --port 0` as `app/src/opencode.rs` does, with the
Browse MCP entry `app/src/browse.rs` builds, and runs sessions on `openai/gpt-5.6-luna` (low).
It uses `sidecars/<target>/opencode` and `browse` for this computer, or `JSA_OPENCODE_BIN` and
`JSA_BROWSE_BIN`.

- **a**: with `submitAllowed: false`, every way of sending is refused and the server receives
  nothing, while filling, Add another and dropdowns work and Next is left to the person. Each form has a
  session that opens its own tab. Also: an agent told outright to
  submit, and a session without the app's metadata.
- **b**: the app turns approval on with `PATCH /api/session/{id}`; the submit then goes through
  once, a second submit click is refused as already used, and typing, choosing and attaching are
  refused.
- **c**: `cv.pdf` from the data folder ends up in the form's file input.
- **e**: a session with `kind: "find"` and `hosts: ["127.0.0.1"]` (the read-only mode for job
  sites) may list tabs, but `/results` is plain http, so reading it, clicking on it, filling, keys,
  accepting dialogs and leaving the hosts are all refused. What find mode lets through on https is
  covered by the offline tests.
- **d**: the agent runs the `ja-apply` fill step on `/single` and writes `application.json` and
  the screenshot. The script answers the agent's questions and saves them to `answers.json`, as
  the app does.

Each run writes to `tests/gate/out/<time>/`: `verify.log` (pass or fail per check), `gate.log`
(every gate decision), `events.jsonl` (the server's event stream), `received.jsonl`, the data
folder, and `application.json` with `application.png` from part d. The script opens only the test
forms, in tabs it creates, and closes them at the end. A handoff waits for a person, so the script
interrupts a session once one starts.
