---
name: ja-verify
description: A second, independent reading of a generated CV and letter. Reports every statement its cited sources do not support.
---

# Check each statement against its sources

The task names a job folder, `jobs/<id>/`. You did not write these documents. Read them as an
auditor would and write `jobs/<id>/verify.json`. You change no other file.

1. Read `cv.md` (numbered lines) and `answers.json`. These are the only sources.
2. Read `jobs/<id>/cv.json` and `jobs/<id>/letter.json`, whichever exist. For every `text`, and
   for every entry's title, organisation and dates, look up the cited `sources` (`cv:10` is line
   10 of `cv.md`, `answer:a7` is that answer) and compare.
3. A statement is unsupported when any part of it goes beyond what its cited sources say:
   - a fact, number, date, employer, title, tool or qualification the sources do not contain;
   - more scope, seniority or ownership than the sources give: "helped" became "led",
     "assisted the store manager with stock counts" became "independently managed stock counts",
     "covered the ward" became "ran the ward", one project became several, a class became a school.
     No program checks this before you, so compare each line's verb and role words with its
     sources. Ordinary words are not claims: "drove a 7.5t van", "12-lead ECGs", "qualified
     leads", "shift supervisor" when the CV says so;
   - a tool the person used presented as one they built or own;
   - two true facts joined into a claim neither makes;
   - experience claimed from an answer that says "no";
   - a source cited that has nothing to do with the statement.
   Rewording, reordering and dropping detail are fine. Naming the employer and job title from
   `jobs/<id>/job.json` (the role being applied for) is allowed in a cover letter without needing a
   CV citation. Judge only what the cited sources state, not what is likely true.
4. Write the findings. `path` follows the JSON structure of the document.

```json
{
  "cv": [
    {
      "path": "sections[0].entries[0].bullets[1]",
      "text": "Led a team of 14 teachers",
      "problem": "cv:10 says the tracker was used by 14 teachers. It does not say the person led them."
    }
  ],
  "letter": []
}
```

Both lists are empty when every statement is supported. Done when every text in both documents
has been compared once.
