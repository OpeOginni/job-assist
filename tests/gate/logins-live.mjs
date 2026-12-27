// The job site logins against the real Deadbolt and the real Browse relay, without a model: the submit gate's
// `site_password` tool makes an account on the local /account form, then signs in on /signin, and the passwords that
// reach the server are the ones in the vault. Nothing here touches an employer's site or the person's own Deadbolt.
//
//   node tests/gate/logins-live.mjs
//
// Needs Browse with its extension connected (it opens one tab on 127.0.0.1 and closes it). Uses
// sidecars/<target>/deadbolt and browse, or JSA_DEADBOLT_BIN and JSA_BROWSE_BIN. Deadbolt runs on a store in a fresh
// temporary folder, with a daemon of its own that is stopped at the end.

import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"
import { start } from "./server.js"
import gate from "../../opencode-config/plugins/submit-gate.js"

const repo = fileURLToPath(new URL("../..", import.meta.url))
const target = { "darwin-arm64": "aarch64-apple-darwin", "darwin-x64": "x86_64-apple-darwin", "win32-x64": "x86_64-pc-windows-msvc" }[
  `${process.platform}-${process.arch}`
]
const sidecar = (name) => {
  const exe = process.platform === "win32" ? ".exe" : ""
  const path = process.env[`JSA_${name.toUpperCase()}_BIN`] || (target && join(repo, "sidecars", target, name + exe))
  if (!path || !existsSync(path)) throw new Error(`${name} is missing: run scripts/fetch-sidecars.sh or set JSA_${name.toUpperCase()}_BIN`)
  return path
}
const DEADBOLT = sidecar("deadbolt")
const BROWSE = sidecar("browse")

const scratch = mkdtempSync(join(tmpdir(), "jsa-logins-live-"))
const env = {
  DEADBOLT_HOME: join(scratch, "deadbolt", "store"),
  XDG_CONFIG_HOME: join(scratch, "deadbolt", "config"),
  XDG_STATE_HOME: join(scratch, "deadbolt", "state"),
  DEADBOLT_NO_UI: "1",
  DEADBOLT_NO_UPDATE_CHECK: "1",
}
const key = join(scratch, "deadbolt", "key")
const deadbolt = (args, input) => {
  const e = { ...process.env, ...env }
  delete e.DEADBOLT_PASSPHRASE
  return execFileSync(DEADBOLT, args, { env: e, input: input === undefined ? "" : input + "\n", encoding: "utf8" })
}
// A Browse tool's answer: JSON when it prints JSON (snapshots are text).
const browse = (tool, args) => {
  const out = execFileSync(BROWSE, [tool, "--json", JSON.stringify(args)], { encoding: "utf8", timeout: 60000 })
  try {
    return JSON.parse(out)
  } catch {
    return out
  }
}

const forms = await start(0, join(scratch, "out"))
let tab
const step = (words) => console.log(`ok  ${words}`)
try {
  // The store, as logins::Logins::ensure makes it.
  const passphrase = (await import("node:crypto")).randomBytes(32).toString("hex")
  mkdirSync(join(scratch, "deadbolt"), { recursive: true })
  writeFileSync(key, passphrase, { mode: 0o600 })
  deadbolt(["init", "job-sites", "--device-name", "J*b Assist", "--json", "--passphrase-stdin"], passphrase)
  deadbolt(["lock"])
  step("made a scratch store and locked it")

  process.env.JSA_DEADBOLT = JSON.stringify({ bin: DEADBOLT, key, vault: "job-sites", env })
  const sessions = { live: { metadata: { jobID: "Live", applyUrl: `${forms.url}/account`, company: "Acme", role: "Data Analyst", submitAllowed: false }, location: { directory: scratch } } }
  const hooks = {}
  const tools = {}
  await gate.setup({
    mcp: { transform: async (f) => f({ get: (name) => (name === "browse" ? { command: [BROWSE], environment: {} } : undefined) }) },
    session: { get: async ({ sessionID }) => sessions[sessionID] },
    tool: { hook: async (name, f) => (hooks[name] = f), transform: async (f) => f({ add: (t) => (tools[t.name] = t) }) },
  })
  // Browse's answer to a session opening its tab, as the gate sees it.
  const opens = (sessionID, answer) =>
    hooks["execute.after"]({ tool: "browse_navigate", input: {}, sessionID, id: "open", status: "completed", result: { content: [{ type: "text", text: JSON.stringify(answer) }] } })
  let sessionID = "live"
  const verdict = async (tool, input) => {
    try {
      await hooks["execute.before"]({ tool: `browse_${tool}`, input: { ...input }, sessionID, id: "call" })
      return true
    } catch (e) {
      return e.message
    }
  }
  const sitePassword = async (input) => (await tools.site_password.execute(input, { sessionID })).content
  const value = (selector) => browse("eval", { tab, selector, expression: "(el) => el.value" })
  const saved = (field = "password") => deadbolt(["read", `deadbolt://job-sites/${encodeURIComponent("Acme · 127.0.0.1")}/${field}`]).replace(/\n$/, "")
  const received = () => readFileSync(forms.log, "utf8").trim().split("\n").map((l) => JSON.parse(l))
  const posted = (entry, name) => entry.fields.find((f) => f.name === name)?.value
  const waitFor = async (check) => {
    for (let i = 0; i < 50; i++) {
      if (await check()) return
      await new Promise((r) => setTimeout(r, 200))
    }
    throw new Error("timed out")
  }

  // Waits until the tab shows path, loaded. Browse can be slow to settle in a fresh tab.
  const loaded = (path) =>
    waitFor(() => {
      try {
        return browse("eval", { tab, expression: "location.pathname + ' ' + document.readyState" }) === `${path} complete`
      } catch {
        return false
      }
    })

  // Create an account.
  const opened = browse("navigate", { url: `${forms.url}/account` })
  tab = opened.tab ?? opened.id
  assert.ok(tab !== undefined, `navigate gave no tab: ${JSON.stringify(opened)}`)
  await opens(sessionID, { tab })
  await loaded("/account")
  assert.equal(await verdict("fill", { tab, selector: "#email", value: "amara.okafor@example.com" }), true)
  browse("fill", { tab, selector: "#email", value: "amara.okafor@example.com" })
  assert.match(await verdict("fill", { tab, selector: "#pw", value: "hunter2" }), /site_password/)
  step("the agent's own fill is refused on the password field")
  await assert.rejects(sitePassword({ tab, selector: "#pw" }), /No login is saved for 127\.0\.0\.1/)
  const made = await sitePassword({ tab, selector: "#pw", username: "amara.okafor@example.com" })
  assert.match(made, /Made a new password for 127\.0\.0\.1/)
  const confirm = await sitePassword({ tab, selector: "#pw2", username: "amara.okafor@example.com" })
  assert.match(confirm, /Filled the saved password for 127\.0\.0\.1\. Its username is amara\.okafor@example\.com/)
  const password = saved()
  assert.ok(password.length >= 20, "a strong password was made")
  assert.ok(!made.includes(password) && !confirm.includes(password), "an answer holds the password")
  assert.equal(value("#pw"), password)
  assert.equal(value("#pw2"), password)
  // Named and described for the person to find and sign in with later.
  assert.equal(saved("url"), `${forms.url}/account`)
  assert.match(saved("notes"), new RegExp(`applying for Data Analyst at Acme\\.\\nApplication: ${forms.url}/account$`))
  step("site_password made, saved and filled the password in both fields, unlocking the store itself")
  const snapshot = JSON.stringify(browse("snapshot", { tab }))
  assert.ok(!snapshot.includes(password), "the page snapshot shows the password")
  step("Browse's snapshot does not show it")
  assert.equal(await verdict("click", { tab, selector: "button[type=submit]" }), true)
  browse("click", { tab, selector: "button[type=submit]" })
  await waitFor(() => existsSync(forms.log))
  const account = received().find((r) => r.form === "account")
  assert.equal(posted(account, "password"), password)
  assert.equal(posted(account, "confirm"), password)
  step('"Create account" went through the gate and the site got the vault\'s password')

  // Back later: sign in with it.
  await waitFor(() => browse("eval", { tab, expression: "location.pathname" }) === "/clean")
  browse("tabs", { action: "close", tab })
  const again = browse("navigate", { url: `${forms.url}/signin` })
  tab = again.tab ?? again.id
  // Another fill: its own conversation and tab.
  sessionID = "later"
  sessions.later = sessions.live
  await opens(sessionID, { tab })
  await loaded("/signin")
  browse("fill", { tab, selector: "#email", value: "amara.okafor@example.com" })
  deadbolt(["lock"])
  const signin = await sitePassword({ tab, selector: "#pw" })
  assert.match(signin, /Filled the saved password for 127\.0\.0\.1/)
  assert.equal(await verdict("click", { tab, selector: "button[type=submit]" }), true)
  browse("click", { tab, selector: "button[type=submit]" })
  await waitFor(() => received().some((r) => r.form === "signin"))
  assert.equal(posted(received().find((r) => r.form === "signin"), "password"), password)
  step("signing in again filled the same saved password")

  // The application form's own submit stays shut.
  await waitFor(() => browse("eval", { tab, expression: "location.pathname" }) === "/clean")
  assert.match(await verdict("click", { tab, selector: "button[type=submit]" }), /would send the application/)
  step("the application's Submit is still refused")
  console.log("all passed")
} finally {
  if (tab !== undefined) {
    try {
      browse("tabs", { action: "close", tab })
    } catch {}
  }
  forms.server.close()
  try {
    deadbolt(["debug", "daemon", "stop"])
  } catch {}
  rmSync(scratch, { recursive: true, force: true })
}
