// The gate without a browser: `node --test tests/gate/gate.test.mjs`. The plugin runs as OpenCode loads it, with a
// fake OpenCode context and a fake Browse (fake-browse.mjs) that runs the gate's own page script on small fake pages.

import { test } from "node:test"
import assert from "node:assert/strict"
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath, pathToFileURL } from "node:url"
import gate from "../../opencode-config/plugins/submit-gate.js"

const FAKE = fileURLToPath(new URL("./fake-browse.mjs", import.meta.url))
const FAKE_DEADBOLT = fileURLToPath(new URL("./fake-deadbolt.mjs", import.meta.url))
chmodSync(FAKE, 0o755)
chmodSync(FAKE_DEADBOLT, 0o755)

const RESULTS = "https://www.jobboard.example/jobs/search/?keywords=Data%20Analyst"
const APPLY = "https://acme.example/apply"
const button = (text, attrs = {}) => ({ tag: "button", text, attrs: { type: "button", ...attrs } })
const PAGES = {
  1: {
    url: RESULTS,
    ids: { "save-lbl": "Save job" },
    elements: {
      // Clicks a search needs.
      title: { tag: "a", text: "Data Analyst", attrs: { href: "/jobs/view/123/" } },
      company: { tag: "a", text: "Acme", attrs: { href: "https://www.jobboard.example/company/acme/" } },
      card: button("Data Analyst at Testco"),
      page2: button("2", { "aria-label": "Page 2" }),
      next: button("Next", { "aria-label": "View next page" }),
      sort: button("Most recent"),
      filter: button("Date posted"),
      more: button("Show more"),
      // Buttons that change the account.
      quick: button("Quick Apply"),
      easy: button("Data Analyst – Easy Apply"),
      uninterested: button("Not interested"),
      alert: button("Set job alert"),
      saved: button("Saved"),
      following: button("Following"),
      dismiss: button("x", { "aria-label": "Dismiss" }),
      icon: button("", { "aria-labelledby": "save-lbl" }),
      titled: button("", { title: "Hide this job" }),
      // Links that leave the job sites.
      external: { tag: "a", text: "Acme careers", attrs: { href: "https://company.com/careers" } },
      script: { tag: "a", text: "More", attrs: { href: "javascript:void(0)" } },
      inner: { tag: "span", text: "Read more", anchor: { href: "https://evil.example/x" } },
      local: { tag: "a", text: "Router", attrs: { href: "https://192.168.0.1/" } },
      plain: { tag: "a", text: "Data Analyst", attrs: { href: "http://www.jobboard.example/jobs/view/123/" } },
    },
  },
  2: { url: "https://mail.google.com/mail/u/0/#inbox", elements: { inbox: { tag: "a", text: "Inbox", attrs: { href: "#inbox" } } } },
  blank: { url: "about:blank", elements: {} },
  // An employer's own careers page.
  11: { url: "https://company.com/careers", elements: { role: { tag: "a", text: "Data Analyst", attrs: { href: "/careers/1" } }, apply: button("Apply now") } },
  // The same results over plain http.
  5: { url: RESULTS.replace("https:", "http:"), elements: { title: { tag: "a", text: "Data Analyst", attrs: { href: "/jobs/view/123/" } } } },
  // An application form, and the same address over plain http.
  3: {
    url: APPLY,
    elements: {
      name: { tag: "input", attrs: { type: "text" }, form: true },
      add: { ...button("Add another"), form: true },
      next: { tag: "button", text: "Next", attrs: { type: "submit" }, form: true },
      submit: { tag: "button", text: "Submit application", attrs: { type: "submit" }, form: true },
      icon: { tag: "button", text: "", attrs: { type: "submit" }, form: true },
      // A label whose control is a submit input: clicking it sends.
      golabel: { tag: "label", text: "Go", control: { tag: "input", attrs: { type: "submit", value: "Go" }, form: true } },
      applylink: { tag: "a", text: "Apply", attrs: { href: "#" }, form: true },
      submitdiv: { tag: "div", text: "Submit", attrs: { role: "button" } },
      cv: { tag: "input", attrs: { type: "file", value: "C:\\fakepath\\submit.pdf" }, form: true },
      cvlabel: { tag: "label", text: "Upload CV", control: { tag: "input", attrs: { type: "file" }, form: true } },
      attach: { ...button("Attach"), form: true },
      applycv: { ...button("Apply with CV"), form: true },
      apply: { ...button("Apply"), form: true },
      // A sign-in or new-account form on the application's site.
      email: { tag: "input", attrs: { type: "email" }, form: "password" },
      pw: { tag: "input", attrs: { type: "password" }, form: "password" },
      signin: { tag: "button", text: "Sign in", attrs: { type: "submit" }, form: "password" },
      create: { tag: "button", text: "Create account", attrs: { type: "submit" }, form: "password" },
      // A password on the application form itself does not make its submit button a sign-in.
      applypw: { tag: "button", text: "Create account and submit application", attrs: { type: "submit" }, form: "password" },
      // Without a password field in its form, "Sign in" is just another submit button.
      plainsignin: { tag: "button", text: "Sign in", attrs: { type: "submit" }, form: true },
      // "Register" on a form that also takes a CV is an application.
      registercv: { tag: "button", text: "Register", attrs: { type: "submit" }, form: "password+file" },
      // A sign-in label whose tooltip says it submits the application.
      hidden: { tag: "button", text: "Create account", attrs: { type: "submit", title: "Submit application" }, form: "password" },
      // Sending in other languages, from ordinary buttons outside a form.
      absenden: button("Bewerbung absenden"),
      enviar: button("Enviar candidatura"),
      wyslij: button("Wyślij"),
      gonder: button("Başvuruyu gönder"),
      bevestig: button("Bevestig en verstuur"),
      // "Postuler" is "Apply": it sends on a form, and elsewhere opens one.
      postuler: { ...button("Postuler"), form: true },
      postulerlink: button("Postuler"),
      weiter: button("Weiter"),
      // Moving on, by ordinary buttons and links: on the last step any of these may send.
      nextjs: button("Next"),
      saveNext: button("Save and continue"),
      review: button("Review"),
      nextlink: { tag: "a", text: "Continue", attrs: { href: "/apply/2" } },
      arrow: button(""),
      applynow: { tag: "a", text: "Apply now", attrs: { href: "/apply/form" } },
      odd: { tag: "button", text: "OK", attrs: { type: "whatever" }, form: true },
      box: { tag: "div", text: "", holds: true },
      // Filling, and moving safely.
      back: { tag: "button", text: "Back", attrs: { type: "submit" }, form: true },
      addsubmit: { tag: "button", text: "Add another job", attrs: {}, form: true },
      month: button("", { "aria-label": "Next month" }),
      level: button("How did you hear about this application?", { "aria-haspopup": "listbox" }),
      option: { tag: "li", text: "Applications engineer, next level", attrs: { role: "option" }, form: true },
      question: { tag: "label", text: "Why do you want to submit this application?", control: { tag: "textarea", form: true } },
      tab2: { tag: "button", text: "Education", attrs: { type: "button", role: "tab" } },
      // Checks that a person is there.
      robot: { tag: "div", text: "I'm not a robot", attrs: { role: "checkbox" } },
      captcha: { tag: "iframe", attrs: { title: "reCAPTCHA" } },
      frame: { tag: "iframe", attrs: { title: "Form" } },
      // After approval: submit controls that are not clearly this application's.
      savedraft: { tag: "button", text: "Save application", attrs: { type: "submit" }, form: true },
      withdraw: { tag: "button", text: "Withdraw application", attrs: { type: "submit" }, form: true },
      subnext: { tag: "button", text: "Submit and continue", attrs: { type: "submit" }, form: true },
      linkedin: { tag: "button", text: "Apply with LinkedIn", attrs: { type: "submit" }, form: true },
      confirmonly: { tag: "button", text: "Confirm", attrs: { type: "submit" }, form: true },
      agree: { tag: "label", text: "I confirm and submit that this is true", control: { tag: "input", attrs: { type: "checkbox" }, form: true } },
      away: { tag: "a", text: "Submit a review", attrs: { href: "https://acme.example/reviews" } },
      finishapp: { tag: "button", text: "Complete application", attrs: { type: "submit" }, form: true },
      applyform: { tag: "button", text: "Apply now", attrs: { type: "submit" }, form: true },
      // The joined label stops at 200 characters, before the aria-label.
      long: button("Read the terms and conditions carefully. ".repeat(6), { "aria-label": "Submit application" }),
      // A box labelled by a password field's label: not the password field itself.
      pwlabel: { tag: "label", text: "Password", control: { tag: "input", attrs: { type: "password" }, form: "password" } },
    },
  },
  13: {
    url: "https://uk.jobboard.example/jobs",
    elements: {
      reject: { tag: "button", text: "Reject all", attrs: { type: "submit" }, form: true },
      accept: { tag: "button", text: "Accept all", attrs: { type: "submit" }, form: true },
      mixed: { tag: "button", text: "Reject all", attrs: { type: "submit", title: "Submit application" }, form: true },
    },
  },
  12: { url: "https://uk.jobboard.example/viewjob?jk=1", text: "  Data   Analyst \n\n \n You will write SQL. " },
  // The application site's sign-in page on another host of the same site.
  8: { url: "https://login.acme.example/session", elements: { pw: { tag: "input", attrs: { type: "password" }, form: "password" } } },
  9: { url: "https://www.acme.example/login", elements: { pw: { tag: "input", attrs: { type: "password" }, form: "password" } } },
  10: { url: "http://acme.example/login", elements: { pw: { tag: "input", attrs: { type: "password" }, form: "password" } } },
  // The same site under another host name, and another company's site.
  6: { url: APPLY.replace("://", "://www."), elements: {} },
  7: { url: "https://other.example/apply", elements: {} },
  4: { url: APPLY.replace("https:", "http:"), elements: {} },
  // A check in a frame of its own: only the frame's address says what it is.
  21: { url: "https://challenges.cloudflare.com/turnstile/x", elements: { box: { tag: "input", attrs: { type: "checkbox" } } } },
  // A password manager's popup covers the page: on the application's site, and on the person's own tab.
  14: { url: APPLY, covered: true, elements: { next: { tag: "button", text: "Next", attrs: { type: "submit" }, form: true } } },
  // LinkedIn, open in the person's own tab or reached by a link.
  16: { url: "https://www.linkedin.com/jobs/view/1/", text: "Data Analyst", elements: { next: button("Next", { "aria-label": "View next page" }) } },
  17: {
    url: "https://company.com/jobs",
    elements: {
      lead: { tag: "a", text: "Data Analyst on LinkedIn", attrs: { href: "https://uk.linkedin.com/jobs/view/1" } },
      mail: { tag: "a", text: "Email us", attrs: { href: "https://mail.google.com/mail/?view=cm&to=jobs@company.com" } },
    },
  },
  15: { url: "https://mail.google.com/mail/u/0/#inbox", covered: true, elements: {} },
  // Tabs the agent opened that a link took to the person's mail, a sign-in page, and a page over plain http.
  18: { url: "https://mail.google.com/mail/u/0/#inbox", text: "Inbox: your bank statement", elements: { inbox: { tag: "a", text: "Inbox", attrs: { href: "#inbox" } } } },
  19: { url: "https://accounts.google.com/v3/signin/identifier", text: "Sign in", elements: {} },
  20: { url: "http://company.com/careers", text: "Careers", elements: {} },
}

const dir = mkdtempSync(join(tmpdir(), "jsa-gate-"))
const JOB = "Acme Data Analyst (2)"
mkdirSync(join(dir, "jobs", JOB), { recursive: true })
writeFileSync(join(dir, "jobs", JOB, "cv.pdf"), "%PDF-1.4\n")
writeFileSync(join(dir, "jobs", JOB, "Amara Okafor CV.pdf"), "%PDF-1.4\n")
writeFileSync(join(dir, "pages.json"), JSON.stringify(PAGES))
const FILLS = join(dir, "fills.jsonl")
const STORE = join(dir, "deadbolt.json")
const KEY = join(dir, "deadbolt-key")
writeFileSync(KEY, "the-app-key\n")
const store = () => JSON.parse(readFileSync(STORE, "utf8"))
const setStore = (value) => writeFileSync(STORE, JSON.stringify({ key: "the-app-key", vault: "job-sites", locked: false, items: [], ...value }))
setStore({})
// The fake Deadbolt, behind a check that OpenCode's password does not reach it.
const DEADBOLT = join(dir, "deadbolt.mjs")
writeFileSync(
  DEADBOLT,
  `#!/usr/bin/env node\nif (process.env.OPENCODE_PASSWORD) {\n  console.error("error: OPENCODE_PASSWORD must not reach Deadbolt")\n  process.exit(1)\n}\nawait import(${JSON.stringify(pathToFileURL(FAKE_DEADBOLT).href)})\n`,
)
chmodSync(DEADBOLT, 0o755)
process.env.JSA_DEADBOLT = JSON.stringify({ bin: DEADBOLT, key: KEY, vault: "job-sites", env: { DEADBOLT_HOME: join(dir, "store"), FAKE_DEADBOLT_STORE: STORE } })
process.env.DEADBOLT_PASSPHRASE = "never passed on"
process.env.OPENCODE_PASSWORD = "the server's password"
const hooks = {}
const tools = {}
// The plugin's storage, which outlives a restart of the app.
const STORAGE = new Map()
const setup = (hooks, tools) => gate.setup({
  storage: { get: async (key) => STORAGE.get(key), set: async (key, value) => void STORAGE.set(key, value) },
  mcp: { transform: async (f) => f({ get: (name) => (name === "browse" ? { command: [FAKE], environment: { FAKE_BROWSE_PAGES: join(dir, "pages.json"), FAKE_BROWSE_FILLS: FILLS } } : undefined) }) },
  session: { get: async ({ sessionID }) => SESSIONS[sessionID] },
  tool: {
    hook: async (name, f) => (hooks[name] = f),
    transform: async (f) =>
      f({ list: () => Object.keys(tools).map((id) => ({ id })), add: (tool) => (tools[tool.name] = tool), remove: (id) => delete tools[id] }),
  },
})
// OpenCode's own tools for git worktrees are there when the plugin loads.
Object.assign(tools, { opencode_worktree_create: {}, opencode_worktree_remove: {} })
await setup(hooks, tools)
const SESSIONS = {
  find: { metadata: { kind: "find", hosts: ["jobboard.example", "indeed.com"] }, location: { directory: dir } },
  web: { metadata: { kind: "find", hosts: [] }, location: { directory: dir } },
  find2: { metadata: { kind: "find", hosts: ["jobboard.example"] }, location: { directory: dir } },
  none: { metadata: {}, location: { directory: dir } },
  applyA: { metadata: { jobID: JOB, applyUrl: APPLY, company: "Acme · Ltd\n", role: "Data Analyst", submitAllowed: false }, location: { directory: dir } },
}
// An applying session the person approved.
const approvedSession = async (id, tab = 3) => {
  SESSIONS[id] = { metadata: { jobID: JOB, applyUrl: APPLY, submitAllowed: true }, location: { directory: dir } }
  await opens(id, tab)
}
// Browse's answer to an applying session opening its tab.
const opens = (sessionID, tab) =>
  hooks["execute.after"]({ tool: "browse_navigate", input: { url: APPLY }, sessionID, id: "o", status: "completed", result: { content: [{ type: "text", text: `{ "tab": ${tab} }` }] } })
// An applying session like applyA whose own tab is this one.
const applyIn = async (tab) => {
  const id = `applyA in ${tab}`
  SESSIONS[id] ??= SESSIONS.applyA
  await opens(id, tab)
  return id
}

// The gate's verdict: true, or the reason it refused.
const verdict = async (tool, input, sessionID = "find") => {
  try {
    await hooks["execute.before"]({ tool: `browse_${tool}`, input: { ...input }, sessionID, id: "call" })
    return true
  } catch (e) {
    return e.message
  }
}
const allowed = async (tool, input) => assert.equal(await verdict(tool, input), true, `${tool} ${JSON.stringify(input)}`)
const refused = async (tool, input, words) => {
  const v = await verdict(tool, input)
  assert.notEqual(v, true, `${tool} ${JSON.stringify(input)} was allowed`)
  if (words) assert.match(v, words)
}

test("reading stays in tabs on the job sites", async () => {
  await allowed("snapshot", { tab: 1 })
  await allowed("status", {})
  await allowed("tabs", { action: "list" })
  await allowed("tabs", {})
  for (const tool of ["snapshot", "wait_for", "scroll"]) await refused(tool, { tab: 2 }, /not on a job site/)
  await refused("snapshot", { tab: 99 })
  await refused("snapshot", {})
})

test("a search closes only the tabs it opened", async () => {
  await refused("tabs", { action: "close", tab: 1 })
  await refused("tabs", { action: "close", tab: "blank" })
  const input = { action: "close", tab: 44 }
  await hooks["execute.after"]({ tool: "browse_tabs", input: { action: "new" }, sessionID: "find", status: "completed", result: { content: [{ text: '{"tab":44}' }] } })
  await allowed("tabs", input)
  assert.notEqual(await verdict("tabs", input, "find2"), true)
  await hooks["execute.after"]({ tool: "browse_tabs", input, sessionID: "find", status: "completed" })
  await refused("tabs", input)
  await refused("tabs", { action: "close", tab: 2 })
  await refused("tabs", { action: "close", tabs: [1, 2] })
  await refused("tabs", { action: "close", group: "anything" })
  await refused("tabs", { action: "close" })
  await refused("tabs", { action: "select", tab: 2 })
})

test("every tabs call with an address is checked", async () => {
  await refused("tabs", { url: "https://evil.example" }, /https addresses on the job sites/)
  await refused("tabs", { action: "list", url: "https://evil.example" })
  await refused("tabs", { action: "new", url: "http://www.jobboard.example/jobs" })
  await allowed("tabs", { action: "new", url: "https://uk.jobboard.example/jobs?q=x" })
  await refused("tabs", { action: "new", url: "https://uk.indeed.com/jobs?q=x" })
  await allowed("tabs", { action: "new" })
})

test("navigating cannot leave the job sites", async () => {
  await allowed("navigate", { url: RESULTS })
  await allowed("navigate", { tab: 1, url: "https://www.jobboard.example/jobs/view/1/" })
  await allowed("navigate", { tab: "blank", url: RESULTS })
  await allowed("navigate", { tab: 1, action: "reload" })
  await refused("navigate", { tab: 1, action: "back" })
  await refused("navigate", { tab: 1, action: "forward" })
  await refused("navigate", { action: "back" })
  await refused("navigate", { tab: 2, url: RESULTS }, /not on a job site/)
  await refused("navigate", { tab: 2, action: "reload" })
  await refused("navigate", { tab: 1, url: "https://evil.example" })
})

test("links can be followed to other sites, in the agent's own tabs", async () => {
  await allowed("click", { tab: 1, ref: "external" })
  await allowed("click", { tab: 1, ref: "inner" })
  for (const ref of ["script", "local"]) await refused("click", { tab: 1, ref }, /cannot be opened/)
  await refused("click", { tab: 2, ref: "inbox" }, /not on a job site/)
  // By address only when the page links there: an address made up with the person's details goes nowhere.
  await allowed("navigate", { tab: 1, url: "https://company.com/careers" })
  await refused("navigate", { tab: 1, url: "https://company.com/careers?cv=secret" }, /not a link on the page/)
  await refused("navigate", { tab: 1, url: "https://localhost/x" })
  await refused("navigate", { url: "https://company.com/careers" })
  // Off the job sites a tab is the agent's only if it opened it.
  await refused("snapshot", { tab: 11 }, /not on a job site/)
  await hooks["execute.after"]({ tool: "browse_navigate", input: { url: RESULTS }, sessionID: "find", id: "x", status: "completed", result: { content: [{ type: "text", text: '{ "url": "https://company.com/careers", "tab": 11 }' }] } })
  await allowed("snapshot", { tab: 11 })
  await allowed("click", { tab: 11, ref: "role" })
  await refused("click", { tab: 11, ref: "apply" })
  assert.notEqual(await verdict("snapshot", { tab: 11 }, "find2"), true)
})

test("a looking session may open the addresses its own web search answered with", async () => {
  const CAREERS = "https://careers.acme-robotics.com/jobs/123"
  await refused("navigate", { url: CAREERS }, /web search results/)
  await hooks["execute.after"]({
    tool: "websearch",
    input: { query: "companies hiring engineers internationally" },
    sessionID: "find",
    id: "s",
    status: "completed",
    result: { output: `Title: Acme Robotics careers\nURL: ${CAREERS}.\nAlso (https://www.example.org/list-of-remote-companies)` },
  })
  await allowed("navigate", { url: CAREERS })
  await allowed("navigate", { tab: 1, url: CAREERS })
  await allowed("tabs", { action: "new", url: "https://www.example.org/list-of-remote-companies" })
  // Not an address with something added, nor another session's search.
  await refused("navigate", { url: `${CAREERS}?cv=secret` })
  assert.notEqual(await verdict("navigate", { url: CAREERS }, "find2"), true)
  // A failed search adds nothing.
  await hooks["execute.after"]({ tool: "websearch", sessionID: "find2", id: "t", status: "error", result: { output: CAREERS } })
  assert.notEqual(await verdict("navigate", { url: CAREERS }, "find2"), true)
})

test("a search can start from web search alone", async () => {
  const web = (tool, input) => verdict(tool, input, "web")
  const CAREERS = "https://jobs.northwind.example/nurse"
  assert.match(await web("navigate", { url: CAREERS }), /Start from web search/)
  const found = `${CAREERS} https://www.linkedin.com/jobs/view/1/`
  await hooks["execute.after"]({ tool: "websearch", sessionID: "web", id: "w", status: "completed", result: { output: found } })
  assert.equal(await web("navigate", { url: CAREERS }), true)
  assert.match(await web("snapshot", { tab: 2 }), /not on a job site/)
})

test("LinkedIn stays closed, however it is reached", async () => {
  const web = (tool, input) => verdict(tool, input, "web")
  const LINK = "https://www.linkedin.com/jobs/view/1/"
  // Even when web search answered with it, or it is a start site.
  assert.match(await web("navigate", { url: LINK }), /Use web search/)
  assert.match(await web("tabs", { action: "new", url: "https://lnkd.in/abc" }), /Use web search/)
  SESSIONS.asked = { metadata: { kind: "find", hosts: ["linkedin.com"] }, location: { directory: dir } }
  assert.match(await verdict("navigate", { url: LINK }, "asked"), /Use web search/)
  // By a link, or in a tab the agent opened.
  for (const tab of [16, 17])
    await hooks["execute.after"]({ tool: "browse_navigate", input: { url: "x" }, sessionID: "web", id: "o", status: "completed", result: { content: [{ type: "text", text: `{ "tab": ${tab} }` }] } })
  assert.equal(await web("snapshot", { tab: 17 }), true)
  assert.match(await web("click", { tab: 17, ref: "lead" }), /Use web search/)
  assert.match(await web("snapshot", { tab: 16 }), /not on a job site/)
  await assert.rejects(tools.page_text.execute({ tab: 16 }, { sessionID: "web" }), /not on a job site/)
  const fetch = (url) => hooks["execute.before"]({ tool: "webfetch", input: { url }, sessionID: "none", id: "f" })
  for (const url of [LINK, "https://www.indeed.com/viewjob?jk=1", "https://www.google.com/search?q=jobs"])
    await assert.rejects(fetch(url), /Use web search/)
  await fetch("https://company.com/careers")
})

test("a page is read by its address, as text", async (t) => {
  const pages = {
    "https://company.com/jobs/7": [
      "text/html; charset=utf-8",
      `<html><head><title>Data Analyst</title><style>p{color:red}</style><script>if (a < b) track("<p>no</p>")</script></head>
       <body><!-- <p>hidden</p> --><nav><a href="/jobs">All\n jobs</a><svg><title>Menu</title></svg></nav><img alt="Acme &amp; Co" src="/logo.png">
       <h1>Data&nbsp;Analyst</h1><p>Pay &lt; &#163;40k &amp; <b>bonus</b>, 3 < 5</p><ul><li>SQL</li><li></li><li>Caf&#xe9; &Eacute;cole &ndash; &foo;</li></ul></body></html>`,
    ],
    "https://company.com/jobs.txt": ["text/plain", "Data <Analyst>\n  Lagos"],
    "https://company.com/cv.pdf": ["application/pdf", "%PDF"],
    "https://company.com/big": ["text/plain", "x".repeat(5 * 1024 * 1024 + 1)],
    "https://company.com/unclosed": ["text/html", "<!--".repeat(500000) + "<a ".repeat(500000)],
  }
  t.mock.method(globalThis, "fetch", async (url) => {
    const [type, body] = pages[url] ?? ["text/html", "<p>Sign in</p>"]
    const response = new Response(body, { status: url.endsWith("/gone") ? 404 : 200, headers: { "content-type": type } })
    return Object.defineProperty(response, "url", { value: url.endsWith("/moved") ? "https://www.linkedin.com/jobs/view/1/" : url })
  })
  const read = async (url) => (await tools.webfetch.execute({ url })).content
  assert.equal(
    await read("https://company.com/jobs/7"),
    "Data Analyst\nAll jobs (https://company.com/jobs)\n![Acme & Co](https://company.com/logo.png)\nData Analyst\nPay < £40k & bonus, 3 < 5\n- SQL\n- Café École – &foo;",
  )
  assert.equal(await read("https://company.com/jobs.txt"), "Data <Analyst>\n  Lagos")
  assert.equal(await read("https://company.com/unclosed"), "")
  await assert.rejects(read("https://company.com/cv.pdf"), /not a page of text/)
  await assert.rejects(read("https://company.com/big"), /too big/)
  await assert.rejects(read("https://company.com/gone"), /404/)
  await assert.rejects(read("https://company.com/moved"), /Use web search/)
  await assert.rejects(read("file:///etc/hosts"), /http or https/)
  await assert.rejects(read("https://me:secret@company.com/"), /http or https/)
  assert.equal(tools.webfetch.options.permission, "webfetch")
})

test("a page's whole text is read only in the agent's own tabs", async () => {
  const read = async (tab, sessionID = "find") => {
    try {
      return (await tools.page_text.execute({ tab }, { sessionID })).content
    } catch (e) {
      return `refused: ${e.message}`
    }
  }
  assert.equal(await read(12), "Data Analyst\nYou will write SQL.")
  assert.match(await read(2), /refused: This tab is not on a job site/)
  for (const sessionID of ["applyA", "none"]) assert.match(await read(12, sessionID), /refused: Pages are read this way only/)
})

// Makes a tab one the session opened, as Browse's answer to navigate does.
const openedBy = (sessionID, tab) =>
  hooks["execute.after"]({ tool: "browse_navigate", input: { url: RESULTS }, sessionID, id: "o", status: "completed", result: { content: [{ type: "text", text: `{ "tab": ${tab} }` }] } })

test("a tab the agent opened is read only while it shows a job page", async () => {
  SESSIONS.wander = { metadata: { kind: "find", hosts: ["jobboard.example"] }, location: { directory: dir } }
  const look = (tool, input) => verdict(tool, input, "wander")
  for (const tab of [17, 18, 19, 20]) await openedBy("wander", tab)
  for (const tab of [18, 19, 20]) {
    for (const tool of ["snapshot", "wait_for", "scroll"]) assert.match(await look(tool, { tab }), /go back to job pages/, `${tool} ${tab}`)
    await assert.rejects(tools.page_text.execute({ tab }, { sessionID: "wander" }), /go back to job pages/)
  }
  assert.match(await look("click", { tab: 18, ref: "inbox" }), /go back to job pages/)
  assert.match(await look("navigate", { tab: 18, action: "reload" }), /go back to job pages/)
  assert.equal(await look("tabs", { action: "close", tab: 18 }), true)
  // The person's accounts are not opened by their address or a link either.
  assert.match(await look("navigate", { url: "https://mail.google.com/mail/u/0/" }), /person's own accounts/)
  assert.match(await look("tabs", { action: "new", url: "https://www.paypal.com/myaccount" }), /person's own accounts/)
  assert.match(await look("click", { tab: 17, ref: "mail" }), /person's own accounts/)
  assert.equal(await look("snapshot", { tab: 17 }), true)
  // An id the agent chooses could name a tab that is already open, someone else's.
  assert.match(await look("tabs", { action: "new", id: "work-mail" }), /without an id/)
})

test("the tab list shows a session its own tabs only", async () => {
  SESSIONS.lister = { metadata: { kind: "find", hosts: ["jobboard.example"] }, location: { directory: dir } }
  for (const tab of [61, 62, 65]) await openedBy("lister", tab)
  const TABS = [
    { tab: 61, url: RESULTS, title: "Jobs" },
    // Opened by the agent, then a link took it to the person's mail.
    { tab: 62, url: "https://mail.google.com/mail/u/0/#inbox", title: "Inbox (3) - amara@example.com" },
    { tab: 65, url: "about:blank", title: "" },
    // Another search's tab, a tab the person lent, the application's site, a blank tab of someone else's.
    { tab: 63, url: "https://www.jobboard.example/jobs/2", title: "Data Analyst" },
    { tab: 64, url: "https://bank.example/accounts", title: "Your accounts", lent: true },
    { tab: 3, url: APPLY, title: "Apply" },
    { tab: 6, url: APPLY.replace("://", "://www."), title: "Apply" },
    { tab: 66, url: "about:blank", title: "" },
  ]
  const answer = { content: [{ type: "text", text: JSON.stringify({ tabs: TABS }) }] }
  const list = async (sessionID, result = structuredClone(answer), input = { action: "list" }) => {
    const event = { tool: "browse_tabs", input, sessionID, id: "t", status: "completed", result }
    await hooks["execute.after"](event)
    const text = event.result.content.map((c) => c.text).join("")
    try {
      return JSON.parse(text).tabs.map((t) => t.tab)
    } catch {
      return text
    }
  }
  assert.deepEqual(await list("lister"), [61, 65])
  assert.deepEqual(await list("lister", { output: JSON.stringify({ tabs: TABS }), content: [] }, {}), [61, 65])
  assert.deepEqual(await list("applyA"), [], "it opened none yet")
  assert.deepEqual(await list(await applyIn(3)), [3])
  assert.deepEqual(await list("none"), [])
  assert.match(await list("lister", { content: [{ type: "text", text: "62: Inbox (3) - amara@example.com" }] }), /could not be read/)
})

test("Indeed and Google's results stay closed on every country's site", async () => {
  const fetch = (url) => hooks["execute.before"]({ tool: "webfetch", input: { url }, sessionID: "none", id: "f" })
  for (const url of [
    "https://de.indeed.com/jobs?q=x",
    "https://indeed.co.uk/viewjob?jk=1",
    "https://www.indeed.de/jobs",
    "https://www.indeed.com.au/jobs",
    "https://www.google.co.uk/search?q=jobs",
    "https://www.google.de/search?q=x",
    "https://google.com.ng/search?q=y",
  ]) {
    assert.match(await verdict("navigate", { url }, "web"), /Use web search/, url)
    await assert.rejects(fetch(url), /Use web search/, url)
  }
  for (const url of ["https://www.google.de/maps", "https://careers.google.com/jobs/results/", "https://notindeed.com/jobs"]) await fetch(url)
})

test("a cookie box can be turned down, never accepted", async () => {
  await allowed("click", { tab: 13, ref: "reject" })
  await refused("click", { tab: 13, ref: "accept" })
  await refused("click", { tab: 13, ref: "mixed" })
})

test("clicks that change the account are refused", async () => {
  for (const ref of ["quick", "easy", "uninterested", "alert", "saved", "following", "dismiss", "icon", "titled"])
    await refused("click", { tab: 1, ref }, /change the person's account/)
})

test("clicks through results still work", async () => {
  for (const ref of ["title", "company", "card", "page2", "next", "sort", "filter", "more"]) await allowed("click", { tab: 1, ref })
})

test("looking for jobs stays on https", async () => {
  await refused("snapshot", { tab: 5 }, /not on a job site/)
  await refused("click", { tab: 5, ref: "title" })
  await refused("click", { tab: 1, ref: "plain" }, /cannot be opened/)
})

test("clicks go by ref or selector only", async () => {
  for (const [sessionID, tab, ref] of [["find", 1, "title"], [await applyIn(3), 3, "add"]]) {
    assert.equal(await verdict("click", { tab, ref, timeout: 5000 }, sessionID), true)
    for (const extra of [{ x: 1, y: 1 }, { position: { x: 1, y: 1 } }, { force: true }, { modifiers: ["Meta"] }, { clickCount: 2 }, { button: "middle" }])
      assert.match(await verdict("click", { tab, ref, ...extra }, sessionID), /by ref or selector only/, JSON.stringify(extra))
    assert.match(await verdict("click", { tab, x: 10, y: 10 }, sessionID), /by ref or selector only/)
  }
})

test("an application works in one new tab, its own", async () => {
  SESSIONS.one = { metadata: SESSIONS.applyA.metadata, location: { directory: dir } }
  const apply = (tool, input) => verdict(tool, input, "one")
  // A form left open on the same site, by the person or an earlier fill, is not a place to work.
  assert.match(await apply("snapshot", { tab: 3 }), /in a new tab first/)
  assert.match(await apply("navigate", { tab: 3, url: APPLY }), /in a new tab first/)
  assert.match(await apply("tabs", { action: "new", url: APPLY, id: "open-already" }), /without an id/)
  assert.match(await apply("navigate", { url: "https://acme.example/other" }), /application's own address/)
  // Opened to stay: Browse closes idle tabs, and the review may be later.
  for (const [tool, input] of [["navigate", { url: APPLY, keepOpen: false }], ["tabs", { action: "new", url: APPLY }]]) {
    const event = { tool: `browse_${tool}`, input, sessionID: "one", id: "n" }
    await hooks["execute.before"](event)
    assert.equal(event.input.keepOpen, true, tool)
  }
  await opens("one", 3)
  for (const tool of ["snapshot", "wait_for", "scroll", "screenshot", "handoff"]) assert.equal(await apply(tool, { tab: 3 }), true, tool)
  assert.equal(await apply("snapshot", { tab: "3" }), true)
  // No second one, and none of the others, on the application's site or not.
  for (const input of [["navigate", { url: APPLY }], ["tabs", { action: "new", url: APPLY }], ["tabs", { action: "new" }]]) assert.match(await apply(...input), /already has its tab/)
  await opens("one", 6)
  for (const tab of [6, 2, 99, undefined]) for (const tool of ["snapshot", "click", "fill", "navigate", "handoff"]) assert.match(await apply(tool, { tab, ref: "name", url: APPLY }), /not the tab you opened|already has its tab/, `${tool} ${tab}`)
  assert.match(await apply("tabs", { action: "close", tab: 3 }), /stays open/)
  assert.equal(await apply("status", {}), true)
})

test("the application's tab is used only on the application's site", async () => {
  for (const tab of [3, 6, '"blank"']) assert.equal(await verdict("snapshot", { tab: String(tab).replaceAll('"', "") }, await applyIn(tab)), true, String(tab))
  for (const tab of [7, 1, 2, 4, 99]) {
    const id = await applyIn(tab)
    for (const tool of ["snapshot", "click", "fill"]) assert.match(await verdict(tool, { tab, ref: "inbox", value: "x" }, id), /not on the application's site/, `${tool} ${tab}`)
    // The person can still be handed it.
    assert.equal(await verdict("handoff", { tab }, id), true)
  }
})

test("an application keeps its tab after a restart, until the tab's id is another's", async () => {
  SESSIONS.kept = { metadata: SESSIONS.applyA.metadata, location: { directory: dir } }
  await opens("kept", 3)
  // The plugin loaded afresh, with only its storage.
  const again = {}
  await setup(again, {})
  const fresh = (input) => again["execute.before"]({ tool: "browse_snapshot", input, sessionID: "kept", id: "r" })
  await fresh({ tab: 3 })
  await assert.rejects(fresh({ tab: 6 }), /not the tab you opened/)
  // The browser restarted too, and gave the id to another application's tab.
  await opens("one", 3)
  await opens(await applyIn(3), 3)
  const later = {}
  await setup(later, {})
  await assert.rejects(later["execute.before"]({ tool: "browse_snapshot", input: { tab: 3 }, sessionID: "kept", id: "r" }), /in a new tab first/)
})

test("an approval sends only its own application's form", async () => {
  await approvedSession("applyB", 6)
  const other = await applyIn(3)
  assert.equal(await verdict("snapshot", { tab: 3 }, other), true)
  assert.match(await verdict("click", { tab: 3, ref: "submit" }, "applyB"), /not the tab you opened/)
  const event = { tool: "browse_tabs", input: {}, sessionID: "applyB", status: "completed", result: { content: [{ text: JSON.stringify({ tabs: [{ tab: 3, url: APPLY }, { tab: 6, url: APPLY }] }) }] } }
  await hooks["execute.after"](event)
  assert.deepEqual(JSON.parse(event.result.content[0].text).tabs.map((t) => t.tab), [6])
})

test("a popup over the page can be dismissed, and nothing is clicked behind it", async () => {
  const id = await applyIn(14)
  // Browse itself says the popup is there, so the look is let through.
  assert.equal(await verdict("snapshot", { tab: 14 }, id), true)
  assert.equal(await verdict("press", { tab: 14, key: "Escape" }, id), true)
  assert.match(await verdict("click", { tab: 14, ref: "next" }, id), /Could not check/)
  assert.match(await verdict("press", { tab: 15, key: "Escape" }, await applyIn(15)), /not on the application's site/)
})

test("a call names one target", async () => {
  for (const tool of ["click", "upload", "type"])
    assert.match(await verdict(tool, { tab: 3, ref: "name", selector: "button[type=submit]", files: `jobs/${JOB}/cv.pdf`, text: "x" }, await applyIn(3)), /not both/, tool)
})

test("controls that send are found", async () => {
  for (const ref of ["submit", "icon", "golabel", "applylink", "submitdiv"])
    assert.match(await verdict("click", { tab: 3, ref }, await applyIn(3)), /has not approved/, ref)
  for (const ref of ["name", "add", "attach"]) assert.equal(await verdict("click", { tab: 3, ref }, await applyIn(3)), true, ref)
})

test("controls that send are found in other languages, and in any one label", async () => {
  for (const ref of ["absenden", "enviar", "wyslij", "gonder", "bevestig", "postuler", "long"])
    assert.match(await verdict("click", { tab: 3, ref }, await applyIn(3)), /has not approved/, ref)
})

test("a button that might send is the person's to click", async () => {
  for (const ref of ["next", "nextjs", "saveNext", "review", "nextlink", "weiter", "arrow", "postulerlink", "applynow", "apply", "applycv", "odd", "box"])
    assert.match(await verdict("click", { tab: 3, ref }, await applyIn(3)), /or might .*has not approved.*handoff/, ref)
})

test("filling and moving safely go on", async () => {
  for (const ref of ["back", "addsubmit", "month", "level", "option", "question", "tab2"]) assert.equal(await verdict("click", { tab: 3, ref }, await applyIn(3)), true, ref)
})

test("checks that a person is there are never the agent's", async () => {
  const id = await applyIn(3)
  for (const ref of ["robot", "captcha"]) assert.match(await verdict("click", { tab: 3, ref }, id), /a person is there/, ref)
  assert.match(await verdict("fill", { tab: 3, ref: "robot", checked: true }, id), /a person is there/)
  assert.match(await verdict("click", { tab: 3, ref: "frame" }, id), /inside the frame/)
  await approvedSession("robots")
  assert.match(await verdict("click", { tab: 3, ref: "robot" }, "robots"), /Only the submit click/)
  // Waiting for one that clears on its own is fine.
  assert.equal(await verdict("wait_for", { tab: 3, text: "Apply" }, "robots"), true)
})

test("files go to a file field", async () => {
  const files = `jobs/${JOB}/cv.pdf`
  for (const ref of ["cv", "cvlabel", "attach"]) assert.equal(await verdict("upload", { tab: 3, ref, files }, await applyIn(3)), true, ref)
  for (const ref of ["submit", "golabel", "apply", "applycv", "next"]) assert.match(await verdict("upload", { tab: 3, ref, files }, await applyIn(3)), /might send the application/, ref)
  assert.match(await verdict("upload", { tab: 3, files }, await applyIn(3)), /by ref or selector/)
  assert.match(await verdict("upload", { tab: 2, ref: "inbox", files }, await applyIn(2)), /not on the application's site/)
  // PDFs named after the person, as the app makes them now.
  assert.equal(await verdict("upload", { tab: 3, ref: "cv", files: `jobs/${JOB}/Amara Okafor CV.pdf` }, await applyIn(3)), true)
})

test("an approval allows one submit click", async () => {
  await approvedSession("once")
  const click = (ref, sessionID = "once") => verdict("click", { tab: 3, ref }, sessionID)
  assert.match(await click("add"), /Only the submit click/)
  assert.equal(await click("submit"), true)
  for (const ref of ["submit", "applyform", "icon"]) assert.match(await click(ref), /already used/)
  // Two clicks at once: one goes through.
  await approvedSession("twice")
  const both = await Promise.all([click("submit", "twice"), click("applyform", "twice")])
  assert.equal(both.filter((v) => v === true).length, 1, JSON.stringify(both))
  // A new approval allows one more.
  await opens("once", 3)
  SESSIONS.once.metadata.submitAllowed = false
  assert.equal(await verdict("status", {}, "once"), true)
  SESSIONS.once.metadata.submitAllowed = true
  assert.equal(await click("submit"), true)
})

test("an approval lets only a clear submit button through", async () => {
  await approvedSession("clear")
  const click = (ref, id = "clear") => verdict("click", { tab: 3, ref }, id)
  for (const ref of ["icon", "next", "nextjs", "review", "arrow", "odd", "box", "savedraft", "withdraw", "subnext", "linkedin", "confirmonly", "agree", "away", "applynow", "postulerlink", "signin", "name", "option"])
    assert.match(await click(ref), /Only the submit click/, ref)
  // None of those used the approval up.
  assert.equal(await click("submit"), true)
  for (const ref of ["finishapp", "applyform", "submitdiv", "absenden", "enviar", "wyslij", "gonder", "bevestig", "postuler"]) {
    await approvedSession(`clear ${ref}`)
    assert.equal(await click(ref, `clear ${ref}`), true, ref)
  }
})

test("nothing can be changed once approved", async () => {
  await approvedSession("closed")
  for (const [tool, input] of [["fill", { ref: "name", value: "x" }], ["type", { ref: "name", text: "x" }], ["select", { ref: "level", values: "x" }], ["press", { key: "Tab" }], ["hover", { ref: "name" }], ["upload", { ref: "cv", files: `jobs/${JOB}/cv.pdf` }], ["navigate", { url: APPLY }], ["navigate", { action: "back" }]])
    assert.match(await verdict(tool, { tab: 3, ...input }, "closed"), /approved as it is/, tool)
})

test("dialogs are accepted one at a time, and only once approved", async () => {
  const waiting = await applyIn(3)
  assert.match(await verdict("dialog", { tab: 3, action: "accept" }, waiting), /could send/)
  assert.equal(await verdict("dialog", { tab: 3, action: "dismiss" }, waiting), true)
  assert.match(await verdict("dialog", { tab: 3, auto: "accept" }, waiting), /each dialog on its own/)
  await approvedSession("dialogs")
  const accept = (more) => verdict("dialog", { tab: 3, action: "accept", ...more }, "dialogs")
  assert.match(await accept(), /submit button first/)
  assert.equal(await verdict("click", { tab: 3, ref: "submit" }, "dialogs"), true)
  assert.match(await accept({ promptText: "Yes" }), /without typing/)
  assert.match(await accept({ auto: "accept" }), /each dialog on its own/)
  assert.equal(await accept(), true)
  assert.match(await accept(), /already accepted/)
})

test("the browser stays shut without the app's metadata", async () => {
  assert.match(await verdict("snapshot", { tab: 1 }, "none"), /only available in an application session/)
})

// The verdict on a file-writing tool.
const edit = async (tool, input, sessionID) => {
  try {
    await hooks["execute.before"]({ tool, input, sessionID, id: "call" })
    return true
  } catch (e) {
    return e.message
  }
}

test("an applying session writes only its own job's record", async () => {
  // A renamed folder with spaces and brackets is still a job.
  assert.equal(await edit("edit", { filePath: "jobs/Acme Data Analyst (2)/application.json" }, "applyA"), true)
  assert.equal(await edit("write", { filePath: join(dir, "jobs", "Acme Data Analyst (2)", "application.json") }, "applyA"), true)
  for (const filePath of [
    "jobs/JobB/application.json",
    join(dir, "jobs", "JobB", "application.json"),
    "jobs/Acme Data Analyst (2)/../JobB/application.json",
    "jobs/Acme Data Analyst (2)/job.json",
    "answers.json",
  ])
    for (const tool of ["edit", "write", "multiedit"]) assert.match(await edit(tool, { filePath }, "applyA"), /Write only jobs\/Acme Data Analyst \(2\)\/application\.json/, `${tool} ${filePath}`)
  assert.match(await edit("patch", { patchText: "*** Update File: jobs/JobB/application.json" }, "applyA"), /Write only/)

  // GPT models have only the patch tool: the record may be written with it, and nothing else touched.
  const own = "jobs/Acme Data Analyst (2)/application.json"
  const patch = (...lines) => edit("patch", { patchText: ["*** Begin Patch", ...lines, "*** End Patch"].join("\n") }, "applyA")
  assert.equal(await patch(`*** Add File: ${own}`, '+{ "state": "filled" }'), true)
  assert.equal(await patch(`*** Add File: ${join(dir, own)}`, "+{}"), true)
  assert.equal(await patch(`*** Update File: ${own}`, "@@", '-  "state": "filled"', '+  "state": "submitted"', "*** End of File"), true)
  assert.equal(await patch(`*** Add File: ${own}`, "+*** Delete File: answers.json"), true, "words in the record are only words")
  for (const lines of [
    [`*** Add File: ${own}`, "+{}", "*** Add File: answers.json", "+[]"],
    [`*** Add File: ${own}`, "+{}", "*** Delete File: cv.md"],
    [`*** Delete File: ${own}`],
    [`*** Update File: ${own}`, "*** Move to: answers.json", "@@", "-a", "+b"],
    [`*** Update File: ${own}`, "  *** Move to: answers.json"],
    ["*** Environment ID: other", `*** Add File: ${own}`, "+{}"],
    [`*** Add File: ${own}`, "+{}\r*** Delete File: cv.md"],
    [`*** Add File: ${own}`, "+{}\u2028*** Delete File: cv.md"],
    ["*** Add File: jobs/Acme Data Analyst (2)/../JobB/application.json", "+{}"],
    ["*** Add File: jobs/Acme Data Analyst (2)/cv.json", "+{}"],
    ["*** add file: answers.json", "+[]"],
    [],
  ])
    assert.match(await patch(...lines), /Write only/, lines.join(" / "))
  for (const input of [{}, { patchText: 1 }, { patchText: "" }, { patch: `*** Add File: ${own}` }]) assert.match(await edit("patch", input, "applyA"), /Write only/)
  // A session the gate cannot read is refused.
  assert.match(await edit("write", { filePath: "x.json" }, "missing"), /Could not check/)
})

test("files are read only in the data folder", async () => {
  SESSIONS.reader = { metadata: { kind: "chat" }, location: { directory: dir } }
  for (const [tool, input] of [
    ["read", { path: "cv.md" }],
    ["read", { path: join(dir, "Documents", "..odd name.txt") }],
    ["read", { path: dir }],
    ["grep", { pattern: "SQL" }],
    ["glob", { pattern: "**/*.json", path: "jobs" }],
  ])
    assert.equal(await edit(tool, input, "reader"), true, JSON.stringify(input))
  for (const path of ["../chats/a.json", join(dir, "../chats/a.json"), "jobs/../../chats", "..", "/", "~", "~/.ssh/id", `${dir}-other/x`, 7])
    for (const tool of ["read", "grep", "glob", "list"]) assert.match(await edit(tool, { path }, "reader"), /Read only files/, `${tool} ${path}`)
  assert.match(await edit("read", { filePath: "../chats/a.json" }, "reader"), /Read only files/)
  assert.match(await edit("read", { path: "cv.md" }, "missing"), /Read only files/)
  const link = join(dir, "outside")
  symlinkSync(tmpdir(), link, "junction")
  assert.match(await edit("read", { path: link }, "reader"), /Read only files/)
  assert.match(await edit("opencode_worktree_remove", {}, "applyA"), /Worktree tools/)
  assert.deepEqual(Object.keys(tools).filter((id) => id.includes("worktree")), [], "and no agent is offered them")
})

test("a write names its file by path or filePath, never two files", async () => {
  const own = `jobs/${JOB}/application.json`
  for (const tool of ["edit", "write", "multiedit"]) {
    for (const input of [{ path: own }, { filePath: own }, { path: own, filePath: own }, { path: join(dir, own) }]) assert.equal(await edit(tool, input, "applyA"), true, `${tool} ${JSON.stringify(input)}`)
    for (const input of [
      { path: "answers.json" },
      { path: `jobs/${JOB}/../JobB/application.json` },
      { path: own, filePath: "answers.json" },
      { path: "answers.json", filePath: own },
      { path: null, filePath: own },
      { path: own, filePath: "" },
      { path: [own] },
      { path: `${own}\0.txt` },
      { path: "" },
      {},
    ])
      assert.match(await edit(tool, input, "applyA"), /Write only/, `${tool} ${JSON.stringify(input)}`)
  }
})

test("every other session writes only the files its kind writes", async () => {
  const job = "jobs/Acme Data Analyst (2)"
  const WRITES = {
    score: [`${job}/score.json`, `${job}/Job posting.txt`],
    prepare: [`${job}/cv.json`, `${job}/letter.json`, join(dir, job, "verify.json")],
    import: ["App files/cv.tidy.txt", "App files/profile.suggested.json"],
    sources: ["App files/sources.json"],
    find: ["App files/browse-found.json", "App files/browse-found-3.json"],
    chat: ["App files/chat-action.json", "Documents/Interview notes.md", "Documents/CV.txt"],
  }
  const never = ["cv.md", "answers.json", "profile.json", `${job}/job.json`, `${job}/application.json`, "jobs/Other/score.json", "Documents/sub/x.md", "Documents/../cv.md", "App files/known-jobs.json"]
  for (const [kind, files] of Object.entries(WRITES)) {
    const id = `${kind}Writer`
    SESSIONS[id] = { metadata: { jobID: "Acme Data Analyst (2)", kind }, location: { directory: dir } }
    for (const filePath of files) {
      assert.equal(await edit("write", { filePath }, id), true, `${kind} ${filePath}`)
      assert.equal(await edit("patch", { patchText: `*** Update File: ${filePath}` }, id), true, `${kind} patch ${filePath}`)
    }
    for (const filePath of never) {
      assert.match(await edit("edit", { filePath }, id), /Write only/, `${kind} ${filePath}`)
      assert.match(await edit("patch", { patchText: `*** Add File: ${files[0]}\n+{}\n*** Add File: ${filePath}\n+{}` }, id), /Write only/, `${kind} patch ${filePath}`)
    }
  }
  assert.match(await edit("write", { filePath: `${job}/score.json` }, "prepareWriter"), /Write only jobs\/Acme Data Analyst \(2\)\/cv\.json/)
  // A job file needs a job folder that is one.
  SESSIONS.dottedScore = { metadata: { jobID: "..", kind: "score" }, location: { directory: dir } }
  assert.match(await edit("write", { filePath: "jobs/../score.json" }, "dottedScore"), /Write only/)
  // A session of no kind the app makes writes nothing.
  SESSIONS.odd = { metadata: { kind: "constructor" }, location: { directory: dir } }
  for (const id of ["none", "odd"]) assert.match(await edit("write", { filePath: "cv.md" }, id), /writes no files/, id)
})

test("job ids follow the app's folder rule", async () => {
  SESSIONS.renamed = { metadata: { jobID: "Acme Data Analyst (2)", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  SESSIONS.dotted = { metadata: { jobID: "..", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  SESSIONS.slashed = { metadata: { jobID: "a/b", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  assert.equal(await verdict("status", {}, "renamed"), true)
  assert.match(await verdict("status", {}, "dotted"), /only available in an application session/)
  assert.match(await verdict("status", {}, "slashed"), /only available in an application session/)
})

// Job site logins.

const fills = () => (existsSync(FILLS) ? readFileSync(FILLS, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l)) : [])
// site_password's answer, or the reason it refused.
const sitePassword = async (input, sessionID) => {
  sessionID ??= await applyIn(input.tab)
  try {
    return (await tools.site_password.execute(input, { sessionID })).content
  } catch (e) {
    return `refused: ${e.message}`
  }
}

test("password fields are not typed into by the agent", async () => {
  const apply = async (tool, input) => verdict(tool, input, await applyIn(3))
  assert.match(await apply("fill", { tab: 3, ref: "pw", value: "hunter2" }), /site_password/)
  assert.match(await apply("fill", { tab: 3, fields: [{ ref: "email", value: "a@b.c" }, { ref: "pw", value: "hunter2" }] }), /site_password/)
  assert.match(await apply("type", { tab: 3, ref: "pw", text: "hunter2" }), /site_password/)
  assert.equal(await apply("fill", { tab: 3, ref: "email", value: "amara@example.com" }), true)
  assert.equal(await apply("fill", { tab: 3, fields: [{ ref: "name", value: "Amara" }, { ref: "email", value: "a@b.c" }] }), true)
  assert.match(await apply("fill", { tab: 3, fields: [{ ref: "email", selector: "#pw", value: "x" }] }), /not both/)
  assert.match(await apply("fill", { tab: 3, ref: "pw", fields: [], value: "x" }), /site_password/)
})

test("a sign-in or new-account button may be clicked before approval, an application's submit may not", async () => {
  const apply = async (input) => verdict("click", input, await applyIn(3))
  assert.equal(await apply({ tab: 3, ref: "signin" }), true)
  assert.equal(await apply({ tab: 3, ref: "create" }), true)
  assert.match(await apply({ tab: 3, ref: "applypw" }), /would send the application, or might/)
  assert.match(await apply({ tab: 3, ref: "plainsignin" }), /would send the application, or might/)
  assert.match(await apply({ tab: 3, ref: "submit" }), /would send the application, or might/)
  assert.match(await apply({ tab: 3, ref: "registercv" }), /would send the application, or might/)
  assert.match(await apply({ tab: 3, ref: "hidden" }), /would send the application, or might/)
})

test("site_password exists only with the app's logins, and only for applying", async () => {
  assert.equal(typeof tools.site_password?.execute, "function")
  assert.equal(tools.site_password.options.permission, "site_password")
  assert.match(await sitePassword({ tab: 3, ref: "pw" }, "find"), /refused: Passwords are only filled in an application session/)
  assert.match(await sitePassword({ tab: 3, ref: "pw" }, "none"), /refused: Passwords are only filled/)
  await approvedSession("approvedPw")
  assert.match(await sitePassword({ tab: 3, ref: "pw" }, "approvedPw"), /refused: The form was approved/)
  assert.match(await sitePassword({ tab: 9, ref: "pw" }, await applyIn(3)), /refused: This is not the tab you opened/)
  assert.match(await sitePassword({ tab: 7, ref: "pw" }), /refused: This tab is not on the application's site/)
  assert.match(await sitePassword({ tab: 2, ref: "inbox" }), /refused: This tab is not on the application's site/)
  assert.match(await sitePassword({ tab: 3, ref: "email" }), /refused: That is not a password field/)
  assert.match(await sitePassword({ tab: 3, ref: "pwlabel" }), /refused: That is not a password field/)
  // An http page of an https site is refused.
  assert.match(await sitePassword({ tab: 10, ref: "pw", username: "a@b.c" }), /refused: This tab is not on the application's site/)
  assert.match(await sitePassword({ tab: 3, ref: "pw", selector: "#pw" }), /refused: Name the password field by ref or by selector/)
  assert.equal(fills().length, 0)
})

const PAGE3 = APPLY

test("a new account gets a saved password the agent never sees", async () => {
  setStore({})
  rmSync(FILLS, { force: true })
  // Without a username nothing is made.
  assert.match(await sitePassword({ tab: 3, ref: "pw" }), /refused: No login is saved for acme\.example\. To create an account/)
  assert.equal(store().items.length, 0)
  const made = await sitePassword({ tab: 3, ref: "pw", username: "amara@example.com" })
  assert.match(made, /Made a new password for acme\.example, saved it/)
  const [item] = store().items
  // Named for the person to find: the company and the host, the sign-in page, and the application it came from.
  assert.equal(item.title, "Acme Ltd · acme.example")
  assert.equal(item.username, "amara@example.com")
  assert.equal(item.url, PAGE3)
  assert.match(item.notes, /^Account made by J\*b Assist on \d{4}-\d{2}-\d{2} while applying for Data Analyst at Acme Ltd\.\nApplication: https:\/\/acme\.example\/apply$/)
  assert.ok(!made.includes(item.password), "the answer holds the password")
  assert.match(await sitePassword({ tab: 9, ref: "pw", username: "-" }), /Filled the saved password for acme\.example/)
  rmSync(FILLS, { force: true })
  // "Confirm password" gets the same one, and nothing new is saved.
  const again = await sitePassword({ tab: 3, ref: "pw", username: "amara@example.com" })
  assert.match(again, /Filled the saved password for acme\.example\. Its username is amara@example\.com/)
  assert.ok(!again.includes(item.password))
  assert.equal(store().items.length, 1)
  assert.deepEqual(fills(), [{ tab: 3, value: item.password, ref: "pw" }])
})

test("password and confirm called together make one login", async () => {
  setStore({})
  rmSync(FILLS, { force: true })
  const both = await Promise.all([1, 2].map(() => sitePassword({ tab: 3, ref: "pw", username: "amara@example.com" })))
  assert.equal(store().items.length, 1, JSON.stringify(both))
  assert.equal(new Set(fills().map((f) => f.value)).size, 1)
  assert.match(await sitePassword({ tab: 8, ref: "pw", username: "-" }), /refused: Pass the username exactly/)
})

test("a saved login signs in on its host or its www twin, never a parent domain, and a locked store unlocks with the app's key", async () => {
  setStore({ locked: true, items: [{ title: "acme.example", username: "me@example.com", password: "s3cret-Pass!", url: "https://acme.example" }] })
  rmSync(FILLS, { force: true })
  const answer = await sitePassword({ tab: 9, ref: "pw" })
  assert.match(answer, /Filled the saved password for acme\.example\. Its username is me@example\.com/)
  assert.ok(!answer.includes("s3cret-Pass!"))
  assert.equal(store().locked, false)
  assert.deepEqual(fills(), [{ tab: 9, value: "s3cret-Pass!", ref: "pw" }])
  // login.acme.example is another host: acme.example's login is not used there (on Workday it would be every employer's),
  // whether the person saved it or the assistant made it.
  rmSync(FILLS, { force: true })
  assert.match(await sitePassword({ tab: 8, ref: "pw" }), /refused: No login is saved for login\.acme\.example/)
  setStore({ items: [{ title: "Acme · acme.example", username: "a", password: "made" }, { title: "Other · xlogin.acme.example", username: "c", password: "x" }] })
  assert.match(await sitePassword({ tab: 8, ref: "pw" }), /refused: No login is saved for login\.acme\.example/)
  // The person's own login comes before one the assistant made.
  setStore({ items: [{ title: "Acme · acme.example", username: "a", password: "made" }, { title: "acme.example", username: "me", password: "mine" }] })
  assert.match(await sitePassword({ tab: 9, ref: "pw" }), /Its username is me:/)
  assert.equal(fills()[0].value, "mine")
  rmSync(FILLS, { force: true })
  setStore({ items: [{ title: "acme.example", username: "a", password: "site" }, { title: "login.acme.example", username: "b", password: "host" }] })
  assert.match(await sitePassword({ tab: 8, ref: "pw" }), /for login\.acme\.example\. Its username is b/)
  assert.equal(fills()[0].value, "host")
  // A wrong key fails without filling anything.
  setStore({ locked: true, key: "another-key", items: [{ title: "acme.example", username: "a", password: "x" }] })
  rmSync(FILLS, { force: true })
  assert.match(await sitePassword({ tab: 3, ref: "pw" }), /refused: The job site logins could not be unlocked/)
  assert.equal(fills().length, 0)
})
