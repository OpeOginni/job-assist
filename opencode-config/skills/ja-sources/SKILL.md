---
name: ja-sources
description: Suggest employers whose job boards are worth watching for this person, as App files/sources.json.
---

# Suggest employers to watch

Write `App files/sources.json`. The app checks each name against its directory of public
job boards and shows the person the ones it can follow; they choose.

The app can only follow employers that post their jobs on Greenhouse, Lever, Ashby, Workable,
SmartRecruiters or Recruitee. Many startups, tech firms, agencies, charities and growing companies
do. Most public bodies, hospitals, schools, councils and large retailers use other systems, and the
app drops any name it cannot follow.

1. Read `profile.json` (roles and their other titles, locations, seniority, companies, avoid) and
   `cv.md`.
2. List up to 25 real employers that hire for the person's target roles in their locations, or
   remotely when the profile allows remote, and that you know post on one of those boards. Start
   with the companies the profile names, then add employers of the same kind. Leave out anything
   matching `avoid`.
3. For each, give the name as the company writes it and one short reason tied to the profile.

```json
{
  "employers": [
    { "name": "Monzo", "reason": "Hires data analysts in London and remotely in the UK." },
    { "name": "Cera Care", "reason": "Hires care coordinators and home carers across England." },
    { "name": "Gousto", "reason": "Hires warehouse and logistics team leads in the UK." }
  ]
}
```

Only name employers you are confident exist. When few employers in the person's line of work post
on those boards, a short list is the right answer, even an empty one. The list is a starting point
for the person, so a shorter list of good fits beats a long one.
