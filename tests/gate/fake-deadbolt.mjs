#!/usr/bin/env node
// A stand-in for the app's Deadbolt for gate.test.mjs: the few commands `site_password` runs (ls, get, new login), on
// a JSON store in the file named by FAKE_DEADBOLT_STORE: { locked, key, vault, items: [{ id, title, username, password,
// url, notes }] }.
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

// Every command below takes `-v <vault>` last.
const vault = rest.indexOf("-v")
if (vault !== rest.length - 2 || rest[vault + 1] !== store.vault) fail("wrong vault")
const items = () => (store.items ??= [])
items().forEach((item, i) => (item.id ??= `id${i}`))

if (command === "ls") {
  if (rest[0] !== "--type" || rest[1] !== "login") fail("expected --type login")
  for (const item of items()) console.log(`${item.id}\t${item.title}\t${item.username ?? ""}`)
  process.exit(0)
}
if (command === "get") {
  const field = rest[1] === "-f" ? rest[2] : "password"
  const item = items().find((i) => i.id === rest[0])
  if (!item) fail(`no item titled "${rest[0]}" (or with that id) in vault ${store.vault}`)
  console.log(item[field] ?? "")
  process.exit(0)
}
if (command === "new" && rest[0] === "login") {
  const item = { id: `id${items().length}`, password: randomBytes(12).toString("base64") + "!a1" }
  for (let i = 1; i < rest.length; i++) {
    if (rest[i].startsWith("--name=")) item.title = rest[i].slice("--name=".length)
    else if (rest[i] === "-v") i++
    else {
      const at = rest[i].indexOf("=")
      item[rest[i].slice(0, at)] = rest[i].slice(at + 1)
    }
  }
  items().push(item)
  save()
  console.log(item.id)
  process.exit(0)
}
fail(`unknown command ${command}`, 2)
