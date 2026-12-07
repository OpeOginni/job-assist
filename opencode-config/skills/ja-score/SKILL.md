---
name: ja-score
description: Score one job posting against the person's CV and profile, and write score.json.
---

# Score a job

The task names a job folder, `jobs/<id>/`. Write `jobs/<id>/score.json`, and
`jobs/<id>/Job posting.txt` when step 1 says so.

## Steps

1. Read `jobs/<id>/job.json`. When `description` is empty, fetch `url` and use the page text as the
   posting. When the page cannot be read or holds no job posting, write score.json with
   `"error"` set to one plain sentence saying so, and stop. When you fetched the page and
   `jobs/<id>/Job posting.txt` does not exist, write it for the person to keep: the title, the
   company, the location and the link on four lines, a blank line, then the posting's text word
   for word, without the site's menus.
2. **Posting only.** Before opening the CV, list the posting's real requirements, at most 12, and
   rank them. A posting has a few things it will reject on and many it would like:
   - `critical`: what an application is rejected without. A must-have the posting states in so
     many words, a required language, licence or work permit, the core skill in the job title.
     At most four.
   - `high`: central to the daily work and likely to be tested in interviews.
   - `meaningful`: a real requirement that would not decide the outcome alone. General qualities
     such as "analytical" or "good communicator" sit here at most.
   - `preferred`: a nice-to-have.
   Give each a `basis`: `stated` (the posting marks it required), `structural` (it sits under
   requirements, or repeats), or `inferred` (your own knowledge of such roles). `posting_quote`
   holds the posting's exact words for `stated` and `structural`, and is null for `inferred`.
   An `inferred` requirement is never `critical` or `high`.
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
6. Fill `gaps` with at most four questions the person could answer to change this score. A gap
   is a `critical` or `high` requirement that names something concrete (a tool, a method, a kind
   of work, a qualification) and is `missing` or thinly `partial`. Leave out what the CV already
   answers and general qualities. Each question has the form
   "Have you worked with X, or done anything close to it?", with X in the posting's words.
7. Set `logo_url` so the app can show the company's mark beside the job:
   - If the posting page includes a direct `https://` URL for the employer's logo image (for
     example in JSON-LD `hiringOrganization.logo`, a company logo `<img>`, or an
     `apple-touch-icon`), copy that exact URL.
   - Otherwise, if you know the employer's official website domain (such as `moniepoint.com`,
     `stripe.com`, `oxfam.org.uk`), set `logo_url` to
     `https://www.google.com/s2/favicons?domain=<domain>&sz=128`.
   - Set `logo_url` to `null` if you are not sure of the employer's domain. Never guess or invent
     a domain.

## score.json

```json
{
  "company": "Acme",
  "title": "Data Analyst",
  "location": "Berlin or remote",
  "logo_url": "https://www.google.com/s2/favicons?domain=acme.com&sz=128",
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
