// The gate without a browser: `node --test tests/gate/gate.test.mjs`. The plugin runs as OpenCode loads it, with a
// fake OpenCode context and a fake Browse (fake-browse.mjs) that runs the gate's own page script on small fake pages.

import { test } from "node:test"
import assert from "node:assert/strict"
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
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
await gate.setup({
  mcp: { transform: async (f) => f({ get: (name) => (name === "browse" ? { command: [FAKE], environment: { FAKE_BROWSE_PAGES: join(dir, "pages.json"), FAKE_BROWSE_FILLS: FILLS } } : undefined) }) },
  session: { get: async ({ sessionID }) => SESSIONS[sessionID] },
  tool: { hook: async (name, f) => (hooks[name] = f), transform: async (f) => f({ add: (tool) => (tools[tool.name] = tool) }) },
})
const SESSIONS = {
  find: { metadata: { kind: "find", hosts: ["jobboard.example", "indeed.com"] }, location: { directory: dir } },
  web: { metadata: { kind: "find", hosts: [] }, location: { directory: dir } },
  find2: { metadata: { kind: "find", hosts: ["jobboard.example"] }, location: { directory: dir } },
  none: { metadata: {}, location: { directory: dir } },
  applyA: { metadata: { jobID: JOB, applyUrl: APPLY, company: "Acme · Ltd\n", role: "Data Analyst", submitAllowed: false }, location: { directory: dir } },
}
// An applying session the person approved.
const approvedSession = (id) => (SESSIONS[id] = { metadata: { jobID: JOB, applyUrl: APPLY, submitAllowed: true }, location: { directory: dir } })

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
  assert.deepEqual(await list("applyA"), [3, 6])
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
  for (const [sessionID, tab, ref] of [["find", 1, "title"], ["applyA", 3, "add"]]) {
    assert.equal(await verdict("click", { tab, ref, timeout: 5000 }, sessionID), true)
    for (const extra of [{ x: 1, y: 1 }, { position: { x: 1, y: 1 } }, { force: true }, { modifiers: ["Meta"] }, { clickCount: 2 }, { button: "middle" }])
      assert.match(await verdict("click", { tab, ref, ...extra }, sessionID), /by ref or selector only/, JSON.stringify(extra))
    assert.match(await verdict("click", { tab, x: 10, y: 10 }, sessionID), /by ref or selector only/)
  }
})

test("applying stays in tabs on the application's site", async () => {
  const apply = (tool, input) => verdict(tool, input, "applyA")
  for (const tab of [3, 6, "blank"]) assert.equal(await apply("snapshot", { tab }), true, String(tab))
  assert.match(await apply("snapshot", { tab: 7 }), /not on the application's site/)
  for (const tab of [1, 2, 4, 99]) assert.match(await apply("snapshot", { tab }), /not on the application's site/, String(tab))
  assert.match(await apply("click", { tab: 2, ref: "inbox" }), /not on the application's site/)
  assert.match(await apply("fill", { tab: 2, selector: "#q", value: "x" }), /not on the application's site/)
  assert.match(await apply("navigate", { tab: 2, url: APPLY }), /not on the application's site/)
  assert.equal(await apply("navigate", { url: APPLY }), true)
  assert.match(await apply("tabs", { action: "close", tab: 2 }), /not on the application's site/)
  assert.equal(await apply("tabs", { action: "close", tab: 3 }), true)
  // The person can always be handed a tab.
  assert.equal(await apply("handoff", { tab: 2 }), true)
  assert.equal(await apply("status", {}), true)
})

test("a popup over the page can be dismissed, and nothing is clicked behind it", async () => {
  const apply = (tool, input) => verdict(tool, input, "applyA")
  // Browse itself says the popup is there, so the look is let through.
  assert.equal(await apply("snapshot", { tab: 14 }), true)
  assert.equal(await apply("press", { tab: 14, key: "Escape" }), true)
  assert.match(await apply("click", { tab: 14, ref: "next" }), /Could not check/)
  assert.match(await apply("press", { tab: 15, key: "Escape" }), /not on the application's site/)
})

test("a call names one target", async () => {
  for (const tool of ["click", "upload", "type"])
    assert.match(await verdict(tool, { tab: 3, ref: "name", selector: "button[type=submit]", files: `jobs/${JOB}/cv.pdf`, text: "x" }, "applyA"), /not both/, tool)
})

test("controls that send are found", async () => {
  for (const ref of ["submit", "icon", "golabel", "applylink", "submitdiv"])
    assert.match(await verdict("click", { tab: 3, ref }, "applyA"), /has not approved/, ref)
  for (const ref of ["name", "add", "next", "attach"]) assert.equal(await verdict("click", { tab: 3, ref }, "applyA"), true, ref)
})

test("controls that send are found in other languages, and in any one label", async () => {
  for (const ref of ["absenden", "enviar", "wyslij", "gonder", "bevestig", "postuler", "long"])
    assert.match(await verdict("click", { tab: 3, ref }, "applyA"), /has not approved/, ref)
  for (const ref of ["postulerlink", "weiter"]) assert.equal(await verdict("click", { tab: 3, ref }, "applyA"), true, ref)
})

test("files go to a file field", async () => {
  const files = `jobs/${JOB}/cv.pdf`
  for (const ref of ["cv", "cvlabel", "attach", "applycv"]) assert.equal(await verdict("upload", { tab: 3, ref, files }, "applyA"), true, ref)
  for (const ref of ["submit", "golabel", "apply"]) assert.match(await verdict("upload", { tab: 3, ref, files }, "applyA"), /sends the application/, ref)
  assert.match(await verdict("upload", { tab: 3, files }, "applyA"), /by ref or selector/)
  assert.match(await verdict("upload", { tab: 2, ref: "inbox", files }, "applyA"), /not on the application's site/)
  // PDFs named after the person, as the app makes them now.
  assert.equal(await verdict("upload", { tab: 3, ref: "cv", files: `jobs/${JOB}/Amara Okafor CV.pdf` }, "applyA"), true)
})

test("an approval allows one submit click", async () => {
  approvedSession("once")
  const click = (ref, sessionID = "once") => verdict("click", { tab: 3, ref }, sessionID)
  assert.match(await click("add"), /Only the submit click/)
  assert.equal(await click("submit"), true)
  assert.match(await click("submit"), /already used/)
  assert.match(await click("icon"), /already used/)
  // Two clicks at once: one goes through.
  approvedSession("twice")
  const both = await Promise.all([click("submit", "twice"), click("icon", "twice")])
  assert.equal(both.filter((v) => v === true).length, 1, JSON.stringify(both))
  // A new approval allows one more.
  SESSIONS.once.metadata.submitAllowed = false
  assert.equal(await verdict("status", {}, "once"), true)
  SESSIONS.once.metadata.submitAllowed = true
  assert.equal(await click("submit"), true)
})

test("dialogs are accepted one at a time, and only once approved", async () => {
  approvedSession("dialogs")
  assert.match(await verdict("dialog", { tab: 3, action: "accept" }, "applyA"), /could send/)
  assert.equal(await verdict("dialog", { tab: 3, action: "dismiss" }, "applyA"), true)
  assert.equal(await verdict("dialog", { tab: 3, action: "accept" }, "dialogs"), true)
  for (const id of ["applyA", "dialogs"]) assert.match(await verdict("dialog", { tab: 3, auto: "accept" }, id), /each dialog on its own/, id)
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
const sitePassword = async (input, sessionID = "applyA") => {
  try {
    return (await tools.site_password.execute(input, { sessionID })).content
  } catch (e) {
    return `refused: ${e.message}`
  }
}

test("password fields are not typed into by the agent", async () => {
  const apply = (tool, input) => verdict(tool, input, "applyA")
  assert.match(await apply("fill", { tab: 3, ref: "pw", value: "hunter2" }), /site_password/)
  assert.match(await apply("fill", { tab: 3, fields: [{ ref: "email", value: "a@b.c" }, { ref: "pw", value: "hunter2" }] }), /site_password/)
  assert.match(await apply("type", { tab: 3, ref: "pw", text: "hunter2" }), /site_password/)
  assert.equal(await apply("fill", { tab: 3, ref: "email", value: "amara@example.com" }), true)
  assert.equal(await apply("fill", { tab: 3, fields: [{ ref: "name", value: "Amara" }, { ref: "email", value: "a@b.c" }] }), true)
  assert.match(await apply("fill", { tab: 3, fields: [{ ref: "email", selector: "#pw", value: "x" }] }), /not both/)
  assert.match(await apply("fill", { tab: 3, ref: "pw", fields: [], value: "x" }), /site_password/)
})

test("a sign-in or new-account button may be clicked before approval, an application's submit may not", async () => {
  const apply = (input) => verdict("click", input, "applyA")
  assert.equal(await apply({ tab: 3, ref: "signin" }), true)
  assert.equal(await apply({ tab: 3, ref: "create" }), true)
  assert.match(await apply({ tab: 3, ref: "applypw" }), /would send the application/)
  assert.match(await apply({ tab: 3, ref: "plainsignin" }), /would send the application/)
  assert.match(await apply({ tab: 3, ref: "submit" }), /would send the application/)
  assert.match(await apply({ tab: 3, ref: "registercv" }), /would send the application/)
  assert.match(await apply({ tab: 3, ref: "hidden" }), /would send the application/)
})

test("site_password exists only with the app's logins, and only for applying", async () => {
  assert.equal(typeof tools.site_password?.execute, "function")
  assert.equal(tools.site_password.options.permission, "site_password")
  assert.match(await sitePassword({ tab: 3, ref: "pw" }, "find"), /refused: Passwords are only filled in an application session/)
  assert.match(await sitePassword({ tab: 3, ref: "pw" }, "none"), /refused: Passwords are only filled/)
  approvedSession("approvedPw")
  assert.match(await sitePassword({ tab: 3, ref: "pw" }, "approvedPw"), /refused: The form was approved/)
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
