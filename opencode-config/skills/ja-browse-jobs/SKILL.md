---
name: ja-browse-jobs
description: Carry out one search mission (employers' own sites, web search, job boards), read a results page the person saved, find one job at its source, or read one posting, and write what was found to the file the task names.
---

# Look for jobs

The task is one of these, and names the file to write in `App files/`:

- **A mission**: what to find, in words, and where to start: web search, or the sites it names. For
  example "Research the employers in Leeds that hire nurses, then read the jobs on their own careers
  pages. Start from web search." Other missions of the same search may run beside yours.
- **A saved search page**: the link of a results page the person saved on a job site. Open it exactly
  as given: that is the search, and the only one on that site.
- **Find at the source**: one job, known from somewhere else. See "Finding a job at its source".
- **One posting**: open it, read it, and write it as the only posting. Skip to "Reading a posting".

The person may do any kind of work in any country: nursing, teaching, driving, care, retail,
accounting, the civil service, trades, office work or tech.

## Before you start

Read `profile.json` (target roles, `other_titles` (other names for the same roles), locations,
seniority, avoid) and `App files/known-jobs.json`, the addresses of postings the app already has.
When the task says what to search for this time, use its roles, places and level instead of the
profile's. Respect their limits throughout. Exclude any site they ruled out as a source of leads
as well as a place to browse.

## How to look

You decide how to carry out the mission. Go where the jobs are likely to be, change course when a way
gives little, and stop once you have as many good postings as the task wants (10 when it does not
say). Open at most about 40 pages in all.

You have two tools for finding things:

- **Web search** (`websearch`): find teams, directories, careers pages and postings. Its answer
  is material to read, like a page.
- **The browser**: to read what you found. Open an address from your web search results, or a start
  site by its address, in one tab of your own (`browse_navigate`), and any other page through a link
  on the page you are on. An address you put together yourself is refused.

### Research for this mission

Use the requested work, level and specialist terms to identify who needs these skills and what
they call the work locally. Follow the route in your brief. For a named site or saved page,
start there and stay within the requested scope.

- **Who hires:** Find teams doing this work, including smaller organisations. For research, follow
  recent grant awards and project pages to university schools, departments, labs, institutes or
  hospital research units. Check the team's "Join us" page and the institution's central vacancies.
  For teaching, try school directories and academy trusts. For trades, look up accredited
  contractors and local projects. Choose the equivalent sources for this field and country.
  Check promising employers even when the app can't follow them automatically.
- **Open vacancies:** Search original postings by method, duty or subject as well as job title.
  For example, search for "EEG" and "research assistant" in the requested place, then check
  whether a "research technician" job involves the same work. Try professional societies,
  specialist boards such as EURAXESS for research, and hiring portals used in that field.
  Use the terms you learn from relevant postings in the next search.

If coverage is thin, try another type of organisation or a different source. Supplement direct
searches with general boards, including LinkedIn and Indeed via `websearch`, unless excluded.
Keep the person's location, level and other requirements intact even if that means fewer results.

Check that applications are open. A grant, directory entry or news story is a lead only.
Prefer the employer's posting. Keep a board's full listing when that's the only copy you can read.

### Sites with their own rules

- Use `websearch` for Google search requests and LinkedIn or Indeed leads. Keep those sites'
  search pages and both boards closed in Chrome. Match the exact vacancy at its source using
  the employer, title, place and any reference number. Skip closed jobs and conflicting matches.
  In a search mission, if only the board lists it, keep the exact job link, employer, title and
  location from the result with an empty `description`. The person can supply the text.
  Never invent a link or use a results page as a posting.
- **Any other start site**: its job search page with the search in the address. When you do not know
  the address, open its front page and follow its links to the job search.

A box about cookies or privacy over the page ("Before you continue to Google"): click "Reject all", or
the choice that keeps only necessary cookies, and go on. Never accept them for the person. When there
is no such choice, leave the box: the page behind it can usually be read all the same.

A site that will not show anything without the person (a sign-in page, a CAPTCHA, an "unusual
activity" notice): stop using it, add it to `blocked` with what the page said, and go on another way.
A search that shows other places or fewer jobs than hoped is not blocked.

## Which postings to keep

Read the newest first. Keep jobs whose main duties match the requested work, even under another
title. Check level, location and `avoid`. For requirements such as visa sponsorship, look for
explicit confirmation in the posting or on the employer's site. Leave out any address already
in `App files/known-jobs.json` or in your results.

## Finding a job at its source

The task gives a job's title, employer and place, or only an address on a site you may not open. In
that case search the web for that address and the words in it to learn the title and employer.
For a link, include a top-level `original` object alongside `postings` with `company`, `title`
and `location` taken from the original listing's search result. Leave out `original` if this
evidence is missing. Never copy those details from a candidate match.

Find the job on the employer's own site: search `<employer> careers <title>`, open the careers page,
and look through the open roles. Read the posting there and write it as the only posting, with the
employer's own address (or the one of the system it takes applications through) as `url`.

Check the employer, title, seniority, location, duties and any requisition number against the original.
Confirm the employer links to the hiring site. If several roles could match, details conflict,
or the original can't be identified, return no posting. Never substitute a similar job.

## Reading a posting

Read the posting with `page_text`. Expand "Show more" or "See more" first if necessary.

A posting on another site than the one you started from is opened from the page that links to it:
click the link, or call `browse_navigate` with your tab and the link's exact address. To go back, open
the results address again.

Copy:

- `title`, `company`, `location` as the page shows them. When the page marks the job as remote
  anywhere, `location` says so too ("Remote, United States");
- `description`: the full posting text, word for word from `page_text`, without the site's menus, similar
  jobs or adverts. Leave out incomplete descriptions except for the board links described above;
- `url`: the posting's own address without tracking parameters;
- `logo_url` (optional): a direct `https://` address of the company's logo image if the posting
  page shows one, on the posting's site or the employer's own site, with nothing after a `?`, or
  `null`.

## The file

Write the file the task names, such as `App files/browse-found-1.json`:

```json
{
  "postings": [
    {
      "site": "careers.leedsth.example",
      "url": "https://careers.leedsth.example/jobs/registered-nurse-4012",
      "company": "Leeds Teaching Hospitals NHS Trust",
      "title": "Registered Nurse",
      "location": "Leeds, England, United Kingdom",
      "description": "The full posting text.",
      "logo_url": "https://careers.leedsth.example/logo.png"
    }
  ],
  "employers": ["Leeds Teaching Hospitals NHS Trust", "Spire Healthcare", "Nuffield Health"],
  "blocked": [
    { "site": "jobs.example.org", "reason": "The page asked to sign in." }
  ]
}
```

`site` is the host of the page the posting is on (`jobs.nhs.uk`,
`job-boards.greenhouse.io`). `employers` names every real employer you came across that hires for this
kind of work, by the name it goes by, also those with nothing open that fits: the app checks the job
boards it can read for each. Any list may be empty. Done when the mission has as many postings as it
wants or the ways worth trying are used up.

Then close every tab you opened (`browse_tabs` with `action: "close"` and the tab), so none are left in
the person's browser.
