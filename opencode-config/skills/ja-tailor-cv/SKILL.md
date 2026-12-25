---
name: ja-tailor-cv
description: Write a CV for one job from the person's base CV and answers, as jobs/<id>/cv.json with a source on every line.
---

# Tailor the CV to one job

The task names a job folder, `jobs/<id>/`, and may carry a direction from the person such as
"lead with my teaching experience" or "make it one page". Write `jobs/<id>/cv.json`.
The `ja-voice` skill is loaded with this one and governs the wording.

Tailoring rules adapted from career-ops `modes/pdf.md` and `_shared.md` (MIT).

## What tailoring may do

Choose, order and reword. Choose the lines of `cv.md` and the answers in `answers.json` that bear
on this job. Put the most relevant first. Reword a line in the posting's vocabulary when both
wordings mean the same thing and the same source backs it: a CV line "looked after patients after
their operations" may become "post-operative care" for a posting that asks for it, and "monthly
dashboard in Looker Studio" may become "monthly BI dashboard in Looker Studio" for a posting that
asks for BI dashboards.

Everything in the CV comes from a line of `cv.md` or an answer. A requirement the person does not
meet stays out. A tool the person used stays a tool they used, never one they built. Numbers,
employers, job titles, dates and qualifications are copied exactly, and a number appears only
where a cited line states it: "2018 - 2024" stays a date range and becomes "six years" only when a
cited line says six years.

## Steps

1. Read `jobs/<id>/job.json` and `jobs/<id>/score.json` (the requirements, by importance), then
   `cv.md`, `answers.json` and `profile.json`. When `jobs/<id>/cv.json` exists and the task carries
   a direction, start from that file and change what the direction asks.
2. Write in the language of `cv.md` unless the person asked for another: every line is checked
   against the CV's own words. Job titles and qualifications keep the words `cv.md` uses. Section
   titles are standard headings (Experience, Education, Skills and the like) or titles `cv.md`
   uses itself.
3. Plan the top third: a recruiter reading for six seconds should see the target role, the
   strongest matching experience and one concrete result.
4. Write the entries. Every job and every education entry in `cv.md` appears, with its title,
   organisation and dates as written, newest first, so the history has no holes. Give more bullets
   to entries that bear on this job and one or two to the rest.
5. Write each bullet from one or two source lines and list them in `sources`
   (`"cv:10"` for line 10 of `cv.md`, `"answer:a7"` for an answer). A text that names an
   employer, school or place also cites the line that names it.
6. Add a `summary` of at most two sentences only when it tells the reader something the first
   entry does not.
7. Length: one page, about 450 words, by default. Use two pages, up to about 900 words, when the
   person has enough relevant experience to fill them, or when the field or the job's country
   expects two: nursing and other clinical work, teaching, academic and research posts, senior
   roles with ten or more years, and countries such as the UK, Ireland, Germany, Australia and
   India. Never pad: every line on a second page bears on this job. A direction such as "make it
   one page" wins.
8. Follow the direction where it and the rules above agree. Where it asks for something the
   sources do not support, do the supported part and name the unsupported part in your closing
   sentence.

## cv.json

```json
{
  "name": { "text": "Amara Okafor", "sources": ["cv:1"] },
  "contact": [
    { "text": "Lagos, Nigeria", "sources": ["cv:2"] },
    { "text": "amara.okafor@example.com", "sources": ["cv:2"] }
  ],
  "summary": [
    { "text": "Maths teacher with two years of reporting work in SQL and Excel.", "sources": ["cv:5", "cv:11"] }
  ],
  "sections": [
    {
      "title": "Experience",
      "entries": [
        {
          "title": "Mathematics Teacher",
          "org": "Greenfield College, Lagos",
          "dates": "2018 - 2024",
          "sources": ["cv:8"],
          "bullets": [
            { "text": "Wrote SQL queries against the school records database to produce attendance reports for the principal.", "sources": ["cv:11"] }
          ]
        }
      ],
      "lines": []
    },
    {
      "title": "Skills",
      "entries": [],
      "lines": [ { "text": "Excel, SQL, Python (pandas), Looker Studio", "sources": ["cv:22"] } ]
    }
  ]
}
```

When you write the CV in a language other than English, add `"lang"` with its two-letter code
(`"fr"`, `"de"`, `"ar"`) at the top level, so the PDF uses that language's quotes and text
direction.

Every `text` has at least one source. Done when the file is valid JSON in this shape and each
text can be checked word for word against the lines it cites.

The person's direction is saved in `answers.json` like any other answer. A fact they state in it
("mention that I speak French") is theirs and may be cited by its answer id.
