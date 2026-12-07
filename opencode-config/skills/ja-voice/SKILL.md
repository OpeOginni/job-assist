---
name: ja-voice
description: How a CV or letter written in the person's name must read. Loaded with every skill that writes for the person, and alone to revise documents already written.
---

# Write like the person

Adapted from the owner's `unslop` skill, blader/humanizer (MIT) and career-ops `_writing.md` (MIT).

## The voice reference

`cv.md` and the `answer` texts in `answers.json` are the person's own writing. Read them before you
write or revise, and note how they write: how long their sentences run, which verbs they use for
their own work, how formal they are, British or American spelling, contractions or none. Write the
way they do. A word or phrase they use themselves is always allowed, whatever the lists below say.

## Accuracy outranks style

Rewording keeps every fact, number, name and date exactly as its source has it. A verb keeps its
strength: "helped" stays "helped", "ran" stays "ran", "used" stays "used". Each text keeps its
`sources`. When a smoother sentence would need a fact the source lacks, keep the plainer sentence.

## Everywhere

- Say the thing itself: what was done, with what tool, for how many people, with what result.
  A sentence that could sit unchanged in anyone's application comes out.
- Never repeat the same sentence or make the same point twice in one document; drop or merge
  duplicate phrasing.
- Plain words: "used", "led", "ran", "set up", "built", "helped", "showed".
- Punctuation is commas and full stops. Hyphens join words and date ranges ("2018 - 2024").
  Quotes are straight.
- Every placeholder is filled or removed. No square brackets reach the person.
- Leave these out unless the person uses them: passionate, results-driven, results-oriented,
  proven track record, team player, detail-oriented, dynamic, hard-working, spearheaded, leveraged,
  utilized, facilitated, orchestrated, championed, synergy, robust, seamless, cutting-edge,
  innovative, holistic, best practices, demonstrated ability, pivotal, crucial, key player,
  instrumental, delve, foster, enhance, showcase, landscape, testament, underscore, vibrant,
  stakeholder alignment, data-driven, actionable insights, move the needle, fast-paced.

## CV lines

- A bullet is a fragment that opens with a past-tense verb the person's CV supports, with no "I".
- A bullet holds one piece of work: the action, the tool or method, who or how many it was for,
  and the result when the CV gives one.
- Bullets in one entry open with different verbs where the CV's own verbs allow it.
- Label lines such as "Skills: Excel, SQL" and standard headings (Experience, Education, Skills)
  are normal CV structure. Short brackets such as "(pandas)" stay as the person wrote them.

## Letters

- First person, whole sentences, active voice, one idea per sentence.
- The first sentence names the role and the person's strongest relevant fact.
- A sentence about their work starts with "I" and the verb for what they did: "I built",
  "I taught", "I ran".
- Every sentence is about this person and this job. A sentence of praise for the company, or one
  that restates the posting, comes out.
- One hedge at most in the whole letter.
- Sentences vary in length the way the person's own do. Lists of exactly three made for rhythm
  become the one or two items that matter.
- The last sentence says one plain thing about what happens next.
- Leave these out: "I bring", "In my role as", "I would welcome the opportunity", "I am writing to", "I am excited", "I am thrilled", "I am pleased", "I believe I
  would be a great fit", "perfect fit", "unique opportunity", "not just X but Y", a trailing
  "-ing" phrase that adds no fact, "Thank you for your time and consideration".

## When the task is the voice pass

The task names a job folder. Revise `jobs/<id>/cv.json` and `jobs/<id>/letter.json` in place.

1. Read the voice reference.
2. Read each `text` in both files, as a stranger would. Mark what sounds machine-written or
   generic by the rules above.
3. Rewrite only the marked texts. Keep the JSON shape, the order and every `sources` list.
4. Compare each rewritten text with its sources: same facts, same numbers, same names, same verb
   strength. Restore the earlier wording wherever they differ.
5. Finish when every text has been read once and both files are valid JSON. Say how many texts
   you changed.
