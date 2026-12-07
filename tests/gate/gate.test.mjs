// The gate's find mode without a browser: `node --test tests/gate/`. The plugin runs as OpenCode loads it, with a
// fake OpenCode context and a fake Browse (fake-browse.mjs) that runs the gate's own page script on small fake pages.

import { test } from "node:test"
import assert from "node:assert/strict"
import { chmodSync, mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"
import gate from "../../opencode-config/plugins/submit-gate.js"

const FAKE = fileURLToPath(new URL("./fake-browse.mjs", import.meta.url))
chmodSync(FAKE, 0o755)

const RESULTS = "https://www.linkedin.com/jobs/search/?keywords=Data%20Analyst"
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
    },
  },
  2: { url: "https://mail.google.com/mail/u/0/#inbox", elements: { inbox: { tag: "a", text: "Inbox", attrs: { href: "#inbox" } } } },
  blank: { url: "about:blank", elements: {} },
}

const dir = mkdtempSync(join(tmpdir(), "jsa-gate-"))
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
  applyA: { metadata: { jobID: "Acme Data Analyst (2)", applyUrl: "https://acme.example/apply", submitAllowed: false }, location: { directory: dir } },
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
  // Sessions that are not applying are left to their own permissions.
  assert.equal(await edit("edit", { filePath: "cv.md" }, "none"), true)
})

test("job ids follow the app's folder rule", async () => {
  SESSIONS.renamed = { metadata: { jobID: "Acme Data Analyst (2)", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  SESSIONS.dotted = { metadata: { jobID: "..", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  SESSIONS.slashed = { metadata: { jobID: "a/b", applyUrl: "https://acme.example/apply" }, location: { directory: dir } }
  assert.equal(await verdict("status", {}, "renamed"), true)
  assert.match(await verdict("status", {}, "dotted"), /only available in an application session/)
  assert.match(await verdict("status", {}, "slashed"), /only available in an application session/)
})
