# Security

## Reporting a problem

Please report security problems privately. On the repository's **Security** tab, click
**Report a vulnerability**. That opens a private report that only the maintainer can see. Please do
not open a public issue for them.

Say what you found, how to reproduce it, and which version of the app you used. You will get an
answer as soon as the maintainer can look at it.

## What counts

These matter most:

- **The submit gate** (`opencode-config/plugins/submit-gate.js`): any way for the assistant to send
  an application form, or type into one after approval, without the person's approval.
- **The agents and personal data**: any way for an agent to read files outside what it is given, or
  to send the person's CV, answers or other details somewhere they did not ask for, for example
  because a web page told it to.
- **The job site password vault**: any way for the assistant to see a saved password, or for a
  password to be filled on a site it does not belong to.
- **Reading CV files**: a PDF or Word file that crashes the app or makes it do something else when it
  is read.

Problems in OpenCode, Browse, Deadbolt or Rune themselves are best reported to those projects. Tell
us too if the app needs to change because of one.

## How the app protects people

The person's files stay on their computer. The AI account they connect sees what it works on. The
assistant can fill in a form. A plugin inside OpenCode checks browser actions and restricts submission
to one approved click per application. The app grants that permission after review or when the person
opts into automatic submission and starts an eligible application. Sites may save data during filling,
and the plugin cannot predict every site's behaviour. No agent
has a shell. The agent that fills forms cannot run page scripts or make web requests, and the one that
searches for jobs only reads pages and opens only addresses it was given or found on a page or in
its web search. Job site passwords are made and kept by Deadbolt, and are typed into the page by the
plugin, never shown to the assistant.

[DECISIONS.md](DECISIONS.md) explains this in full: section 6 for submitting and the gate's known
limits, and section 11 for the job site logins.
