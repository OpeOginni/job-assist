#!/usr/bin/env node
// A stand-in for `browse eval --json '{...}'` for gate.test.mjs: runs the gate's own page script against small fake
// pages described in the file named by FAKE_BROWSE_PAGES.
//
// Pages: { "<tab>": { url, elements: { "<ref>": { tag, text, attrs, form, anchor: { href }, control: <element> } }, ids: { "<id>": text } } }
// `control` is the element a label clicks.

import { readFileSync } from "node:fs"

const [command, flag, json] = process.argv.slice(2)
if (command !== "eval" || flag !== "--json") process.exit(2)
const args = JSON.parse(json)
const pages = JSON.parse(readFileSync(process.env.FAKE_BROWSE_PAGES, "utf8"))
const page = pages[String(args.tab)]
if (!page) {
  console.error("no such tab")
  process.exit(1)
}

const node = (spec, parent) => {
  const attrs = spec.attrs ?? {}
  const n = {
    tagName: spec.tag.toUpperCase(),
    innerText: spec.text ?? "",
    value: attrs.value ?? "",
    isContentEditable: false,
    form: spec.form ? {} : null,
    getAttribute: (name) => (name in attrs ? attrs[name] : null),
    closest: (selector) => {
      if (selector === "form") return spec.form ? {} : null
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
  activeElement: null,
  body: null,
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
