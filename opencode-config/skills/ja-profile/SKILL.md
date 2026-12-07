---
name: ja-profile
description: Turn the text pulled from the person's CV file into clean lines, and suggest what jobs to look for.
---

# Read a new CV

The app pulled the text out of the person's CV file into `cv.raw.txt`. Text from a PDF or Word
file arrives with broken lines, columns run together and page furniture. Write two files.

## cv.tidy.txt

The person's CV as clean text, one item per line: the name, the contact line, each heading, each
job line (title, employer, dates), each bullet, each qualification. A blank line separates
sections.

This is a copy, word for word. Every word, number, date and name stays exactly as the file has it,
in the file's order, spelling mistakes included. The only changes are joining a sentence that was
split across lines, splitting items that were run together, and dropping bullet marks, page
numbers and repeated page headers. When the text is too garbled to tell what belongs together,
keep the lines as they are.

## profile.suggested.json

A starting point the person will edit. Take it from what the CV says:

```json
{
  "target_roles": ["Data Analyst", "Reporting Analyst"],
  "locations": ["Lagos"],
  "seniority": "junior"
}
```

- `target_roles`: at most three. The role the CV says the person is moving towards when it says
  one, else their most recent job title.
- `locations`: where the contact line says they live.
- `seniority`: `junior`, `mid` or `senior`, from the years of work the CV shows in the target
  kind of role.

When `cv.raw.txt` holds no CV, write `cv.tidy.txt` empty and `{"error": "one plain sentence"}` as
profile.suggested.json.

Done when both files are written and every word of `cv.tidy.txt` can be found in `cv.raw.txt`.
