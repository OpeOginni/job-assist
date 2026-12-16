---
name: ja-browse-jobs
description: Search any job site, or Google, in the person's browser, read results pages the person saved, or read one posting, and write App files/browse-found.json.
---

# Look for jobs on job sites

The task is one or more of these. All end by writing `App files/browse-found.json`.

- **Search**: the task names sites, for example "Look for jobs on LinkedIn and Indeed."
- **Saved search page**: the task gives the link of a results page the person saved on any job
  site, with its site, for example "Read the saved search page
  https://www.jobs.nhs.uk/candidate/search/results?keyword=nurse (site "jobs.nhs.uk")."
- **Read one posting**: the task gives one posting link. Open it, read it, and write it as the
  only posting. Skip to "Reading a posting".

The person may do any kind of work in any country: nursing, teaching, driving, care, retail,
accounting, the civil service, trades, office work or tech.

## Search

1. Read `profile.json` (target roles, `other_titles` (other names for the same roles),
   locations, seniority, avoid) and `App files/known-jobs.json`, a list of posting addresses the
   app already has.
2. Open one tab with `browse_navigate` and use it for everything.
3. For each named site, run at most four searches (eight on Google): two roles, each with up to two locations. When
   the task says what to search for this time, use its roles, places and level instead of the
   profile's. What "the person also asked" comes first, over every step here: a site they left out stays
   unopened, also as a Google result. Go straight to the results address, newest first:
   - Indeed: `https://<country>.indeed.com/jobs?q=<role>&l=<location>&fromage=7&sort=date`, where
     `<country>` is the site for the location's country (`www` for the United States, `uk`, `ng`,
     `de`, `ca` and so on). For "Remote", use `l=Remote` on the site of the person's first
     named place.
   - LinkedIn: `https://www.linkedin.com/jobs/search/?keywords=<role>&location=<place>&f_TPR=r604800`.
     For "Remote", add `&f_WT=2` and use the person's country as the place. The page showing a
     country instead of "Remote" is right.
   - Google: its ordinary results, `https://www.google.com/search?q=<words>` (the All tab, never the Jobs
     tab), the way a person would search: `<role> jobs <location>`, `<role> careers <employer>`,
     `companies hiring <role> <location>`, or `site:boards.greenhouse.io <role> <location>` for
     employers' own job boards. Vary them in this way. Skip the adverts. Open the
     results that are postings, an employer's careers page or lists of postings, and follow their links
     to postings that fit. While the task wants more, open the next result: lists on job sites (Glassdoor,
     SimplyHired, HiringCafe) count too, up to ten results in all. One that will not load, or asks for a
     sign-in or a check, is passed over and not recorded: the person did not ask for that site.
   - Any other site: its job search page with the search in the address. When you do not know the
     address, open the site's front page and follow its links to the job search, or search it with
     `https://www.google.com/search?q=site:<host> <role> <location>` when Google is named too.
   For each saved search page, open its link exactly as given: that is the search, and the only
   one on that site.
   A box about cookies or privacy over the page ("Before you continue to Google"): click "Reject all",
   or the choice that keeps only necessary cookies, and go on. Never accept them for the person. When
   there is no such choice, leave the box: the page behind it can usually be read all the same.
4. Take one `browse_snapshot` of the results. Read the first page only. From the list, note each
   posting's title, company, location and address.
5. Keep a posting when it is work of the kind asked for, in those words or others ("Social Media
   Manager" and "Brand Manager" fit a search for marketing manager), at about the person's level,
   in the asked place, with nothing matching `avoid`. Every kept posting is checked against the CV
   afterwards, so keep a close one. Drop any whose address is in `App files/known-jobs.json` or
   that you already kept from another search.
6. Open the kept postings one at a time, newest first, at most eight per site, and read each as
   described below. Stop everywhere once you have as many as the task wants.
7. Fewer than the task wants with a week's results: try once more over a month (`fromage=30`, `f_TPR=r2592000`).
8. A site that will not show results without the person (a sign-in page, a CAPTCHA, an "unusual
   activity" notice): stop using it, add it to `blocked` with what the page said, and go on to the
   next site. A search that shows other places or fewer jobs than hoped is not blocked.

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

A posting may be on another site than the one searched, such as an employer's careers page found
with Google. Open it from the page that links to it: click the link, or call `browse_navigate` with
your tab and the link's exact address. An address that is not on the page is refused. To go back,
open the results address again.

Copy:

- `title`, `company`, `location` as the page shows them. When the page marks the job as remote
  anywhere, `location` says so too ("Remote, United States");
- `description`: the full posting text, word for word from `page_text`, without the site's menus, similar
  jobs or adverts. A posting is kept only with its description; one whose text will not load is left out;
- `url`: the posting's own address (the short form above on LinkedIn and Indeed), without
  tracking parameters;
- `logo_url` (optional): a direct `https://` URL for the company's logo if the posting page shows
  one, or `null`.

## App files/browse-found.json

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

`site` is `linkedin`, `indeed`, or the host of the page the posting is on (`jobs.nhs.uk`). Both lists may be
empty. Done when every site and saved page in the task was read or recorded as blocked, and every
kept posting has its description.
