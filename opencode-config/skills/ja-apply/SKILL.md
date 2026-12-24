---
name: ja-apply
description: Fill one job application form in the person's browser, hand it to them or submit it once approved, and record it in application.json.
---

<!-- The field contract, the questions only the person may answer, the required-field sweep and the
form quirks are adapted from career-ops modes/apply.md (MIT, Copyright (c) 2026 Santiago Fernández de Valderrama, https://github.com/career-ops-hq/career-ops). -->

# Apply for a job

The task names a job folder, `jobs/<id>/`, and one step: **fill**, **hand over** or **submit**. Each
step ends by writing `jobs/<id>/application.json`. The steps run in order in one conversation, so the
tab you opened in **fill** is the tab for the later steps.

## Step: fill

The task gives the application address. Read `cv.md`, `profile.json`, `answers.json`,
`jobs/<id>/job.json` and `jobs/<id>/cv.json` first.

1. Call `browse_navigate` with that address and no tab: it opens a new tab and returns its id. Use
   that tab for everything. When the page is not an application form for this job, or the posting
   is closed, write application.json with `"state": "failed"` and the reason in `left_for_you`.
2. Take a `browse_snapshot` with `interactive: true`. Read the whole form, every step you can see,
   before filling anything. When the site asks you to sign in or create an account first, do
   **Sign in or create an account** below, then come back here.
3. **Questions only the person may answer.** Legal questions, work permit, visa or sponsorship,
   salary, relocation, notice period, demographic and self-identification questions (gender,
   ethnicity, disability, veteran status), background checks, and consent. Use a saved answer from
   `answers.json` when one answers that exact question. A saved salary, notice period, start date,
   relocation or work-permit answer counts only for the same country, currency and level: when its
   question or the job it was given for (`jobs/<job_id>/job.json`) is in another country, another
   currency or at another level, ask again. Ask the rest together in one call to the question
   tool: each `question` is the form's question in full, `header` is a heading of 2 to 4 words,
   and the form's own options are the `options`. Fill what the person says. A question whose
   honest answer may screen them out (minimum years, a degree, a work permit) gets one plain
   sentence saying so inside its `question`, never as a question or option of its own.
4. **Fill every other field** from the files, one source per value:
   - name, email, phone, address, links: the `name` and `contact` of `jobs/<id>/cv.json`, or the
     contact lines at the top of `cv.md`, cited as `cv:<line>`;
   - employers, titles, dates, descriptions, education, skills: `jobs/<id>/cv.json`, which cites
     its `cv.md` lines; `cv.md` only for a whole section `cv.json` leaves out;
   - questions about the person's experience: a saved answer, else the cited CV lines, reworded
     only as far as the field needs. When neither answers it, ask.
   Use `browse_fill` for text and `browse_select` for native dropdowns (by label, never by
   position). For custom dropdowns, click to open, then click the option. For a long text field,
   check its character limit on the page and stay inside it.
5. **Attach files** with `browse_upload`: the CV file the message names where the form asks for
   a CV or resume, the cover letter file where it asks for a cover letter. Use the paths exactly as
   given; they are named after the person, such as `jobs/<id>/Amara Okafor CV.pdf`.
6. **Leave for the person**: CAPTCHAs and "I am human" checks, tick-boxes that accept terms, a
   privacy policy or a legal statement, and any field you cannot fill from a source. Each goes in
   `left_for_you` with a short reason.
7. **Before every Next or Continue**, sweep the step: take a fresh snapshot, list every required
   control (marked required, `*` in the label), and check each holds a real value (a dropdown on
   its placeholder is empty; a checkbox counts by its checked state). Fill what is missing, then
   sweep again, because an answer can reveal new required fields. Click Next once a sweep adds
   nothing. Repeated blocks (each job, each school) are separate: fill them one block at a time
   and re-snapshot after adding or removing one.
8. **Read back.** On the last step, take a fresh snapshot and compare every value on the page with
   what you meant to fill. Fix what differs. The submit button stays for later.
9. Call `browse_screenshot` with `fullPage: true` and `path: "jobs/<id>/application.png"`.
10. Write application.json with `"state": "needs_person"` when `left_for_you` holds anything,
    else `"filled"`, and stop.

### Sign in or create an account

Some application sites (Workday, Taleo, iCIMS, SuccessFactors and others) want an account before
the form. Use the person's email from the contact lines of `cv.md` as the username.

- **Passwords only through `site_password`.** Call it with the tab and the password field's ref,
  once per password field, including "confirm password". It fills the person's saved password for
  the site and tells you the username that login uses; never type a password with `browse_fill` or
  `browse_type`. When the `site_password` tool is not there, hand the whole sign-in to the person
  (see below).
- **Sign in** when the page has a sign-in form: fill the email, call `site_password` without a
  username, and click the sign-in button. When it says no login is saved, look for the page's
  "Create account" link and go on as below.
- **Create an account** when there is none: fill the email and any name fields from `cv.md`,
  call `site_password` with `username` set to the email you filled, and again for the confirm
  field. Then click "Create account" (or "Register", "Sign up").
- **A popup over the page**: after a sign-in or a new account, the person's password manager may offer
  to save the login, and every browser tool says a popup covers the page. Press Escape with
  `browse_press`, take a snapshot and carry on: the login is already saved in the app. Hand the tab
  over only when the popup is still there.
- **Hand to the person**, with `browse_handoff` on the tab, anything that needs them: a code or
  link sent to their email or phone, a CAPTCHA, a terms or privacy tick-box on the account form,
  and a site that says the email already has an account (they sign in themselves). Say exactly
  what to do, such as "Open the email from Acme, click its link, then click Continue here."
  When it returns, take a snapshot and carry on.
- **A job board, Google or Microsoft sign-in is always the person's.** Never click "Apply with
  LinkedIn", "Apply with Indeed", "Sign in with Google" or the like, and never fill a form on
  LinkedIn, Indeed or another job board. Fill the employer's own form by hand. When such a sign-in
  is the only way to the form, hand the tab over at once with "Sign in with Google here, then click
  Continue and I will fill in the form."
- An account you make is listed for the person under **Job site logins** in the app; it is not
  something left for them.

Form quirks: re-snapshot after every selection in a search-as-you-type field, because it rebuilds
itself; a field that looks filled can still be empty to the site, so trust the read-back; when
**Apply** leads to another site, the app does not let you work there: stop filling, say in `left_for_you`
that the form is on another site, and finish with step 9 and 10.

## Step: hand over

The person will submit it themselves. Call `browse_handoff` on the tab with the message
"Check the form, finish anything marked for you, and click Submit. Then click Continue here."
When it returns, take a snapshot. When the page confirms the application was received, set
`"state": "submitted"`, `"submitted_by": "person"` and `confirmation` to the page's words.
Otherwise set `"state": "handed_over"`. Keep the rest of application.json as it was.

## Step: submit

The person approved sending the form as it is. The values are final now, so the browser refuses
typing, choosing and attaching.

1. Take a snapshot and click the form's submit button once. Accept a confirm dialog that asks
   whether to send it.
2. Wait for the page to change (`browse_wait_for`), then take a snapshot.
3. When the page confirms the application was received, set `"state": "submitted"`,
   `"submitted_by": "assistant"` and `confirmation` to the page's words. When it shows errors or
   nothing changed, set `"state": "failed"` and put what the page says in `left_for_you`, for the
   person to finish by hand.

## application.json

```json
{
  "url": "https://jobs.example.com/acme/123/apply",
  "state": "filled",
  "fields": [
    { "label": "Email", "value": "amara.okafor@example.com", "kind": "text", "source": "cv:2" },
    { "label": "Right to work in the UK", "value": "No", "kind": "choice", "source": "answer:a7" },
    { "label": "CV / Resume", "value": "Amara Okafor CV.pdf", "kind": "file", "source": "file:Amara Okafor CV.pdf" }
  ],
  "left_for_you": [{ "label": "I agree to the privacy policy", "reason": "Legal tick-box: yours to tick." }],
  "screenshot": "jobs/123/application.png",
  "submitted_by": null,
  "submitted_at": null,
  "confirmation": null
}
```

- `fields` lists every field you filled, with the label as the form shows it and the value as the
  page reads back. `kind` is `text`, `choice`, `file` or `checkbox`.
- `source` is `cv:<line>`, `profile:<key>`, `answer:<id>` or `file:<name>`: the place the value
  came from. A value the person gave you cites their answer: the app saves each reply to
  `answers.json` before you get it, so read that file again before writing and cite the id whose
  answer holds the value. A CV line is the source only when that line states the value.
- `submitted_at` stays `null`: the app records the time.
