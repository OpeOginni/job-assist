---
name: ja-browse-jobs
description: Search job sites such as LinkedIn and Indeed in the person's browser, read results pages the person saved, or read one posting, and write App files/browse-found.json.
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
3. For each named site, run at most four searches: the first two target roles, each with the
   first two locations. Go straight to the results address, sorted by newest, from the last week:
   - LinkedIn: `https://www.linkedin.com/jobs/search/?keywords=<role> in <location>&f_TPR=r604800`.
     The place goes inside the keywords ("Staff Nurse in Leeds", "Bookkeeper remote").
     The page's Location button shows where LinkedIn searched. When it shows a different place,
     record the site under `blocked` with that place and go on.
   - Indeed: `https://<country>.indeed.com/jobs?q=<role>&l=<location>&fromage=7&sort=date`, where
     `<country>` is the site for the location's country (`www` for the United States, `uk`, `ng`,
     `de`, `ca` and so on). For "Remote", use `l=Remote` on the site of the person's first
     named place.
   - Another site named in the task: use its own job search page the same way.
   For each saved search page, open its link exactly as given: that is the search, and the only
   one on that site. Its postings' `site` is the site named in the task.
4. Take one `browse_snapshot` of the results. Read the first page only. From the list, note each
   posting's title, company, location and address.
5. Keep a posting when its title is one of the target roles or other titles, or a close variant,
   at the person's seniority, and nothing in the title, company or location matches `avoid`. Drop
   any whose address is in `App files/known-jobs.json` or that you already kept from another
   search.
6. Open the kept postings one at a time, newest first, at most eight per site, and read each as
   described below.
7. A sign-in page, a CAPTCHA, an "unusual activity" notice or an empty page where results should
   be: stop using that site, add it to `blocked` with what the page said, and go on to the next
   site.

## Reading a posting

Open the posting's own page (LinkedIn: `https://www.linkedin.com/jobs/view/<id>/`; Indeed:
`https://<country>.indeed.com/viewjob?jk=<key>`; another site: the address its results link to)
and take a snapshot. A posting whose page is on another site than the one searched cannot be
opened: leave it out. When the description is cut
short behind "Show more" or "See more", click that once and snapshot again.

LinkedIn's results list shows each posting as a button with no address. Click the posting's own
button (the one that starts with its title or company; the "Dismiss" button beside it stays
unclicked). The posting then opens beside the list and the page address holds
`currentJobId=<id>`: that id gives the posting's address.

Copy:

- `title`, `company`, `location` as the page shows them;
- `description`: the full posting text, word for word, without the site's menus, similar jobs or
  adverts. A snapshot can leave long text out and say so ("text blocks are not shown"): take it
  again without `compact` and with a higher `maxItems` until the whole description is there. A
  posting is kept only with its description; one whose text will not load is left out;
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

`site` is `linkedin`, `indeed`, or the site the task named for a saved page. Both lists may be
empty. Done when every site and saved page in the task was read or recorded as blocked, and every
kept posting has its description.
