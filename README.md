<div align="center">

<img src="assets/icon.png" width="128" alt="">

# J*b Assist

A desktop app that helps you look for work, whatever the job.

[Download](https://assist.opeoginni.dev/#download) · [GitHub releases](https://github.com/OpeOginni/job-assist/releases/latest) · [Install guide](docs/INSTALL.md) · [For developers](docs/DEVELOPMENT.md)

</div>

Give it your CV once. It then:

- **Finds jobs** at the employers and on the job sites you choose, or checks a link you paste.
- **Tells you how well each job fits** your CV, and why.
- **Writes a CV and cover letter for the job.** Every line is checked against your CV and your own
  answers, so nothing is made up.
- **Fills in the application form** in your own Chrome. Choose whether to review it first or let
  the assistant submit it automatically.

## What you need

- A Mac with macOS 13 Ventura or later (an Intel Mac also works on macOS 12 Monterey), or a PC with
  Windows 10 or 11.
- Google Chrome, to search job sites and fill in forms.
- One of these AI accounts:
  - ChatGPT, on a paid plan (Plus or Pro)
  - Claude, on a paid plan (Pro or Max), with
    [Claude Code](https://code.claude.com/docs/en/setup) on the same computer
  - an OpenCode or OpenRouter key

## Get started

1. **Install the app.** [Download it](https://github.com/OpeOginni/job-assist/releases/latest)
   and follow the [install guide](docs/INSTALL.md). Your computer will warn you that the app is not
   signed yet. The guide shows what to click.
2. **Connect your AI account.** Your browser opens so you can sign in.
3. **Add your CV.** Drop in a PDF or Word file, or paste the text.
4. **Find jobs.** Click "Find jobs for me", paste a job link, or ask the Assistant in plain words, such
   as "Find jobs near where I live".
   The plus beside Assistant in the sidebar starts another conversation. Your saved chats are under it.
   Point at one to pin or delete it.
5. **Prepare an application.** Open a job and click "Prepare my application". It may ask you a few
   questions first. You can correct any line yourself.
6. **Apply.** Start from a job or ask the Assistant to apply to up to 10 prepared jobs.
   Confirm the site for each application. The assistant starts the next form when the current one
   finishes or pauses for you. Keep the app open while jobs are queued. By default, an in-app alert
   tells you when to review the form.
   In Profile > Settings > Applications, choose "Submit automatically" to let the assistant send
   new applications you start without another review.

## Your files and privacy

- **Updates.** The installed app checks GitHub for a new release at startup. You can also check
  from the sidebar or Profile > Settings. Open the release to download and install it yourself.
- **Your CV, documents and jobs** are in **Jb Assist** in your home folder. Saved chats live in
  the app's local storage. J*b Assist has no account or server of its own.
- **The AI account you connect sees what it works on:** your CV, profile, answers, the job posting and
  any document you ask about, under that account's terms.
- **Sites can save details as the assistant types or uploads your CV.** Check the destination before
  you start. The assistant pauses for legal declarations and interactive human verification.
- **Employer logos come from Google's favicon service.** To show a job's logo, the app sends it only
  the employer's website address, such as `stripe.com`. The logo is then kept in the job's folder.
- **The assistant never sees your job site passwords.** When a site needs an account on a Mac, the app
  makes the password and keeps it in an encrypted store on your computer. On Windows you sign in
  yourself.

## For developers

The app is written in Rust. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) covers how to build, test and
release it.

J*b Assist is released under the [MIT licence](LICENSE). It includes other people's work, listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). To help, read [CONTRIBUTING.md](CONTRIBUTING.md).
To report a security problem, see [SECURITY.md](SECURITY.md).
