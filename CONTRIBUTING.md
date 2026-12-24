# Contributing

Thank you for helping. A few things to know first.

- **Building and testing:** [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) says how to build the app, run
  the tests and look at a screen without starting the assistant. Please run the tests, `cargo fmt` and
  `cargo clippy` before you open a pull request.
- **Why it works the way it does:** [DECISIONS.md](DECISIONS.md). If your change goes against a
  decision there, say so in the pull request and update the decision.
- **Screens:** follow [app/src/ui/STYLE.md](app/src/ui/STYLE.md).
- **The assistant's skills and agents** live in `opencode-config/`. They are built into the app, so
  rebuild after you change one. A change to the submit gate plugin needs a test in `tests/gate/`.
- **Words people see:** the people using this app are not technical. Write in plain language, with
  short sentences and everyday words. Say what happened and what to do next, without jargon.
- **Keep pull requests small:** one change each, with a short description of what it does and how
  you checked it.

Security problems go through [SECURITY.md](SECURITY.md), not a public issue.

By contributing, you agree that your work is released under the [MIT licence](LICENSE).
