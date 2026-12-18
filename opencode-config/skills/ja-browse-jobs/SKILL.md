---
name: ja-browse-jobs
description: Carry out one search mission (job sites, Google, web search, employers' careers pages), read a results page the person saved, or read one posting, and write what was found to the file the task names.
---

# Look for jobs

The task is one of these, and names the file to write in `App files/`:

- **A mission**: what to find, in words, and the sites to start from. For example "Find US companies
  that hire software engineers from abroad and read the roles on their careers pages. Start from
  google.com." Other missions of the same search may run beside yours, on other sites.
- **A saved search page**: the link of a results page the person saved on a job site. Open it exactly
  as given: that is the search, and the only one on that site.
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

- **Web search** (`websearch`): quick for finding employers, lists of companies, careers pages and
  postings. Its answer is material to read, like a page.
- **The browser**: open a start site by its address in one tab of your own (`browse_navigate`), and
  any other page through a link on the page you are on or an address from your web search results.
  An address you put together yourself is refused.

`linkedin.com` is opened only when it is one of your start sites: it can restrict the person's account.

Ways that work:

- **Job sites.** Go straight to the results address, newest first, then try other titles, other
  places, the next page, or a longer time when a week shows little:
  - Indeed: `https://<country>.indeed.com/jobs?q=<role>&l=<location>&fromage=7&sort=date`, where
    `<country>` is the site for the location's country (`www` for the United States, `uk`, `ng`,
    `de`, `ca` and so on). For "Remote", use `l=Remote` on the site of the person's first named
    place. A month is `fromage=30`.
  - LinkedIn: `https://www.linkedin.com/jobs/search/?keywords=<role>&location=<place>&f_TPR=r604800`.
    For "Remote", add `&f_WT=2` and use the person's country as the place. The page showing a country
    instead of "Remote" is right. A month is `f_TPR=r2592000`.
  - Any other site: its job search page with the search in the address. When you do not know the
    address, open its front page and follow its links to the job search.
- **Google.** Its ordinary results, `https://www.google.com/search?q=<words>` (the All tab, never the
  Jobs tab), searched the way a person would: `<role> jobs <location>`, `<role> careers <employer>`,
  `companies hiring <role> <location>`, or `site:boards.greenhouse.io <role> <location>` for
  employers' own job boards. Skip the adverts. Lists on other job sites (Glassdoor, SimplyHired,
  HiringCafe, Wellfound, remote job boards) count too. A result that will not load, or asks for a
  sign-in or a check, is passed over and not recorded.
- **Employers.** Find companies that fit the mission (lists and articles, directories of remote or
  visa-sponsoring employers, companies like the ones the person follows), then open each one's careers
  page and read the open roles there. Careers pages are often on Greenhouse, Lever, Ashby, Workable or
  Workday. A company with nothing that fits is left out.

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

## Reading a posting

Open the posting's own page and read it with `page_text`, which gives the page's whole text; a snapshot
gives the controls and leaves much of the text out (LinkedIn: `https://www.linkedin.com/jobs/view/<id>/`;
Indeed: `https://<country>.indeed.com/viewjob?jk=<key>`; another site: the address its results link
to). When the description is cut short behind "Show more" or "See more", click that once and
read it again.

Indeed and LinkedIn show each posting in the results as a button with no address. Click the posting's
own button (on Indeed "full details of <title>"; the "Save" and "Dismiss" buttons beside it stay
unclicked). The posting then opens beside the list, and the page address (`browse_tabs` shows it)
holds its id: `vjk=<key>` on Indeed, `currentJobId=<id>` on LinkedIn. That gives the posting's own
address.

A posting on another site than the one you started from is opened from the page that links to it:
click the link, or call `browse_navigate` with your tab and the link's exact address. To go back, open
the results address again.

Copy:

- `title`, `company`, `location` as the page shows them. When the page marks the job as remote
  anywhere, `location` says so too ("Remote, United States");
- `description`: the full posting text, word for word from `page_text`, without the site's menus, similar
  jobs or adverts. A posting is kept only with its description; one whose text will not load is left out;
- `url`: the posting's own address (the short form above on LinkedIn and Indeed), without
  tracking parameters;
- `logo_url` (optional): a direct `https://` URL for the company's logo if the posting page shows
  one, or `null`.

## The file

Write the file the task names, such as `App files/browse-found-1.json`:

```json
{
  "postings": [
    {
      "site": "linkedin",
      "url": "https://www.linkedin.com/jobs/view/4012345678/",
      "company": "Leeds Teaching Hospitals NHS Trust",
      "title": "Registered Nurse",
      "location": "Leeds, England, United Kingdom",
      "description": "The full posting text.",
      "logo_url": "https://media.licdn.com/dms/image/example/company-logo_200_200/0"
    }
  ],
  "blocked": [
    { "site": "indeed", "reason": "The page asked to verify you are human." },
    { "site": "jobs.nhs.uk", "reason": "The results page was empty." }
  ]
}
```

`site` is `linkedin`, `indeed`, or the host of the page the posting is on (`jobs.nhs.uk`,
`job-boards.greenhouse.io`). Both lists may be empty. Done when the mission has as many postings as it
wants or the ways worth trying are used up, and every kept posting has its description.
