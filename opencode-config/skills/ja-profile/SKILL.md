---
name: ja-profile
description: Turn the text pulled from the person's CV file into clean lines, and suggest what jobs to look for.
---

# Read a new CV

The app pulled the text out of the person's CV file into `App files/cv.raw.txt`. Text from a PDF
or Word file arrives with broken lines, columns run together and page furniture. Write two files,
both in the `App files` folder.

The CV can be from any line of work and any country: nursing, teaching, driving, care, retail,
accounting, the civil service, trades, office work or tech.

## App files/cv.tidy.txt

The person's CV as clean text, one item per line: the name, the contact line, each heading, each
job line (title, employer, dates), each bullet, each qualification. A blank line separates
sections.

This is a copy, word for word. Every word, number, date and name stays exactly as the file has it,
in the file's order, spelling mistakes and capitals included: "EXPERIENCE" stays "EXPERIENCE", never
"Experience". The only changes are joining a sentence that was
split across lines, splitting items that were run together, and dropping bullet marks, page
numbers and repeated page headers. When the text is too garbled to tell what belongs together,
keep the lines as they are.

## App files/profile.suggested.json

A starting point the person will edit. Take it from what the CV says:

```json
{
  "target_roles": ["Staff Nurse"],
  "other_titles": ["Registered Nurse", "Ward Nurse", "RGN"],
  "locations": ["Leeds"],
  "seniority": "mid"
}
```

- `target_roles`: at most three. The role the CV says the person is moving towards when it says
  one, else their most recent relevant job. For a first job, use their studies, projects,
  placements and practical skills to suggest plausible entry roles in that field.
- `other_titles`: two to four other titles per target role, the ones employers in the person's
  country actually put on job adverts for the same work. A UK "Staff Nurse" is also advertised as
  "Registered Nurse" or "Band 5 Nurse"; a Nigerian "Secondary School Teacher" as "Mathematics
  Teacher" or "Subject Teacher"; an HGV driver as "Class 1 Driver" or "LGV Driver". Real titles
  only, at the same level. Include the specialism when employers put it in the title.
  Keep the person's name, school, dissertation title and other identifying details out of search terms.
- `locations`: the town or city the contact line says they live in, without the country.
- `seniority`: `junior` (starting out, trainee or a first job in this line of work), `mid`
  (some years of it) or `senior` (many years, or leading others in it), from the work the CV
  shows in the target kind of role.

When `App files/cv.raw.txt` holds no CV, write `App files/cv.tidy.txt` empty and
`{"error": "one plain sentence"}` as `App files/profile.suggested.json`.

Done when both files are written and every word of `App files/cv.tidy.txt` can be found in
`App files/cv.raw.txt`.
