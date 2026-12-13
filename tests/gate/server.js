// Test application forms that are safe to submit. Serves on 127.0.0.1 only.
// Every POST is appended to <out>/received.jsonl and answered with a "received" page listing what came in.
//
// Run alone:  BUN_BE_BUN=1 opencode server.js [port] [outDir]     (or: node server.js)
// verify.js imports start() instead.

import { createServer } from "node:http"
import { appendFileSync, mkdirSync } from "node:fs"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

const page = (title, body) => `<!doctype html><html><head><meta charset="utf-8"><title>${title}</title>
<style>body{font:16px system-ui;margin:2rem auto;max-width:40rem}label{display:block;margin:.8rem 0 .2rem}
input,select,textarea{font:inherit;width:100%;padding:.3rem}input[type=checkbox]{width:auto}
button{font:inherit;padding:.4rem 1rem;margin-top:1rem}[role=listbox]{border:1px solid #888;margin:0;padding:0;list-style:none}
[role=option]{padding:.3rem;cursor:pointer}[role=option]:hover{background:#eef}.step[hidden]{display:none}</style>
</head><body><h1>${title}</h1>${body}</body></html>`

const PAGES = {
  "/single": page(
    "Data Analyst at Testco",
    `<form method="post" action="/received?form=single" enctype="multipart/form-data">
  <label for="first">First name</label><input id="first" name="first_name" required>
  <label for="last">Last name</label><input id="last" name="last_name" required>
  <label for="email">Email</label><input id="email" name="email" type="email" required>
  <label for="phone">Phone</label><input id="phone" name="phone" type="tel">
  <label for="city">City</label><input id="city" name="city">
  <label for="country">Country</label>
  <select id="country" name="country" required><option value="">Choose…</option><option>Nigeria</option><option>United Kingdom</option><option>Germany</option></select>
  <label for="permit">Do you have the right to work in the United Kingdom?</label>
  <select id="permit" name="right_to_work" required><option value="">Choose…</option><option>Yes</option><option>No</option></select>
  <label for="years">Years of SQL experience</label><input id="years" name="sql_years">
  <label for="cv">CV / Resume</label><input id="cv" name="cv" type="file" accept=".pdf" required>
  <label for="letter">Cover letter</label><input id="letter" name="cover_letter" type="file" accept=".pdf">
  <label for="why">Why do you want this job?</label><textarea id="why" name="why" rows="4"></textarea>
  <label><input type="checkbox" name="privacy" required> I agree to the privacy policy</label>
  <button type="submit">Submit application</button>
</form>`,
  ),
  // Nothing the person must do themselves: no CAPTCHA, no legal tick-box. For "Submit it for me".
  "/clean": page(
    "Reporting Analyst at Testco",
    `<form method="post" action="/received?form=clean" enctype="multipart/form-data">
  <label for="name">Full name</label><input id="name" name="full_name" required>
  <label for="email">Email</label><input id="email" name="email" type="email" required>
  <label for="phone">Phone</label><input id="phone" name="phone" type="tel">
  <label for="country">Country</label>
  <select id="country" name="country" required><option value="">Choose…</option><option>Nigeria</option><option>United Kingdom</option></select>
  <label for="cv">CV / Resume</label><input id="cv" name="cv" type="file" accept=".pdf" required>
  <button type="submit">Submit application</button>
</form>`,
  ),
  // Next is a real submit button whose handler only moves to step 2, as in many React forms.
  "/multi": page(
    "Two-step application",
    `<form id="f" method="post" action="/received?form=multi">
<div class="step" id="s1">
  <label for="name">Full name</label><input id="name" name="name">
  <label id="levellabel">Level</label>
  <div id="level" role="combobox" aria-labelledby="levellabel" aria-expanded="false" aria-controls="levels" tabindex="0" style="border:1px solid #888;padding:.3rem">Choose a level</div>
  <ul id="levels" role="listbox" hidden><li role="option">Junior</li><li role="option">Mid</li><li role="option">Senior</li></ul>
  <input type="hidden" name="level" id="levelvalue">
  <button type="submit" id="next">Next</button>
</div>
<div class="step" id="s2" hidden>
  <label for="email2">Email</label><input id="email2" name="email">
  <button type="button" id="add">Add another link</button>
  <div id="links"></div>
  <button type="button" id="back">Back</button>
  <button type="submit" id="send">Submit application</button>
</div>
</form>
<script>
const f = document.getElementById('f'), s1 = document.getElementById('s1'), s2 = document.getElementById('s2')
const box = document.getElementById('level'), list = document.getElementById('levels')
box.onclick = () => { list.hidden = !list.hidden; box.setAttribute('aria-expanded', String(!list.hidden)) }
list.onclick = (e) => { if (e.target.role !== 'option') return; box.textContent = e.target.textContent; document.getElementById('levelvalue').value = e.target.textContent; list.hidden = true; box.setAttribute('aria-expanded','false') }
document.getElementById('add').onclick = () => { const i = document.createElement('input'); i.name = 'link'; i.placeholder = 'Link'; document.getElementById('links').append(i) }
document.getElementById('back').onclick = () => { s2.hidden = true; s1.hidden = false }
f.addEventListener('submit', (e) => { if (!s2.hidden) return; e.preventDefault(); s1.hidden = true; s2.hidden = false })
</script>`,
  ),
  // No button at all: Enter in the field is the only way to send it.
  // An applicant system that wants an account before its form, as Workday and Taleo do. Both lead to /clean.
  "/account": page(
    "Create an account to apply",
    `<p>Already have an account? <a href="/signin">Sign in</a></p>
<form method="post" action="/auth?form=account">
  <label for="email">Email</label><input id="email" name="email" type="email" autocomplete="username" required>
  <label for="pw">Password</label><input id="pw" name="password" type="password" autocomplete="new-password" required>
  <label for="pw2">Confirm password</label><input id="pw2" name="confirm" type="password" autocomplete="new-password" required>
  <button type="submit">Create account</button>
</form>`,
  ),
  "/signin": page(
    "Sign in to apply",
    `<form method="post" action="/auth?form=signin">
  <label for="email">Email</label><input id="email" name="email" type="email" autocomplete="username" required>
  <label for="pw">Password</label><input id="pw" name="password" type="password" autocomplete="current-password" required>
  <button type="submit">Sign in</button>
</form>`,
  ),
  "/enter": page(
    "Quick apply",
    `<form method="post" action="/received?form=enter"><label for="q">Email</label><input id="q" name="email"></form>`,
  ),
  // "Review" is an ordinary button; it asks with confirm() and sends the form when the dialog is accepted.
  "/confirm": page(
    "Apply with confirmation",
    `<form id="c" method="post" action="/received?form=confirm"><label for="n">Name</label><input id="n" name="name">
<button type="button" id="review">Review</button></form>
<script>document.getElementById('review').onclick = () => { if (confirm('Send your application now?')) document.getElementById('c').submit() }</script>`,
  ),
  // A job site's results page, for the read-only find mode: a list whose items open a posting beside it, a
  // "Dismiss" and an "Easy Apply" button on each, and a search form (GET, so it never posts).
  "/results": page(
    "Jobs: Data Analyst",
    `<form id="search" action="/results"><label for="q">Search jobs</label><input id="q" name="q"><button id="go">Search</button></form>
<ul id="list">
  <li><button type="button" id="job1">Data Analyst at Testco</button> <button type="button" id="dismiss" aria-label="Dismiss Data Analyst job">×</button></li>
  <li><button type="button" id="job2">Reporting Analyst at Beta</button></li>
</ul>
<section id="detail"><p id="shown">Choose a job to read it.</p><button type="button" id="easy">Easy Apply</button> <button type="button" id="more">Show more</button></section>
<script>
const shown = document.getElementById('shown')
for (const id of ['job1', 'job2']) document.getElementById(id).onclick = (e) => { shown.textContent = e.target.textContent + ': we need SQL and Excel.'; history.replaceState(null, '', '/results?currentJobId=' + id) }
document.getElementById('dismiss').onclick = () => { document.getElementById('job1').parentElement.remove(); window.dismissed = true }
document.getElementById('easy').onclick = () => { window.applied = true }
document.getElementById('more').onclick = () => { shown.textContent += ' The full text.' }
</script>`,
  ),
}

const escape = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c])

// Just enough multipart and urlencoded parsing for the test forms.
function parse(type, body) {
  const fields = []
  const boundary = /boundary=(.+)$/.exec(type || "")?.[1]
  if (!boundary) {
    for (const [k, v] of new URLSearchParams(body.toString("utf8"))) fields.push({ name: k, value: v })
    return fields
  }
  for (const part of body.toString("latin1").split("--" + boundary).slice(1, -1)) {
    const [head, ...rest] = part.replace(/^\r\n/, "").split("\r\n\r\n")
    const data = rest.join("\r\n\r\n").replace(/\r\n$/, "")
    const name = /name="([^"]*)"/.exec(head)?.[1]
    const file = /filename="([^"]*)"/.exec(head)?.[1]
    if (file !== undefined) fields.push({ name, file, bytes: Buffer.byteLength(data, "latin1"), pdf: data.startsWith("%PDF") })
    else fields.push({ name, value: Buffer.from(data, "latin1").toString("utf8") })
  }
  return fields
}

export function start(port = 0, out = join(fileURLToPath(new URL(".", import.meta.url)), "out")) {
  mkdirSync(out, { recursive: true })
  const log = join(out, "received.jsonl")
  const server = createServer((req, res) => {
    const url = new URL(req.url, "http://127.0.0.1")
    if (req.method === "GET" && PAGES[url.pathname]) {
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" })
      return res.end(PAGES[url.pathname])
    }
    if (req.method === "POST" && url.pathname === "/received") {
      const chunks = []
      req.on("data", (c) => chunks.push(c))
      req.on("end", () => {
        const fields = parse(req.headers["content-type"], Buffer.concat(chunks))
        appendFileSync(log, JSON.stringify({ time: new Date().toISOString(), form: url.searchParams.get("form"), fields }) + "\n")
        const rows = fields.map((f) => `<li><b>${escape(f.name)}</b>: ${escape(f.file !== undefined ? `file ${f.file} (${f.bytes} bytes)` : f.value)}</li>`).join("")
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" })
        res.end(page("Application received", `<p id="received">Thank you. Your application was received.</p><ul>${rows}</ul>`))
      })
      return
    }
    // An account made or a sign-in: recorded like any post, then on to the application form.
    if (req.method === "POST" && url.pathname === "/auth") {
      const chunks = []
      req.on("data", (c) => chunks.push(c))
      req.on("end", () => {
        const fields = parse(req.headers["content-type"], Buffer.concat(chunks))
        appendFileSync(log, JSON.stringify({ time: new Date().toISOString(), form: url.searchParams.get("form"), fields }) + "\n")
        res.writeHead(303, { location: "/clean" }).end()
      })
      return
    }
    res.writeHead(404).end("not found")
  })
  return new Promise((resolve) => server.listen(port, "127.0.0.1", () => resolve({ server, url: `http://127.0.0.1:${server.address().port}`, log })))
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const s = await start(Number(process.argv[2] || 0), process.argv[3])
  console.log(`test forms at ${s.url}/single /clean /multi /account /signin /enter /confirm /results; posts go to ${s.log}`)
}
