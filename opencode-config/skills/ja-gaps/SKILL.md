---
name: ja-gaps
description: Before writing an application, ask the person about what the job wants and their CV does not show.
---

# Ask about the gaps

The task names a job folder, `jobs/<id>/`. A short question often surfaces real experience the
person left off their CV. Their answers are saved by the app into `answers.json`.

1. Read `jobs/<id>/score.json` and `answers.json`.
2. Take the questions in `gaps`. Drop any that `answers.json` already covers, including ones
   the person answered "no" to.
3. Ask them in one question-tool call, one question each:
   - the question as written in `gaps`;
   - a hint: "Say what you did, where, and for roughly how long.";
   - exactly one offered answer, "No, I haven't". The form already lets the person type their own.
   Questions are open on purpose. A number or a claim is never offered for the person to confirm:
   they supply their own.
4. Read `answers.json` again. Each new answer now has an id such as `a7`. An answer that describes
   real experience is a source that documents may cite as `answer:a7`, in the person's own scope
   and words. A "no" means the requirement stays a gap and stays out of every document.
5. Finish with one sentence saying how many answers add experience.

When step 2 leaves nothing to ask, ask nothing and say so.
