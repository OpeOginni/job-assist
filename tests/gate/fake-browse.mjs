#!/usr/bin/env node
// A stand-in for `browse eval`, `fill` and `tabs`, each with `--json '{...}'`, for gate.test.mjs: runs the gate's own
// page script against small fake pages described in the file named by FAKE_BROWSE_PAGES.
//
// Pages: { "<tab>": { url, text, elements: { "<ref>": { tag, text, attrs, form, anchor: { href }, control: <element> } }, ids: { "<id>": text } } }
// `control` is the element a label clicks. `holds`: a plain box around a submit button.

import { appendFileSync, readFileSync } from "node:fs"

const [command, flag, json] = process.argv.slice(2)
if (!["eval", "fill", "tabs"].includes(command) || flag !== "--json") process.exit(2)
// The app's secrets never reach Browse.
if (process.env.OPENCODE_PASSWORD || process.env.JSA_DEADBOLT) {
  console.error("Browse was given the app's secrets")
  process.exit(3)
}
const args = JSON.parse(json)
// `fill` only records what it was asked to type, in the file named by FAKE_BROWSE_FILLS.
if (command === "fill") {
  appendFileSync(process.env.FAKE_BROWSE_FILLS, JSON.stringify(args) + "\n")
  console.log(JSON.stringify({ filled: [{ ok: true }] }))
  process.exit(0)
}
const pages = JSON.parse(readFileSync(process.env.FAKE_BROWSE_PAGES, "utf8"))
// `covered`: another extension's popup is over the page, so only the tab list still answers.
if (command === "tabs") {
  console.log(JSON.stringify({ tabs: Object.entries(pages).filter(([, p]) => p.covered).map(([tab, p]) => ({ tab: Number(tab), url: p.url })) }))
  process.exit(0)
}
const page = pages[String(args.tab)]
if (page?.covered) {
  console.error("Another extension's popup is covering the page")
  process.exit(1)
}
if (!page) {
  console.error("no such tab")
  process.exit(1)
}

// `form`: true, "password" (a sign-in form) or "password+file" (a password on a form that also takes a file).
const form = (spec) => ({
  querySelector: (selector) =>
    (selector === "input[type=password]" && String(spec.form).startsWith("password")) || (selector === "input[type=file]" && spec.form === "password+file") ? {} : null,
})

const node = (spec, parent) => {
  const attrs = spec.attrs ?? {}
  const n = {
    tagName: spec.tag.toUpperCase(),
    innerText: spec.text ?? "",
    value: attrs.value ?? "",
    isContentEditable: false,
    form: spec.form ? form(spec) : null,
    getAttribute: (name) => (name in attrs ? attrs[name] : null),
    querySelector: () => (spec.holds ? {} : null),
    closest: (selector) => {
      if (spec.holds) return null
      if (selector === "form") return spec.form ? form(spec) : null
      if (selector === "a[href]") return spec.tag === "a" && "href" in attrs ? n : parent ?? null
      return n
    },
  }
  if (spec.tag === "a" && "href" in attrs) n.href = new URL(attrs.href, page.url).href
  if (spec.control) n.control = node(spec.control)
  return n
}

globalThis.location = { href: page.url }
globalThis.document = {
  links: Object.values(page.elements ?? {}).map((e) => node(e)).filter((n) => n.href),
  activeElement: null,
  body: { innerText: page.text ?? "" },
  getElementById: (id) => (page.ids && id in page.ids ? { innerText: page.ids[id], textContent: page.ids[id] } : null),
}

const value = (0, eval)(`(${args.expression})`)
if (typeof value !== "function") {
  console.log(JSON.stringify(value))
} else {
  const spec = page.elements?.[args.ref ?? args.selector]
  if (!spec) {
    console.error("no such element")
    process.exit(1)
  }
  const anchor = spec.anchor ? node({ tag: "a", attrs: { href: spec.anchor.href } }) : undefined
  console.log(JSON.stringify(value(node(spec, anchor))))
}
