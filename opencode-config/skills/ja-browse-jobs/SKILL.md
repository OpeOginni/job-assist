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
profile's. What "the person also asked" comes first, over everything here: a site they left out stays
unopened, also when a search result or a page links to it.

## How to look

You decide how to carry out the mission. Go where the jobs are likely to be, change course when a way
gives little, and stop once you have as many good postings as the task wants (10 when it does not
say). Open at most about 40 pages in all.

You have two tools for finding things:

- **Web search** (`websearch`): where to begin. Use it for employers, lists of companies, careers
  pages and postings. Its answer is material to read, like a page.
- **The browser**: to read what you found. Open an address from your web search results, or a start
  site by its address, in one tab of your own (`browse_navigate`), and any other page through a link
  on the page you are on. An address you put together yourself is refused.

The best postings are on employers' own sites: they are current, complete, and where the person
applies. Work towards those.

### Research, in this order

1. **Learn who hires for this work there.** Search several ways, not once:
   - lists: `<field> companies in <place>`, `largest <kind of employer> <place>`, `best places to work
     <field> <place>`;
   - the field's own directories: professional bodies' member lists, chambers of commerce, business
     parks, hospital groups, school or council lists, start-up and investor directories;
   - news: employers in the place that are opening, growing, funded or taking people on;
   - forums and communities where people in this work say who is hiring, such as a "who is hiring"
     thread, a trade's forum or a local community page;
   - employers like the ones the person follows.
   Aim for a list of 10 to 20 real employers, small ones as well as the known names.
2. **Go to each one's own careers page.** Search `<employer> careers` or open its site and follow
   "Careers", "Jobs" or "Work with us". Many are on Greenhouse, Lever, Ashby, Workable or Workday.
   Look through all the open roles there, not only the first page. When nothing fits, go to the next.
3. **Find open postings directly too.** Search `<role> <place> careers`, `<role> vacancy <place>`, the
   other names for the role, and `site:boards.greenhouse.io <role> <place>` or the same for
   `jobs.lever.co`, `jobs.ashbyhq.com` and `apply.workable.com`. Job boards for this kind of work or
   country count as well: public-sector, health, teaching, charity, trade and remote job boards.
4. **When you are short, widen** the role names, then the places around, then the time. Do not hand in
   two postings after one search.

A list, forum or news story is a lead: it can be old or wrong. Only what the employer's own page says
now counts as a job.

A job that a list or another job site shows is a lead too. Find the same job on the employer's own site
and keep that one. When it is not there, keep the job site's posting if you could read it in full.

### Sites with their own rules

- **LinkedIn is never opened**: it restricts people's accounts for it, and the app refuses its
  addresses. When web search shows a job from LinkedIn, use the title, employer and place it shows
  and find the job at its source.
- **Indeed and Google's own results pages** are opened only when they are one of your start sites.
  Indeed: `https://<country>.indeed.com/jobs?q=<role>&l=<location>&fromage=7&sort=date`, where
  `<country>` is the site for the location's country (`www` for the United States, `uk`, `ng`, `de`,
  `ca` and so on). For "Remote", use `l=Remote`. A month is `fromage=30`. Google:
  `https://www.google.com/search?q=<words>`, the All tab. Skip the adverts.
- **Any other start site**: its job search page with the search in the address. When you do not know
  the address, open its front page and follow its links to the job search.

A box about cookies or privacy over the page ("Before you continue to Google"): click "Reject all", or
the choice that keeps only necessary cookies, and go on. Never accept them for the person. When there
is no such choice, leave the box: the page behind it can usually be read all the same.

A site that will not show anything without the person (a sign-in page, a CAPTCHA, an "unusual
activity" notice): stop using it, add it to `blocked` with what the page said, and go on another way.
A search that shows other places or fewer jobs than hoped is not blocked.

## Which postings to keep

Keep a posting when it is work of the kind asked for, in those words or others ("Social Media
Manager" and "Brand Manager" fit a search for marketing manager), at about the person's level, in the
asked place, fits what the mission asks (such as "hires from abroad" or "sponsors visas", when the
posting or the employer's page says so), with nothing matching `avoid`. Every kept posting is checked
against the CV afterwards, so keep a close one. Leave out any whose address is in
`App files/known-jobs.json` or that you already kept. Read the newest first.

## Finding a job at its source

The task gives a job's title, employer and place, or only an address on a site you may not open. In
that case search the web for that address and the words in it to learn the title and employer.

Find the job on the employer's own site: search `<employer> careers <title>`, open the careers page,
and look through the open roles. Read the posting there and write it as the only posting, with the
employer's own address (or the one of the system it takes applications through) as `url`.

It must be the same job: the same employer, the same title or one that plainly means the same, and a
place that agrees. When you are not sure, or the job is not there, write no posting. The person
is better off with none than with the wrong job.

## Reading a posting

Open the posting's own page and read it with `page_text`, which gives the page's whole text; a snapshot
gives the controls and leaves much of the text out (on Indeed:
`https://<country>.indeed.com/viewjob?jk=<key>`; another site: the address its results link to). When the description is cut short behind "Show more" or "See more", click that once and
read it again.

Indeed shows each posting in the results as a button with no address. Click the posting's own button
("full details of <title>"; the "Save" and "Dismiss" buttons beside it stay unclicked). The posting
then opens beside the list, and the page address (`browse_tabs` shows it) holds its id, `vjk=<key>`.
That gives the posting's own address.

A posting on another site than the one you started from is opened from the page that links to it:
click the link, or call `browse_navigate` with your tab and the link's exact address. To go back, open
the results address again.

Copy:

- `title`, `company`, `location` as the page shows them. When the page marks the job as remote
  anywhere, `location` says so too ("Remote, United States");
- `description`: the full posting text, word for word from `page_text`, without the site's menus, similar
  jobs or adverts. A posting is kept only with its description; one whose text will not load is left out;
- `url`: the posting's own address (the short form above on Indeed), without
  tracking parameters;
- `logo_url` (optional): a direct `https://` URL for the company's logo if the posting page shows
  one, or `null`.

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
    { "site": "indeed", "reason": "The page asked to verify you are human." },
    { "site": "jobs.nhs.uk", "reason": "The results page was empty." }
  ]
}
```

`site` is `indeed`, or the host of the page the posting is on (`jobs.nhs.uk`,
`job-boards.greenhouse.io`). `employers` names every real employer you came across that hires for this
kind of work, by the name it goes by, also those with nothing open that fits: the app checks the job
boards it can read for each. Any list may be empty. Done when the mission has as many postings as it
wants or the ways worth trying are used up, and every kept posting has its description.

Then close every tab you opened (`browse_tabs` with `action: "close"` and the tab), so none are left in
the person's browser.
