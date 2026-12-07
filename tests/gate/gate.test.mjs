// The gate without a browser: `node --test tests/gate/gate.test.mjs`. The plugin runs as OpenCode loads it, with a
// fake OpenCode context and a fake Browse (fake-browse.mjs) that runs the gate's own page script on small fake pages.

import { test } from "node:test"
import assert from "node:assert/strict"
import { chmodSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"
import gate from "../../opencode-config/plugins/submit-gate.js"

const FAKE = fileURLToPath(new URL("./fake-browse.mjs", import.meta.url))
chmodSync(FAKE, 0o755)

const RESULTS = "https://www.linkedin.com/jobs/search/?keywords=Data%20Analyst"
const APPLY = "https://acme.example/apply"
const button = (text, attrs = {}) => ({ tag: "button", text, attrs: { type: "button", ...attrs } })
const PAGES = {
  1: {
    url: RESULTS,
    ids: { "save-lbl": "Save job" },
    elements: {
      // Clicks a search needs.
      title: { tag: "a", text: "Data Analyst", attrs: { href: "/jobs/view/123/" } },
      company: { tag: "a", text: "Acme", attrs: { href: "https://www.linkedin.com/company/acme/" } },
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
      plain: { tag: "a", text: "Data Analyst", attrs: { href: "http://www.linkedin.com/jobs/view/123/" } },
    },
  },
  2: { url: "https://mail.google.com/mail/u/0/#inbox", elements: { inbox: { tag: "a", text: "Inbox", attrs: { href: "#inbox" } } } },
  blank: { url: "about:blank", elements: {} },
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
    },
  },
  // The same site under another host name, and another company's site.
  6: { url: APPLY.replace("://", "://www."), elements: {} },
  7: { url: "https://other.example/apply", elements: {} },
  4: { url: APPLY.replace("https:", "http:"), elements: {} },
}

const dir = mkdtempSync(join(tmpdir(), "jsa-gate-"))
const JOB = "Acme Data Analyst (2)"
mkdirSync(join(dir, "jobs", JOB), { recursive: true })
writeFileSync(join(dir, "jobs", JOB, "cv.pdf"), "%PDF-1.4\n")
writeFileSync(join(dir, "jobs", JOB, "Amara Okafor CV.pdf"), "%PDF-1.4\n")
writeFileSync(join(dir, "pages.json"), JSON.stringify(PAGES))
const hooks = {}
await gate.setup({
  mcp: { transform: async (f) => f({ get: (name) => (name === "browse" ? { command: [FAKE], environment: { FAKE_BROWSE_PAGES: join(dir, "pages.json") } } : undefined) }) },
  session: { get: async ({ sessionID }) => SESSIONS[sessionID] },
  tool: { hook: async (name, f) => (hooks[name] = f) },
})
const SESSIONS = {
  find: { metadata: { kind: "find", hosts: ["linkedin.com", "indeed.com"] }, location: { directory: dir } },
  none: { metadata: {}, location: { directory: dir } },
  applyA: { metadata: { jobID: JOB, applyUrl: APPLY, submitAllowed: false }, location: { directory: dir } },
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

test("only the job sites' own tabs can be closed", async () => {
  await allowed("tabs", { action: "close", tab: 1 })
  await allowed("tabs", { action: "close", tab: "blank" })
  await refused("tabs", { action: "close", tab: 2 })
  await refused("tabs", { action: "close", tabs: [1, 2] })
  await refused("tabs", { action: "close", group: "anything" })
  await refused("tabs", { action: "close" })
  await refused("tabs", { action: "select", tab: 2 })
})

test("every tabs call with an address is checked", async () => {
  await refused("tabs", { url: "https://evil.example" }, /https addresses on the job sites/)
  await refused("tabs", { action: "list", url: "https://evil.example" })
  await refused("tabs", { action: "new", url: "http://www.linkedin.com/jobs" })
  await allowed("tabs", { action: "new", url: "https://uk.indeed.com/jobs?q=x" })
  await allowed("tabs", { action: "new" })
})

test("navigating cannot leave the job sites", async () => {
  await allowed("navigate", { url: RESULTS })
  await allowed("navigate", { tab: 1, url: "https://www.linkedin.com/jobs/view/1/" })
  await allowed("navigate", { tab: "blank", url: RESULTS })
  await allowed("navigate", { tab: 1, action: "reload" })
  await refused("navigate", { tab: 1, action: "back" })
  await refused("navigate", { tab: 1, action: "forward" })
  await refused("navigate", { action: "back" })
  await refused("navigate", { tab: 2, url: RESULTS }, /not on a job site/)
  await refused("navigate", { tab: 2, action: "reload" })
  await refused("navigate", { tab: 1, url: "https://evil.example" })
})

test("clicks on links that leave the job sites are refused", async () => {
  await refused("click", { tab: 1, ref: "external" }, /leads off the job sites/)
  await refused("click", { tab: 1, ref: "script" }, /leads off/)
  await refused("click", { tab: 1, ref: "inner" }, /evil\.example/)
  await refused("click", { tab: 2, ref: "inbox" }, /not on a job site/)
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
  await refused("click", { tab: 1, ref: "plain" }, /leads off/)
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

test("a call names one target", async () => {
  for (const tool of ["click", "upload", "type"])
    assert.match(await verdict(tool, { tab: 3, ref: "name", selector: "button[type=submit]", files: `jobs/${JOB}/cv.pdf`, text: "x" }, "applyA"), /not both/, tool)
})

test("controls that send are found", async () => {
  for (const ref of ["submit", "icon", "golabel", "applylink", "submitdiv"])
    assert.match(await verdict("click", { tab: 3, ref }, "applyA"), /has not approved/, ref)
  for (const ref of ["name", "add", "next", "attach"]) assert.equal(await verdict("click", { tab: 3, ref }, "applyA"), true, ref)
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
  // Sessions that are not applying are left to their own permissions, including scoring and preparing, which name a job.
  assert.equal(await edit("edit", { filePath: "cv.md" }, "none"), true)
  for (const id of ["score", "prepare"]) {
    SESSIONS[id] = { metadata: { jobID: "Acme Data Analyst (2)", kind: id }, location: { directory: dir } }
    assert.equal(await edit("write", { filePath: "jobs/Acme Data Analyst (2)/score.json" }, id), true, id)
    assert.equal(await edit("patch", { patchText: "*** Update File: jobs/Acme Data Analyst (2)/cv.json" }, id), true, id)
  }
  // A session the gate cannot read is refused.
  assert.match(await edit("write", { filePath: "x.json" }, "missing"), /Could not check/)
})

test("job ids follow the app's folder rule", async () => {
  SESSIONS.renamed = { metadata: { jobID: "Acme Data Analyst (2)", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  SESSIONS.dotted = { metadata: { jobID: "..", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  SESSIONS.slashed = { metadata: { jobID: "a/b", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  assert.equal(await verdict("status", {}, "renamed"), true)
  assert.match(await verdict("status", {}, "dotted"), /only available in an application session/)
  assert.match(await verdict("status", {}, "slashed"), /only available in an application session/)
})
