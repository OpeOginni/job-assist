---
name: ja-browse-jobs
description: Search job sites such as LinkedIn and Indeed in the person's browser, or read one posting there, and write browse-found.json.
---

# Look for jobs on job sites

The task is one of two. Both end by writing `browse-found.json` in the data folder.

- **Search**: the task names the sites, for example "Look for jobs on LinkedIn and Indeed."
- **Read one posting**: the task gives one link. Open it, read it, and write it as the only
  posting. Skip to "Reading a posting".

## Search

1. Read `profile.json` (target roles, locations, seniority, avoid) and `known-jobs.json`, a list
   of posting addresses the app already has.
2. Open one tab with `browse_navigate` and use it for everything.
3. For each site, run at most four searches: the first two target roles, each with the first two
   locations. Go straight to the results address, sorted by newest, from the last week:
   - LinkedIn: `https://www.linkedin.com/jobs/search/?keywords=<role> in <location>&f_TPR=r604800`.
     The place goes inside the keywords ("Data Analyst in London", "Data Analyst remote").
     The page's Location button shows where LinkedIn searched. When it shows a different place,
     record the site under `blocked` with that place and go on.
   - Indeed: `https://<country>.indeed.com/jobs?q=<role>&l=<location>&fromage=7&sort=date`, where
     `<country>` is the site for the location's country (`www` for the United States, `uk`, `ng`,
     `de`, `ca` and so on). For "Remote", use `l=Remote` on the site of the person's first
     named place.
   - Another site named in the task: use its own job search page the same way.
4. Take one `browse_snapshot` of the results. Read the first page only. From the list, note each
   posting's title, company, location and address.
5. Keep a posting when its title is one of the target roles or a close variant at the person's
   seniority, and nothing in the title, company or location matches `avoid`. Drop any whose
   address is in `known-jobs.json` or that you already kept from another search.
6. Open the kept postings one at a time, newest first, at most eight per site, and read each as
   described below.
7. A sign-in page, a CAPTCHA, an "unusual activity" notice or an empty page where results should
   be: stop using that site, add it to `blocked` with what the page said, and go on to the next
   site.

## Reading a posting

Open the posting's own page (LinkedIn: `https://www.linkedin.com/jobs/view/<id>/`; Indeed:
`https://<country>.indeed.com/viewjob?jk=<key>`) and take a snapshot. When the description is cut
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
- `url`: the posting's own address in the short form above, without tracking parameters;
- `logo_url` (optional): a direct `https://` URL for the company's logo if the posting page shows
  one, or `null`.

## browse-found.json

```json
{
  "postings": [
    {
      "site": "linkedin",
      "url": "https://www.linkedin.com/jobs/view/4012345678/",
      "company": "Acme",
      "title": "Data Analyst",
      "location": "London, England, United Kingdom (Hybrid)",
      "description": "The full posting text.",
      "logo_url": "https://media.licdn.com/dms/image/example/company-logo_200_200/0"
    }
  ],
  "blocked": [
    { "site": "indeed", "reason": "The page asked to verify you are human." }
  ]
}
```

Both lists may be empty. Done when every site in the task was searched or recorded as blocked,
and every kept posting has its description.
