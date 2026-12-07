---
name: ja-score
description: Score one job posting against the person's CV and profile, and write score.json.
---

# Score a job

The task names a job folder, `jobs/<id>/`. Write `jobs/<id>/score.json`.

## Steps

1. Read `jobs/<id>/job.json`. When `description` is empty, fetch `url` and use the page text as the
   posting. When the page cannot be read or holds no job posting, write score.json with
   `"error"` set to one plain sentence saying so, and stop.
2. **Posting only.** Before opening the CV, list the posting's real requirements, at most 12, and
   give each an importance:
   - `critical`: an explicit must-have, the job title itself, a required language or work permit,
     or a duty repeated through the posting.
   - `high`: central to the role and likely to be tested in interviews.
   - `meaningful`: a real requirement that would not decide the outcome alone.
   - `preferred`: a nice-to-have.
   Give each a `basis`: `stated` (the posting marks it required; copy the exact words into
   `posting_quote`), `structural` (it sits under requirements, or repeats), or `inferred` (your own
   knowledge of such roles). An `inferred` requirement is never `critical` or `high`.
   Importance is fixed here and stays as it is once you read the CV.
3. **Then the person.** Read `cv.md`, `profile.json` and `answers.json`. For each requirement set
   `match` to `strong`, `partial` or `missing`. For `strong` and `partial`, copy the supporting CV
   line into `evidence` and put its line number in `cv_line` (or the answer id in `answer_id`).
   For `missing`, `evidence` says in a few words what is absent.
4. Check the posting against `profile.json`: target roles, locations, seniority, and each entry in
   `avoid`. List every conflict in `concerns`, in plain words.
5. Decide `score` from 1.0 to 5.0, one decimal, as one judgment:
   - how well the CV meets the critical and high requirements (this weighs most);
   - how well the role fits what the person is looking for;
   - concerns, which pull the score down.
   A missing critical requirement caps the score at 2.9. An unknown salary or missing detail leaves
   the score where it is. Bands: 4.5 and up is a strong match, 4.0 to 4.4 is worth applying,
   3.0 to 3.9 is a maybe, below 3.0 is a skip.
6. List in `gaps` the critical and high requirements marked `missing` or `partial` where the person
   might still have unlisted experience. Each gap is a short question in the form
   "Have you worked with X, or done anything close to it?". The app asks them later.

## score.json

```json
{
  "company": "Acme",
  "title": "Data Analyst",
  "location": "Berlin or remote",
  "score": 4.1,
  "summary": "Two plain sentences for the person: why this fits or does not.",
  "requirements": [
    {
      "requirement": "SQL for reporting",
      "importance": "critical",
      "basis": "stated",
      "posting_quote": "You must be fluent in SQL",
      "match": "strong",
      "evidence": "Built weekly sales reports in SQL for a team of 12",
      "cv_line": 14,
      "answer_id": null
    }
  ],
  "concerns": ["The role is on site in Munich and your profile says remote only."],
  "gaps": ["Have you worked with Tableau, or done anything close to it?"],
  "error": null
}
```

Write `summary`, `concerns` and `gaps` for the person, in short plain sentences, addressed as "you".
Salary, company size and anything else the posting leaves out stay out of the file.
