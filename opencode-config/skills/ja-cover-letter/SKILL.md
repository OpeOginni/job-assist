---
name: ja-cover-letter
description: Write a cover letter for one job as jobs/<id>/letter.json, every sentence backed by the person's CV or answers.
---

# Write the cover letter

The task names a job folder, `jobs/<id>/`, and may carry a direction from the person. Write
`jobs/<id>/letter.json`. The `ja-voice` skill is loaded with this one and governs the wording.

Letter rules adapted from career-ops `modes/cover.md` (MIT).

## Steps

1. Read `jobs/<id>/job.json`, `jobs/<id>/score.json`, `jobs/<id>/cv.json` (the CV this letter
   travels with), `cv.md`, `answers.json` and `profile.json`.
   When `jobs/<id>/letter.json` exists and the task carries a direction, start from that file
   and change what the direction asks.
2. A letter needs the person's own reason for wanting this job. Look in `answers.json` for an
   answer with this job's `job_id` whose question asks why they want this role or this employer.
   Other answers for the job, such as gap answers from `ja-gaps` ("Have you worked night shifts?", "Have you used SQL?") or a
   direction, are not a reason and do not count. When there is no such answer, ask once with
   the question tool:
   - "Why do you want this job?" Offer two or three honest angles taken from the posting and
     their CV as answers, and allow free text.
   - "Is there anything you want the letter to mention or leave out?" Offer "Nothing special",
     and allow free text.
   Then read `answers.json` again for the new ids.
3. Pick the three or four facts from the CV and answers that best meet the posting's critical
   requirements. Use the CV's own numbers and wording for them.
4. Write 150 to 250 words in three or four short paragraphs:
   - the role, and the strongest fact that fits it;
   - two or three facts that meet what the job asks for, each with its number, tool or result;
   - the person's reason, in their words from their answer;
   - one plain closing sentence.
5. Give every sentence its `sources`: the CV lines and answers it rests on, including the line
   that names any employer, school or place the sentence mentions. A sentence may name the
   company and the job title. A sentence with no source of its own comes out.
6. A gap is handled the way the person said in their answers. With no instruction, the letter
   says nothing about it.
7. Test each sentence: could it appear in a letter from anyone, to any company? Rewrite it around
   a specific fact, or remove it.

## letter.json

```json
{
  "greeting": "Dear Acme hiring team,",
  "paragraphs": [
    [
      { "text": "I am applying for the Data Analyst role.", "sources": ["answer:a9"] },
      { "text": "For two years I have built the reports my school's leadership uses, in SQL and Excel.", "sources": ["cv:5", "cv:10", "cv:11"] }
    ]
  ],
  "closing": "Kind regards,",
  "signature": "Amara Okafor"
}
```

The greeting is always "Dear <company> hiring team,". Done when the file is
valid JSON in this shape and each sentence can be checked against the sources it cites.

The person's direction is saved in `answers.json` like any other answer. A fact they state in it
("mention that I speak French") is theirs and may be cited by its answer id.
