---
name: ja-sources
description: Suggest employers whose job boards are worth watching for this person, as sources.json.
---

# Suggest employers to watch

Write `sources.json` in the data folder. The app checks each name against its directory of public
job boards and shows the person the ones it can follow; they choose.

1. Read `profile.json` (roles, locations, seniority, companies, avoid) and `cv.md`.
2. List up to 25 real employers that hire for the person's target roles in their locations, or
   remotely when the profile allows remote. Start with the companies the profile names, then add
   employers of the same kind. Leave out anything matching `avoid`.
3. For each, give the name as the company writes it and one short reason tied to the profile.

```json
{
  "employers": [
    { "name": "Monzo", "reason": "Hires data analysts in London and remotely in the UK." }
  ]
}
```

Only name employers you are confident exist. The list is a starting point for the person, so a
shorter list of good fits beats a long one.
