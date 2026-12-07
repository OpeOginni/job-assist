# Employer directory

`boards.tsv` is derived from the career-ops employer registry:

> Employer registry by the career-ops contributors, CC BY 4.0, https://github.com/career-ops-hq/career-ops

Licensor and database maker: Santiago Fernández de Valderrama. Each contribution is credited in the
registry's `employers/CHANGELOG.md`.

Licence: Creative Commons Attribution 4.0 International,
https://creativecommons.org/licenses/by/4.0/

Changes made: kept only the Greenhouse, Lever, Ashby, Workable, SmartRecruiters and Recruitee rows
(registry snapshot of 2026-12-07), kept only the `ats`, `region`, `board` and `name` fields,
collapsed whitespace, and sorted by name. `build-directory.py` in this folder does this.

The data is provided as-is, without warranties, as the licence states.

The parsing rules in `src/` follow career-ops's providers and URL keys (MIT licence, same repository).
