#!/usr/bin/env node
// A stand-in for the app's Deadbolt for gate.test.mjs: the few commands `site_password` runs, on a JSON store in the
// file named by FAKE_DEADBOLT_STORE: { locked, key, vault, items: [{ title, username, password, url, notes }] }.
// Exits 3 while locked, as Deadbolt does.

import { readFileSync, writeFileSync } from "node:fs"
import { randomBytes } from "node:crypto"

const file = process.env.FAKE_DEADBOLT_STORE
const store = JSON.parse(readFileSync(file, "utf8"))
const save = () => writeFileSync(file, JSON.stringify(store))
const fail = (message, code = 1) => {
  console.error(`error: ${message}`)
  process.exit(code)
}
const [command, ...rest] = process.argv.slice(2)
const stdin = () => readFileSync(0, "utf8").replace(/\n$/, "")
if (process.env.DEADBOLT_PASSPHRASE) fail("DEADBOLT_PASSPHRASE must not reach Deadbolt")
if (!process.env.DEADBOLT_HOME) fail("no DEADBOLT_HOME")

if (command === "unlock") {
  if (!rest.includes("--passphrase-stdin")) fail("passphrase expected on stdin")
  if (stdin() !== store.key) fail("wrong passphrase")
  store.locked = false
  save()
  console.log("unlocked")
  process.exit(0)
}
if (store.locked) fail("locked: run `deadbolt unlock`", 3)

if (command === "read") {
  const m = /^deadbolt:\/\/([^/]+)\/([^/]+)\/([^/]+)$/.exec(rest[0] ?? "")
  if (!m) fail("bad reference")
  const [vault, title, field] = [decodeURIComponent(m[1]), decodeURIComponent(m[2]), m[3]]
  if (vault !== store.vault) fail(`no vault ${vault}`)
  const item = store.items.find((i) => i.title.toLowerCase() === title.toLowerCase())
  if (!item) fail(`no item titled "${title}" (or with that id) in vault ${vault}`)
  console.log(item[field])
  process.exit(0)
}
if (command === "new" && rest[0] === "login") {
  const item = { password: randomBytes(12).toString("base64") + "!a1" }
  for (let i = 1; i < rest.length; i++) {
    if (rest[i].startsWith("--name=")) item.title = rest[i].slice("--name=".length)
    else if (rest[i] === "-v") {
      if (rest[++i] !== store.vault) fail("wrong vault")
    } else {
      const at = rest[i].indexOf("=")
      item[rest[i].slice(0, at)] = rest[i].slice(at + 1)
    }
  }
  store.items.push(item)
  save()
  console.log(randomBytes(2).toString("hex"))
  process.exit(0)
}
fail(`unknown command ${command}`, 2)
