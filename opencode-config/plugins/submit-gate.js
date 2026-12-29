// Submit gate: no browser action can send a job application unless the app has recorded the person's approval.
//
// A second, read-only mode is for looking at job sites: a session whose metadata has `kind: "find"` and a `hosts` list
// and no jobID may read pages and click through results, and nothing else (DECISIONS.md, section 1a). It starts on those
// hosts, in tabs it opened, and leaves them only by a link that is on the page or in the answer of its own web search:
// a page that talks the agent into something cannot make it open an address with the person's details in it.
//
// The app owns two session metadata keys, set when it creates the applying session and changed only through the
// server API, which needs the password the app alone holds:
//   jobID          the job folder, jobs/<jobID>/. A session without it gets no browser at all.
//   applyUrl       the only address the agent may open. Browser actions stay in tabs on its host.
//   submitAllowed  true once the person chose "Submit it for me". Before that, anything that can send a form is
//                  refused, and so is a button that might: Next, Continue, Apply, a submit button without words. The
//                  person clicks those. After it, one click on a clear submit button goes through and nothing can
//                  change the filled values.
//
// An applying session works in one tab: the first it opens, always a new one. The tab is kept in the plugin's storage, so
// a restart of the app does not lose it. No other tab can be read, filled or sent.
//
// In an applying session the agent may write one file: jobs/<jobID>/application.json. Every other session writes only
// the files the app reads back from its `kind` (WRITES), and a session of no such kind writes nothing.
//
// A looking session reads a tab only while it shows a job page: re-checked on every read and click, as a link may take
// a tab it opened to the person's mail or bank. The tab list shows each session only its own tabs.
//
// Job site logins (DECISIONS.md, section 11): when the app passes its Deadbolt in JSA_DEADBOLT, this plugin adds the
// `site_password` tool. It types the saved password for the page's site into a password field, making and saving a
// new one for a new account, and reads Deadbolt itself, so no password is ever in the agent's input or output. The
// agent may not type into password fields itself.
//
// Browse tools arrive here as browse_<tool> (direct calls and calls nested in Code Mode alike). Every tool not
// listed below is refused, so a new Browse tool stays shut until someone decides where it belongs.
// Runs inside the opencode binary's Bun with Node built-ins only.

import { execFile } from "node:child_process"
import { appendFileSync, readFileSync, realpathSync, statSync, writeFileSync } from "node:fs"
import { basename, dirname, extname, isAbsolute, relative, resolve } from "node:path"

const LOG = process.env.JSA_GATE_LOG
const HANDOFF = "Call handoff so the person can do this step in the tab themselves."

// Any of the words, each whole, in any language: \b knows only ASCII letters, so it would never find the end of "złóż".
const anyWord = (words) => new RegExp(`(?<![\\p{L}\\p{N}_])(?:${words.join("|")})(?![\\p{L}\\p{N}_])`, "iu")
// Words that say "send it" outright.
const SUBMIT_WORDS = [
  "submit", "send",
  "absenden", "abschicken", "senden", "einreichen", "übermitteln", // de
  "envoyer", "soumettre", "transmettre", // fr
  "enviar", "submeter", // es, pt
  "invia", "inviare", "inoltra", // it
  "verzenden", "verzend", "versturen", "verstuur", "indienen", "insturen", // nl
  "wyślij", "prześlij", "złóż", // pl
  "skicka", // sv
  "indsend", // da (and nb: send)
  "gönder\\p{L}*", // tr
]
// Words that may send it, or only end or confirm a part of it.
const CLOSING_WORDS = [
  "finish", "finali[sz]e", "complete", "confirm", "place order", "pay",
  "bestätigen", "abschließen", "bezahlen", // de
  "valider", "terminer", "finaliser", "confirmer", "payer", // fr
  "finalizar", "terminar", "completar", "confirmar", "pagar", "concluir", // es, pt
  "conferma", "confermare", "completa", "termina", "concludi", "paga", // it
  "bevestigen", "bevestig", "afronden", "voltooien", "betalen", // nl
  "zatwierdź", "potwierdź", "zakończ", "zapłać", // pl
  "bekräfta", "slutför", "betala", // sv
  "bekræft", "afslut", "fuldfør", "betal", // da, nb
  "bekreft", "fullfør", "avslutt", // nb
  "onayla", "tamamla", "bitir", "öde", // tr
]
const SUBMIT = anyWord(SUBMIT_WORDS)
const CLOSING = anyWord(CLOSING_WORDS)
// Labels that mean "send it". Checked on whatever is clicked, whether or not it is a form button.
const SEND = anyWord([...SUBMIT_WORDS, ...CLOSING_WORDS])
// "Apply" sends only when it sits on a form.
const APPLY = anyWord([
  "apply", "application",
  "bewerben", "bewerbung", // de
  "postuler", "candidater", "candidature", // fr
  "postular\\p{L}*", "postúlate", "aplicar", "solicitar", "solicitud", "candidatura", // es, pt, it
  "candidatar\\p{L}*", "candidate-se", // pt
  "candidati", "candidarsi", // it
  "solliciteren", "solliciteer", "sollicitatie", // nl
  "aplikuj", "aplikacj\\p{L}*", // pl
  "ansök", "ansökan", // sv
  "ansøg", "ansøgning", // da
  "søknad", // nb
  "başvur\\p{L}*", // tr
])
// "Apply" as something to do, not the noun: "Apply now" sends an application, "View application" does not.
const APPLY_NOW = anyWord(["apply", "bewerben", "postuler", "candidater", "postular", "postularme", "postúlate", "aplicar", "candidatar", "candidatar-se", "candidate-se", "candidati", "candidarsi", "solliciteren", "solliciteer", "aplikuj", "ansök", "ansøg", "søk", "başvur"])
// Labels that go on to a next step. One of these may as well send the form on its last step.
const ONWARD_WORDS = [
  "next", "continue", "proceed", "review", "done", "skip",
  "weiter", "fortfahren", "überprüfen", // de
  "suivant", "continuer", "poursuivre", "vérifier", // fr
  "siguiente", "continuar", "seguinte", "próximo", "avançar", "revisar", // es, pt
  "avanti", "continua", "prosegui", // it
  "volgende", "doorgaan", "verder", "controleren", // nl
  "dalej", "kontynuuj", "sprawdź", // pl
  "nästa", "fortsätt", "granska", // sv
  "næste", "fortsæt", "neste", "fortsett", // da, nb
  "sonraki", "ileri", "devam", // tr
]
const ONWARD = anyWord(ONWARD_WORDS)
// The arrows of a date picker.
const CALENDAR = /^(go to )?(the )?(next|previous) (month|year|decade|week)$/i
// A submit button with one of these labels goes back or changes a repeated block: HTML makes any plain button in a form one.
const HARMLESS = /^(back|previous|add|remove|delete|edit)\b/i
// Words that make a submit button something other than sending this application, or leave it unclear.
const UNCLEAR = anyWord([
  ...ONWARD_WORDS, "back", "previous", "save", "draft", "withdraw", "cancel", "delete", "remove", "discard", "preview", "view", "edit", "later",
  "subscribe", "newsletter", "alerts?", "feedback", "message", "code", "filters?", "coupon", "discount", "search", "linkedin", "indeed", "google",
])
// A check that a person is there, by its label or the address of the frame it is in. It is never the agent's to answer.
const CHALLENGE = /captcha|\bnot a robot\b|\b(i am|i'm|i’m|you are|you're|you’re) (a )?human\b/i
const CHALLENGE_FRAME = /^https?:\/\/([^/?#]*\.)?(hcaptcha\.com|recaptcha\.net|challenges\.cloudflare\.com|arkoselabs\.com|funcaptcha\.com|captcha-delivery\.com)([:/?#]|$)|^https?:\/\/[^/?#]*\/recaptcha\//i
// Labels that move through results. A submit button with one of these labels may be clicked while looking for jobs.
const MOVE = /^(next|continue|back|previous|add\b|upload\b|attach\b|remove\b|delete\b|edit\b|skip\b|save (and|&) (continue|next))/i
// Labels of the button that sends a sign-in or new-account form. On a form with a password field it signs in, it does
// not apply, so it may be clicked before the person approves sending the application.
const AUTH = /\b(sign ?in|log ?in|sign ?up|create (an |my |your )?account|register)\b/i
// Keys that never activate a button or send a form.
const SAFE_KEY = /^((Shift\+)?Tab|Arrow(Up|Down|Left|Right)|Escape|Backspace|Delete|Home|End|PageUp|PageDown|(Control|Meta)\+a)$/i
// The only click inputs allowed. Position, force and modifier keys would click something other than the checked target.
const CLICK_KEYS = new Set(["tab", "ref", "selector", "timeout"])

// Runs in the page (Browse's isolated world) on the target element, or on the focused one when there is no target.
const INSPECT = `(el) => {
  el = el || document.activeElement || document.body
  const control = el.closest('button,input,textarea,select,a,summary,label,[role=button],[role=link],[role=option],[role=menuitem],[role=tab],[role=checkbox],[role=radio],[role=combobox]')
  let c = control || el
  // A box around a submit button: a click on its middle may land on the button.
  const holdsSubmit = !control && !!el.querySelector('button:not([type=button]):not([type=reset]),input[type=submit],input[type=image]')
  // A label clicks its control: check the control, under the label's words too.
  const label = c.tagName === 'LABEL' && c.control ? c : null
  if (label) c = label.control
  const tag = c.tagName.toLowerCase(), type = (c.getAttribute('type') || '').toLowerCase()
  const named = (c.getAttribute('aria-labelledby') || '').split(/\\s+/).filter(Boolean)
    .map((id) => { const n = document.getElementById(id); return n ? n.innerText || n.textContent || '' : '' }).join(' ')
  // Each place a control's name can come from, apart: a label hidden behind another ("x" before "Dismiss") still counts.
  const labels = [c.innerText, tag === 'input' ? c.value : '', c.getAttribute('aria-label'), c.getAttribute('title'), c.getAttribute('alt'), named, label ? label.innerText : '']
    .map((l) => String(l || '').replace(/\\s+/g, ' ').trim().slice(0, 200)).filter(Boolean)
  const text = labels.join(' ').slice(0, 200)
  // Where a link leads, resolved against the page.
  const a = c.closest('a[href]') || el.closest('a[href]')
  const href = a ? a.href : ''
  const submitControl = (tag === 'button' && (type === 'submit' || (!['button','reset'].includes(type) && !!c.form))) || (tag === 'input' && (type === 'submit' || type === 'image'))
  const textEntry = tag === 'textarea' || el.isContentEditable || (tag === 'input' && !['submit','image','button','reset','checkbox','radio','file','hidden','range','color'].includes(type))
  const form = c.form || c.closest('form')
  // A sign-in or new-account form: a password field, and no file to attach (that would be an application).
  const authForm = !!(form && form.querySelector('input[type=password]') && !form.querySelector('input[type=file]'))
  // The element named itself, not the control it sits in or labels: what site_password types into.
  const ownPassword = el.tagName === 'INPUT' && (el.getAttribute('type') || '').toLowerCase() === 'password'
  const role = (c.getAttribute('role') || '').toLowerCase(), popup = (c.getAttribute('aria-haspopup') || '').toLowerCase()
  return { tag, type, role, popup, text, labels, href, holdsSubmit, submitControl, textEntry, inForm: !!form, authForm, ownPassword, url: location.href }
}`

// The page's visible text, without blank lines, cut where only a very long page goes on.
const PAGE_TEXT = `document.body.innerText.replace(/[ \\t]+/g, ' ').replace(/\\s*\\n\\s*/g, '\\n').trim().slice(0, 40000)`

// Words in the label of a control that changes the person's account on a job site, anywhere in it. A click on one
// is refused while looking. "Saved" and "Following" are toggles: a click unsaves or unfollows.
const ACCOUNT =
  /\b(apply|easy apply|quick apply|save[ds]?|unsave[ds]?|follow(s|ed|ing)?|unfollow|dismiss(ed)?|not interested|hide|hidden|report|block|message|connect|alerts?|subscribe[ds]?|unsubscribe|sign (in|out|up)|log (in|out)|login|logout|join|delete|remove|share)\b/i
const changesAccount = (el) => [...(Array.isArray(el.labels) ? el.labels : []), el.text].some((l) => typeof l === "string" && ACCOUNT.test(l))

// The button of a cookie box that turns down everything optional, as its whole label. It may be clicked while looking,
// in a form or not; accepting is the person's to do.
const DECLINE =
  /^(reject|decline|refuse|deny)( all| optional| non-essential)?( cookies)?$|^(only |use )?(strictly )?(necessary|essential)( cookies)?( only)?$|^(alle ablehnen|ablehnen|tout refuser|refuser|rechazar todo|rechazar|rifiuta tutto|rifiuta|alles afwijzen|rejeitar tudo)$/i
const declinesCookies = (el) => Array.isArray(el.labels) && el.labels.length > 0 && el.labels.every((l) => DECLINE.test(l))

// The address is on one of the hosts or a subdomain of one. `secure`: https only.
const onHosts = (url, hosts, secure) => {
  try {
    const u = new URL(url)
    if (secure ? u.protocol !== "https:" : !["https:", "http:"].includes(u.protocol)) return false
    const host = u.hostname.toLowerCase().replace(/\.+$/, "")
    return hosts.some((h) => typeof h === "string" && h !== "" && (host === h.toLowerCase() || host.endsWith("." + h.toLowerCase())))
  } catch {
    return false
  }
}

// The site a host belongs to, without a public-suffix list: the last two labels, or three under a country's
// "co.uk" or "com.ng" style suffix. www.acme.com and acme.com, job-boards. and boards.greenhouse.io are one site.
const siteOf = (host) => {
  const labels = host.toLowerCase().split(".")
  const n = labels.length >= 3 && labels.at(-1).length === 2 && /^(co|com|org|net|gov|ac|edu|ltd|plc|nhs)$/.test(labels.at(-2)) ? 3 : 2
  return labels.slice(-n).join(".")
}

// LinkedIn, Indeed on any country's host (uk.indeed.com, indeed.co.uk, indeed.de), and Google's results on any google.<tld>.
const neverOpened = (url) => {
  try {
    const u = new URL(url)
    if (!["https:", "http:"].includes(u.protocol)) return false
    const name = siteOf(u.hostname.replace(/\.+$/, "")).split(".")[0]
    return onHosts(url, ["linkedin.com", "lnkd.in", "licdn.com"], false) || name === "indeed" || (name === "google" && u.pathname.startsWith("/search"))
  } catch {
    return false
  }
}
const LEAVE_CLOSED = "Use web search to find the posting on the employer's site."

// Reading a page by its address, without the browser. OpenCode 2.7 has this only inside Code Mode, whose file() and fetch()
// never reach the checks in this file, so agents get no Code Mode and the tool OpenCode used to have is here.
const MAX_PAGE_BYTES = 5 * 1024 * 1024
const webfetch = {
  name: "webfetch",
  description: "Read a web page or text file by its http or https address. Answers with its text, with links and pictures as Markdown.",
  input: {
    type: "object",
    properties: { url: { type: "string", description: "The full address." } },
    required: ["url"],
    additionalProperties: false,
  },
  options: { codemode: false, permission: "webfetch" },
  execute: async ({ url }) => {
    const { protocol, username, password } = new URL(url)
    if (!["https:", "http:"].includes(protocol) || username || password) throw new Error("Give an http or https address without a user name or password.")
    const response = await fetch(url, {
      signal: AbortSignal.timeout(30000),
      headers: {
        "User-Agent": "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; OpenCode-User/1.0; +https://opencode.ai",
        Accept: "text/markdown, text/plain;q=0.9, text/html;q=0.8, */*;q=0.1",
        "Accept-Language": "en-US,en;q=0.9",
      },
    })
    if (neverOpened(response.url)) throw new Error(LEAVE_CLOSED)
    if (!response.ok) throw new Error(`The site answered with an error (${response.status}).`)
    const type = response.headers.get("content-type") ?? ""
    if (!/^(text\/|application\/(\w+\+)?(json|xml)\b)/i.test(type)) throw new Error(`This is not a page of text (${type || "no type"}).`)
    const chunks = []
    let size = 0
    for await (const chunk of response.body ?? []) {
      size += chunk.length
      if (size > MAX_PAGE_BYTES) throw new Error("This page is too big to read.")
      chunks.push(chunk)
    }
    const body = Buffer.concat(chunks).toString("utf8")
    return { content: /html/i.test(type) ? htmlText(body, response.url) : body }
  },
}

// What a page's text leaves out, each with where it ends.
const SKIPPED = new Map(["script", "style", "noscript", "template", "iframe", "object", "svg"].map((name) => [name, new RegExp(`</${name}\\b`, "gi")]))
const INLINE = new Set(["a", "abbr", "b", "bdi", "cite", "code", "em", "font", "i", "img", "label", "mark", "q", "s", "small", "span", "strong", "sub", "sup", "time", "u", "wbr"])
// The characters pages write by name: the ones HTML needs, common punctuation, and Latin-1's from 160 on, in order.
const ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", ndash: "–", mdash: "—", lsquo: "‘", rsquo: "’", ldquo: "“", rdquo: "”", bull: "•", hellip: "…", euro: "€", trade: "™" }
"nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml"
  .split(" ")
  .forEach((name, i) => (ENTITIES[name] = String.fromCharCode(160 + i)))
const decode = (text) =>
  text.includes("&")
    ? text.replace(/&(?:#x([0-9a-f]{1,6})|#(\d{1,7})|([a-z][a-z0-9]{1,7}));/gi, (whole, hex, dec, name) => {
        if (name) return ENTITIES[name] ?? whole
        const code = hex ? parseInt(hex, 16) : Number(dec)
        return code <= 0x10ffff ? String.fromCodePoint(code) : whole
      })
    : text
const TAG = /^<([/!?]?)([a-z][a-z0-9]*)([^>]*)>/i
const attribute = (name) => new RegExp(`(?:^|\\s)${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)'|([^\\s"']+))`, "i")
const [HREF, SRC, ALT] = ["href", "src", "alt"].map(attribute)
const read = (attrs, pattern) => {
  const value = pattern.exec(attrs)
  return value ? decode(value[1] ?? value[2] ?? value[3]).trim() : ""
}
const address = (attrs, pattern, base) => {
  const raw = read(attrs, pattern)
  if (!raw || /^(#|data:|javascript:)/i.test(raw)) return null
  try {
    return new URL(raw, base).href
  } catch {
    return null
  }
}
// A page's text, a line for each block. It goes through the page once, so no page can keep the engine busy.
const htmlText = (html, base) => {
  let out = ""
  let link = null
  const say = (text) => (out += decode(text.replace(/\s+/g, " ")))
  let at = 0
  while (at < html.length) {
    const open = html.indexOf("<", at)
    if (open !== at) say(html.slice(at, open < 0 ? html.length : open))
    if (open < 0) break
    if (html.startsWith("<!--", open)) {
      const end = html.indexOf("-->", open + 2)
      at = end < 0 ? html.length : end + 3
      continue
    }
    const next = html.indexOf("<", open + 1)
    const tag = TAG.exec(html.slice(open, next < 0 ? html.length : next))
    if (!tag) {
      say("<")
      at = open + 1
      continue
    }
    const [whole, closing, given, attrs] = tag
    const name = given.toLowerCase()
    at = open + whole.length
    const end = !closing && !attrs.endsWith("/") && SKIPPED.get(name)
    if (end) {
      end.lastIndex = at
      at = end.exec(html)?.index ?? html.length
    } else if (name === "a") {
      if (closing && link) out += ` (${link})`
      link = closing ? null : address(attrs, HREF, base)
    } else if (name === "img") {
      const [alt, src] = [read(attrs, ALT), address(attrs, SRC, base)]
      if (alt || src) out += ` ![${alt}](${src ?? ""}) `
    } else if (name === "td" || name === "th") out += " "
    else if (name === "li") out += closing ? "\n" : "\n- "
    else if (!INLINE.has(name)) out += "\n"
  }
  return out
    .split("\n")
    .map((line) => line.replace(/\s+/g, " ").trim())
    .filter((line) => line && line !== "-")
    .join("\n")
}

// The person's own accounts, where they are signed in. A looking session reads none of them, also in a tab it opened that a
// link took there. Banks are too many to list.
const PERSONAL = [
  // mail
  "mail.google.com", "outlook.live.com", "outlook.office.com", "outlook.office365.com", "mail.yahoo.com", "mail.aol.com", "mail.proton.me", "www.icloud.com",
  // sign-in and account pages
  "accounts.google.com", "myaccount.google.com", "login.microsoftonline.com", "login.live.com", "account.microsoft.com", "appleid.apple.com", "account.apple.com", "login.yahoo.com", "account.proton.me",
  // files
  "drive.google.com", "docs.google.com", "photos.google.com", "dropbox.com", "onedrive.live.com",
  // messages
  "web.whatsapp.com", "messenger.com", "web.telegram.org",
  // payments
  "paypal.com", "wise.com", "revolut.com", "venmo.com", "cash.app",
]
const personal = (url) => onHosts(url, PERSONAL, false)
const PERSONAL_PAGE = "That is one of the person's own accounts, not a job page. Go back to job pages."

// An https address on the open internet: not this computer, a local network or a bare IP address.
const isPublic = (url) => {
  try {
    const u = new URL(url)
    return u.protocol === "https:" && !u.username && !u.password &&
      /\.[a-z][a-z0-9-]*$/i.test(u.hostname) && !/\.(local|internal|localhost|lan|home|arpa)$/i.test(u.hostname)
  } catch {
    return false
  }
}

// A page a looking session may read: public, and neither a page left closed nor one of the person's own accounts.
const jobPage = (url) => isPublic(url) && !neverOpened(url) && !personal(url)

const log = (entry) => {
  if (!LOG) return
  try {
    appendFileSync(LOG, JSON.stringify({ time: new Date().toISOString(), ...entry }) + "\n")
  } catch {}
}

const clickable = (input) => !!(input.ref || input.selector) && Object.keys(input).every((k) => CLICK_KEYS.has(k) || input[k] == null)

// Every name a control has: the joined text, cut at 200 characters, and each label apart, so a long first label cannot
// push "Submit" out of sight.
const names = (el) => [el.text, ...(Array.isArray(el.labels) ? el.labels : [])].filter((l) => typeof l === "string")
const isSend = (el) => {
  const words = names(el)
  return words.some((l) => SEND.test(l)) || (el.submitControl && !MOVE.test(el.text)) || (words.some((l) => APPLY.test(l)) && (el.submitControl || el.inForm))
}
// The button of a sign-in or new-account form: a password field in its form, and words that only sign in.
const signsIn = (el) => el.authForm === true && AUTH.test(el.text) && !names(el).some((l) => SEND.test(l) || APPLY.test(l))

// A field or a choice in one: its words are the form's question, not what a click does.
const isTextField = (el) => el.textEntry === true && ["input", "textarea"].includes(el.tag)
const isChoice = (el) =>
  (el.tag === "input" && ["checkbox", "radio", "file"].includes(el.type)) || ["select", "option"].includes(el.tag) ||
  ["option", "checkbox", "radio", "combobox"].includes(el.role) || el.popup === "listbox"
// Whether a click while filling might send the application. A control that leaves it open counts: the person clicks it.
const couldSend = (el) => {
  if (isTextField(el)) return false
  const words = names(el)
  const says = (pattern) => words.some((l) => pattern.test(l))
  if (el.holdsSubmit || says(SEND)) return true
  if (isChoice(el)) return el.submitControl
  if (says(APPLY)) return true
  if (says(ONWARD)) return el.submitControl || !words.every((l) => CALENDAR.test(l))
  if (el.submitControl) return !HARMLESS.test(el.text)
  // A button without words, such as an arrow, says nothing about what it does.
  return el.text === "" && (el.tag === "button" || el.role === "button")
}
// A link that leaves the page it is on.
const leaves = (el) => {
  if (!el.href || /^javascript:/i.test(el.href)) return false
  return el.href.split("#")[0] !== String(el.url).split("#")[0]
}
// The button that sends the application, beyond doubt: the only thing the person's approval lets through.
const isFinalSubmit = (el) => {
  const button = el.tag === "button" || (el.tag === "input" && ["submit", "image", "button"].includes(el.type)) || el.role === "button" || el.tag === "a"
  if (!button || isChoice(el) || leaves(el) || signsIn(el)) return false
  const words = names(el)
  const says = (pattern) => words.some((l) => pattern.test(l))
  if (says(UNCLEAR)) return false
  return says(SUBMIT) || ((el.submitControl || el.inForm) && (says(APPLY_NOW) || (says(CLOSING) && says(APPLY))))
}
const isChallenge = (el) => names(el).some((l) => CHALLENGE.test(l)) || CHALLENGE_FRAME.test(el.url ?? "")
const NO_CHALLENGES = `This checks that a person is there: never click or fill it. ${HANDOFF}`
const isPassword = (el) => el?.tag === "input" && el.type === "password"
const NO_PASSWORDS = "Fill password fields with site_password, which saves the password for the person."

const sameUrl = (a, b) => {
  try {
    return new URL(a).href === new URL(b).href
  } catch {
    return false
  }
}

// A job id is one folder name, as the app's `paths::job_id_ok`: not empty, not hidden, no separators.
const jobIdOk = (id) => typeof id === "string" && id !== "" && !id.startsWith(".") && !/[\/\\:\0]/.test(id)

// Tools that write files, and where each names its file.
const EDITS = new Set(["edit", "write", "multiedit"])
// The file such a call names: `path` in this OpenCode, `filePath` in others. Null when it names none, or two, as the
// gate could then check one and the tool write the other.
const editPath = (input) => {
  const named = [input.path, input.filePath].filter((p) => p !== undefined)
  return named.length > 0 && named.every((p) => typeof p === "string" && p !== "" && p === named[0]) ? named[0] : null
}
const PATCHES = new Set(["patch", "apply_patch"])

// Whether a patch adds or updates files `allowed` says yes to, and does nothing else. GPT models write files only this
// way. Anything unusual is a no: a delete, a move, another machine, or "***" anywhere but in a header this knows.
const patchOnly = (text, allowed) => {
  if (typeof text !== "string" || text.includes("\0")) return false
  let named = 0
  for (const line of text.split(/\r\n|[\n\r\v\f\u0085\u2028\u2029]/)) {
    // An added line is what goes in the file, whatever it says.
    if (line.startsWith("+") || !line.includes("***")) continue
    const header = line.trim()
    if (["*** Begin Patch", "*** End Patch", "*** End of File"].includes(header)) continue
    const file = /^\*\*\* (?:Add|Update) File: (.+)$/.exec(header)
    if (!file || !allowed(file[1].trim())) return false
    named++
  }
  return named > 0
}

const inside = (dir, file) => {
  const rel = relative(dir, file)
  return rel !== "" && !rel.startsWith("..") && !isAbsolute(rel)
}

// Tools that read files, and whether each stays in the data folder. OpenCode refuses files outside it on its own, but
// not when a folder above is a git repository: it then takes in all of that one, with the saved chats, the logins' key
// and whatever else the person keeps there.
const READS = new Set(["read", "grep", "glob", "list"])
const readsInside = (root, input) =>
  [input.path, input.filePath].every((path) => {
    if (path === undefined || path === null || path === "") return true
    if (typeof path !== "string" || path.includes("\0") || path.trim().startsWith("~")) return false
    let real = root
    try {
      real = realpathSync(root)
    } catch {}
    const target = resolve(root, path)
    if (![root, real].some((dir) => target === resolve(dir) || inside(dir, target))) return false
    try {
      const file = realpathSync(target)
      return file === real || inside(real, file)
    } catch (error) {
      return error.code === "ENOENT"
    }
  })

// What each kind of session (its metadata's `kind`) writes, by the names the app reads back; <job> is its job folder. A
// session of any other kind writes nothing, so a page that talks one into it cannot rewrite the CV, the answers or a job.
const WRITES = {
  score: ["jobs/<job>/score.json", "jobs/<job>/Job posting.txt"],
  prepare: ["jobs/<job>/cv.json", "jobs/<job>/letter.json", "jobs/<job>/verify.json"],
  import: ["App files/cv.tidy.txt", "App files/profile.suggested.json"],
  sources: ["App files/sources.json"],
  find: ["App files/browse-found.json", "App files/browse-found-*.json"],
  chat: ["App files/chat-action.json", "Documents/*"],
}

// Whether a path, however spelled, is one of `files`, where "*" stands for any file name.
// On Windows a path is the same whatever its case: c:\Users and C:\users.
const fold = process.platform === "win32" ? (p) => p.toLowerCase() : (p) => p
const oneOf = (root, jobID, files) => (path) => {
  const target = resolve(root, path)
  return files.some((file) => {
    if (file.includes("<job>") && !jobIdOk(jobID)) return false
    const name = new RegExp(`^${basename(file).replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace("*", ".+")}$`, process.platform === "win32" ? "i" : "")
    return fold(dirname(target)) === fold(resolve(root, dirname(file).replace("<job>", () => jobID))) && name.test(basename(target))
  })
}

// Browse's answer to a tab list with only the tabs `keep` says yes to. One that cannot be read passes nothing on.
const tabList = (result, keep) => {
  for (const text of [...(result?.content ?? []).map((c) => c?.text), result?.output]) {
    try {
      const tabs = JSON.parse(text)?.tabs
      if (Array.isArray(tabs)) return JSON.stringify({ tabs: tabs.filter(keep) })
    } catch {}
  }
  return "The tab list could not be read. Use the tab ids your own calls returned."
}

// Browse's environment, without the app's secrets: OpenCode's password and the Deadbolt settings.
const browseEnv = (extra) => {
  const env = { ...process.env, ...extra }
  delete env.OPENCODE_PASSWORD
  delete env.JSA_DEADBOLT
  return env
}

export default {
  id: "jsa.submit-gate",
  setup: async (ctx) => {
    // Where the browse binary is and the environment it needs: taken from the app's MCP entry, so the gate talks
    // to the same relay as the agent.
    let browse = { bin: process.env.JSA_BROWSE_BIN, env: {} }
    await ctx.mcp.transform((mcp) => {
      const entry = mcp.get("browse")
      if (entry?.command?.[0]) browse = { bin: entry.command[0], env: { ...(entry.environment ?? {}) } }
    })

    const ask = (command, args) =>
      new Promise((done) => {
        if (!browse.bin) return done(null)
        execFile(browse.bin, [command, "--json", JSON.stringify(args)], { env: browseEnv(browse.env), timeout: 20000, windowsHide: true }, (error, stdout) => {
          try {
            done(error ? null : JSON.parse(stdout))
          } catch {
            done(null)
          }
        })
      })
    const evaluate = (args) => ask("eval", args)

    const inspect = async (input) => {
      const args = { tab: input.tab, expression: INSPECT }
      if (input.ref) args.ref = input.ref
      else if (input.selector) args.selector = input.selector
      const el = await evaluate(args)
      return el && typeof el.text === "string" ? el : null
    }

    // The address a tab shows now, or null when it cannot be read. A password manager's "Save this login?" popup keeps
    // Browse off the page, and a page that is just changing loses the answer: the browser's own tab list still knows.
    const tabUrl = async (tab) => {
      if (tab === undefined || tab === null) return null
      const url = await evaluate({ tab, expression: "location.href" })
      if (typeof url === "string") return url
      const listed = (await ask("tabs", {}))?.tabs
      const found = Array.isArray(listed) ? listed.find((t) => String(t?.tab) === String(tab)) : null
      return typeof found?.url === "string" ? found.url : null
    }

    // Sessions whose approved submit click was let through. An approval allows one.
    const used = new Set()
    // Of those, the ones that also accepted the dialog asking whether to send it. One each.
    const accepted = new Set()
    // Screenshot calls whose image goes to a file in the job folder once Browse returns it.
    const shots = new Map()

    // The tabs each looking session opened, by the ids Browse returned.
    const opened = new Map()
    // The one tab each applying session opened, by the id Browse returned. Kept in storage too: the review may come after
    // the app was closed and opened again.
    const bound = new Map()
    const applyTab = async (sessionID) => {
      if (!bound.has(sessionID)) {
        const kept = await ctx.storage?.get(`tab:${sessionID}`).catch(() => undefined)
        // The browser may have given the id to another application's tab since.
        const owner = typeof kept === "string" ? await ctx.storage.get(`owner:${kept}`).catch(() => undefined) : undefined
        if (owner === sessionID && !bound.has(sessionID)) bound.set(sessionID, kept)
      }
      return bound.get(sessionID)
    }
    const OTHER_TAB = "This is not the tab you opened for this application. Work only in that one."
    // The addresses each session's web searches answered with: a looking session may open these too.
    const searched = new Map()
    const wasSearched = (sessionID, url) => {
      try {
        return isPublic(url) && (searched.get(sessionID)?.has(new URL(url).href) ?? false)
      } catch {
        return false
      }
    }

    // Whether a looking session may read or act in a tab: true, or why not. The tab must be one it opened or one on its
    // hosts (any other is the person's own), and show a job page now, whatever it showed before: a link may have taken a
    // tab the session opened to the person's mail or bank, where they are signed in.
    const maySee = async (tab, hosts, sessionID) => {
      const url = await tabUrl(tab)
      if (url === "about:blank") return true
      if (!opened.get(sessionID)?.has(String(tab)) && !(url !== null && onHosts(url, hosts, true)))
        return "This tab is not on a job site you may use. Use the tab you opened."
      return jobPage(url) || "This tab is not on a job site you may use now. Close it and go back to job pages."
    }

    // The tabs a session sees in the tab list: the ones it may use. A looking session's own tabs on job pages, an
    // applying session's one tab. The person's other tabs and other sessions' stay out of it.
    const listable = async (meta, sessionID) => {
      const mine = (t) => opened.get(sessionID)?.has(String(t?.tab)) ?? false
      if (meta?.jobID === undefined && meta?.kind === "find" && Array.isArray(meta.hosts)) return (t) => mine(t) && (t.url === "about:blank" || jobPage(t.url))
      if (typeof meta?.applyUrl !== "string") return () => false
      const own = await applyTab(sessionID)
      return (t) => own !== undefined && String(t?.tab) === own
    }

    // Looking at job sites: reading and clicking through results, starting on the session's hosts.
    const decideFind = async (tool, input, hosts, sessionID) => {
      const where = `Start from ${hosts.join(" or ") || "web search"}, and reach other sites by a link on the page or in your web search results.`
      if (input.url !== undefined && neverOpened(input.url)) return LEAVE_CLOSED
      if (input.url !== undefined && personal(input.url)) return PERSONAL_PAGE
      const ours = async (tab) => {
        const seen = await maySee(tab, hosts, sessionID)
        return seen === true || `${seen} ${where}`
      }
      switch (tool) {
        case "status":
          return true
        case "snapshot":
        case "wait_for":
        case "scroll":
          return ours(input.tab)
        case "tabs": {
          if (input.url !== undefined && !onHosts(input.url, hosts, true) && !wasSearched(sessionID, input.url)) return `Open only https addresses on the job sites. ${where}`
          const action = input.action ?? "list"
          if (action === "list") return true
          // An id that names a tab already open returns that tab, which would then count as this session's.
          if (action === "new") return input.id === undefined || "Open a new tab without an id."
          if (action === "close") {
            if (input.group !== undefined) return "Close tabs by their id."
            const tabs = [input.tab, ...[input.tabs ?? []].flat()].filter((t) => t !== undefined && t !== null)
            if (tabs.length === 0) return "Name the tab to close."
            for (const tab of tabs) if (!opened.get(sessionID)?.has(String(tab))) return "Close only tabs you opened."
            return true
          }
          return "This tabs action is not available while looking for jobs."
        }
        case "navigate": {
          const action = input.action ?? "goto"
          const seen = input.tab === undefined || (await ours(input.tab))
          if (seen !== true) return seen
          if (action === "back" || action === "forward") return "Open the results page by its address instead."
          if (action === "reload" && input.tab !== undefined) return true
          if (action === "goto" && (onHosts(input.url, hosts, true) || wasSearched(sessionID, input.url))) return true
          if (action === "goto" && input.tab !== undefined && isPublic(input.url)) {
            const expression = `[...document.links].some((a) => a.href === ${JSON.stringify(new URL(input.url).href)})`
            if ((await evaluate({ tab: input.tab, expression })) === true) return true
            return `That address is not a link on the page this tab shows. ${where}`
          }
          return `Open only https addresses on the job sites. ${where}`
        }
        case "click": {
          if (!clickable(input)) return "Click by ref or selector only, so the target can be checked."
          const seen = await ours(input.tab)
          if (seen !== true) return seen
          const el = await inspect(input)
          if (!el) return "Could not check what this click would do."
          if (!jobPage(el.url)) return `This tab is not on a job site you may use now. Close it and go back to job pages. ${where}`
          if (typeof el.href === "string" && el.href !== "" && !isPublic(el.href)) return `This link cannot be opened (${el.href.slice(0, 100)}).`
          if (neverOpened(el.href)) return LEAVE_CLOSED
          if (personal(el.href)) return PERSONAL_PAGE
          if (declinesCookies(el)) return true
          if (isSend(el)) return `This click could send something ("${el.text}"). Looking for jobs only reads.`
          if (el.inForm) return "Forms stay untouched while looking for jobs. Open search results by their address."
          if (changesAccount(el)) return `This click would change the person's account ("${el.text}"). Leave it unclicked.`
          return true
        }
      }
      return "Looking for jobs only reads pages: this browser action is not available."
    }

    const decide = async (tool, input, session, call) => {
      const meta = session?.metadata
      const jobID = meta?.jobID
      if (jobID === undefined && meta?.kind === "find" && Array.isArray(meta.hosts)) return decideFind(tool, input, meta.hosts, call.sessionID)
      if (!jobIdOk(jobID) || typeof meta.applyUrl !== "string")
        return "The browser is only available in an application session started by the app."
      let site
      try {
        site = new URL(meta.applyUrl)
      } catch {
        return "The browser is only available in an application session started by the app."
      }
      const approved = meta.submitAllowed === true
      if (!approved) {
        used.delete(call.sessionID)
        accepted.delete(call.sessionID)
      }
      const root = session?.location?.directory
      const jobDir = root ? resolve(root, "jobs", jobID) : null
      const own = await applyTab(call.sessionID)
      // The session's tab, while it is blank or on the application's host.
      const onSite = async () => {
        const url = await tabUrl(own)
        return url === "about:blank" || (url !== null && onHosts(url, [siteOf(site.hostname)], site.protocol === "https:"))
      }
      const notOurs = `This tab is not on the application's site (${siteOf(site.hostname)}). Call handoff if the form moved to another site.`
      // A hand-off gives the tab to the person, wherever it is. `navigate` to an address without a tab opens a new one.
      const anyTab = ["status", "tabs", "handoff"].includes(tool) || (tool === "navigate" && input.tab === undefined && (input.action ?? "goto") === "goto")
      if (!anyTab) {
        if (own === undefined) return "Open the application's address in a new tab first: navigate to it without a tab."
        if (String(input.tab) !== own) return OTHER_TAB
        if (!(await onSite())) return notOurs
      }
      const opensTab = (tool === "navigate" && input.tab === undefined) || (tool === "tabs" && input.action === "new")
      if (opensTab && !approved) {
        if (own !== undefined) return `The application already has its tab (${own}). Stay in it. ${HANDOFF}`
        // An id could name a tab that is already open.
        if (input.id !== undefined) return "Open the tab without an id."
        // Browse closes idle tabs, and this one waits for the person's review.
        input.keepOpen = true
      }

      switch (tool) {
        case "status":
        case "snapshot":
        case "wait_for":
        case "scroll":
          return true
        case "handoff":
          return own === undefined || String(input.tab) === own || OTHER_TAB
        case "tabs": {
          if (input.url !== undefined && !sameUrl(input.url, meta.applyUrl)) return "Open only the application's own address."
          const action = input.action ?? "list"
          if (action === "list") return true
          if (action === "new") return !approved || "The form was approved as it is. Leave the page where it is."
          if (action === "close") return "The application's tab stays open for the person."
          return "This tabs action is not available while applying."
        }
        case "navigate":
          if (approved) return "The form was approved as it is. Leave the page where it is."
          if (input.action === "back") return true
          if ((input.action ?? "goto") === "goto" && sameUrl(input.url, meta.applyUrl)) return true
          return "Open only the application's own address; move through the form by clicking."
        case "screenshot": {
          if (input.path === undefined) return true
          const target = jobDir && resolve(root, String(input.path))
          if (!target || !inside(jobDir, target) || ![".png", ".jpg", ".jpeg"].includes(extname(target).toLowerCase()))
            return `Save screenshots only inside jobs/${jobID}/ as .png.`
          shots.set(call.id, target)
          delete input.path
          return true
        }
        case "dialog":
          if (input.auto === "accept") return `Answer each dialog on its own. ${HANDOFF}`
          if (input.action === "accept") {
            if (!approved) return `Accepting this dialog could send the application. ${HANDOFF}`
            if (input.promptText !== undefined) return "The form was approved as it is. Answer the dialog without typing."
            if (!used.has(call.sessionID)) return "Click the submit button first. Only the dialog it opens may be accepted."
            if (accepted.has(call.sessionID)) return "The dialog for the approved submit was already accepted. Check the page for the result."
            accepted.add(call.sessionID)
          }
          return true
        case "click": {
          if (!clickable(input)) return `Click by ref or selector only, so the target can be checked. ${HANDOFF}`
          if (!approved) {
            const el = await inspect(input)
            if (!el) return `Could not check what this click would do. ${HANDOFF}`
            if (isChallenge(el)) return NO_CHALLENGES
            if (el.tag === "iframe") return `Click a control inside the frame, by its ref. ${HANDOFF}`
            return !couldSend(el) || signsIn(el) || `This click would send the application, or might ("${el.text}"), and the person has not approved sending it. ${HANDOFF}`
          }
          if (used.has(call.sessionID)) return "The approved submit click was already used. Check the page for the result."
          // Taken before the page is checked, so two clicks at once cannot both go through.
          used.add(call.sessionID)
          const el = await inspect(input)
          if (el && !isChallenge(el) && isFinalSubmit(el)) return true
          used.delete(call.sessionID)
          return el ? `The form was approved as it is. Only the submit click is allowed now, on a button that clearly sends the application ("${el.text}" does not).` : `Could not check what this click would do. ${HANDOFF}`
        }
      }

      if (approved) return "The form was approved as it is. Typing, choosing and attaching are closed now."

      switch (tool) {
        case "hover":
        case "select":
          return true
        case "fill": {
          if (input.submit) return "Fill without submit; the person decides when the form is sent."
          const targets = [input, ...(Array.isArray(input.fields) ? input.fields : [])]
          for (const t of targets) {
            if (!t || typeof t !== "object" || (!t.ref && !t.selector)) continue
            if (t.ref && t.selector) return "Name each field by ref or by selector, not both."
            // A field that cannot be checked is let through: this rule keeps accounts' passwords saved, it guards no secret.
            const el = await inspect({ tab: input.tab, ref: t.ref, selector: t.selector })
            if (isPassword(el)) return NO_PASSWORDS
            if (el && isChallenge(el)) return NO_CHALLENGES
          }
          return true
        }
        case "type": {
          if (input.submit || /[\r\n]/.test(String(input.text ?? ""))) return "Type without submit or line breaks (use fill for text with several lines)."
          const el = await inspect(input)
          if (isPassword(el)) return NO_PASSWORDS
          if (el && isChallenge(el)) return NO_CHALLENGES
          return el?.textEntry === true || "Type only into a text field."
        }
        case "press": {
          const keys = [input.key].flat()
          return (keys.length > 0 && keys.every((k) => SAFE_KEY.test(String(k)))) || `Only Tab, arrow keys, Escape, Backspace and Delete may be pressed. ${HANDOFF}`
        }
        case "upload": {
          // Files go to Browse inline, read here from the job folder: no other file can leave the computer, and
          // Browse's own file roots (temp folders only) do not matter.
          if (!jobDir) return "No job folder for this session."
          const files = []
          for (const file of [input.files].flat()) {
            if (typeof file !== "string") return `Attach files from jobs/${jobID}/ by path.`
            let real
            try {
              real = realpathSync(resolve(root, file))
            } catch {
              return `${file} does not exist.`
            }
            if (!inside(realpathSync(jobDir), real) || extname(real).toLowerCase() !== ".pdf") return `Attach only PDF files from jobs/${jobID}/.`
            if (statSync(real).size > 10 * 1024 * 1024) return `${basename(real)} is larger than 10 MB.`
            files.push({ name: basename(real), data: readFileSync(real).toString("base64"), mimeType: "application/pdf" })
          }
          if (files.length === 0) return "Name the file to attach."
          // Browse also takes a button that opens the file chooser, and clicks it: such a target is checked like a click.
          if (!input.ref && !input.selector) return "Attach to the file field by ref or selector."
          const el = await inspect(input)
          if (!el) return `Could not check where this file would go. ${HANDOFF}`
          if (!(el.tag === "input" && el.type === "file") && couldSend(el)) return `This would click a control that might send the application ("${el.text}"). Attach to the file field itself. ${HANDOFF}`
          input.files = files.length === 1 ? files[0] : files
          return true
        }
      }
      return "This browser action is not available while applying."
    }

    // What a session may write, however the path is spelled: an applying session only its own job's record, any other
    // only the files its kind writes (WRITES).
    const decideEdit = (tool, input, session) => {
      if (!session) return "Could not check this session."
      const meta = session.metadata ?? {}
      const jobID = meta.jobID
      const root = session.location?.directory
      const files = meta.applyUrl !== undefined ? ["jobs/<job>/application.json"] : Object.hasOwn(WRITES, meta.kind) ? WRITES[meta.kind] : []
      const only = files.length ? `Write only ${files.map((f) => f.replace("<job>", () => jobID)).join(" or ")}.` : "This task writes no files."
      if (!root) return only
      const own = oneOf(root, jobID, files)
      if (PATCHES.has(tool)) return patchOnly(input.patchText, own) || only
      const path = editPath(input)
      if (path === null || path.includes("\0")) return only
      return own(path) || only
    }

    const logins = loginsConfig()
    if (logins) {
      await ctx.tool.transform((editor) => editor.add(sitePasswordTool(logins, { browse: () => browse, inspect, tabUrl, applyTab, session: (id) => ctx.session.get({ sessionID: id }).catch(() => null) })))
      // OpenCode logs an invalid tool instead of failing: say here whether it took.
      const listed = (await ctx.tool.list?.().catch(() => null)) ?? null
      log({ tool: "site_password", registered: listed === null ? null : listed.some((t) => t.id === "site_password") })
    }

    await ctx.tool.transform((editor) => {
      editor.add(webfetch)
      // Offered to every agent that may write a file, refused below, and paid for in each request.
      for (const { id } of editor.list()) if (id.startsWith("opencode_worktree_")) editor.remove(id)
    })
    await ctx.tool.transform((editor) =>
      editor.add({
        name: "page_text",
        description:
          "All the visible text of the page a tab shows, in reading order, including text a snapshot leaves out. Use it to read a job posting in full.",
        input: {
          type: "object",
          properties: { tab: { anyOf: [{ type: "integer" }, { type: "string" }], description: "The tab to read." } },
          required: ["tab"],
          additionalProperties: false,
        },
        options: { codemode: false, permission: "page_text" },
        execute: async (input, context) => {
          const meta = (await ctx.session.get({ sessionID: context.sessionID }).catch(() => null))?.metadata
          if (meta?.jobID !== undefined || meta?.kind !== "find" || !Array.isArray(meta.hosts)) throw new Error("Pages are read this way only while looking for jobs.")
          const seen = await maySee(input?.tab, meta.hosts, context.sessionID)
          if (seen !== true) throw new Error(seen)
          const text = await evaluate({ tab: input.tab, expression: PAGE_TEXT })
          log({ sessionID: context.sessionID, tool: "page_text", tab: input.tab, length: text?.length ?? null })
          if (typeof text !== "string" || text === "") throw new Error("This page shows no text yet. Wait for it to load and try again.")
          return { content: text }
        },
      }),
    )

    await ctx.tool.hook("execute.before", async (event) => {
      if (event.tool.startsWith("opencode_worktree_")) throw new Error("Refused by the app: Worktree tools are unavailable.")
      if (EDITS.has(event.tool) || PATCHES.has(event.tool)) {
        const input = event.input && typeof event.input === "object" ? event.input : {}
        const session = await ctx.session.get({ sessionID: event.sessionID }).catch(() => null)
        const verdict = decideEdit(event.tool, input, session)
        log({ sessionID: event.sessionID, tool: event.tool, path: input.path ?? input.filePath, verdict: verdict === true ? "allowed" : "refused" })
        if (verdict !== true) throw new Error(`Refused by the app: ${verdict}`)
        return
      }
      if (READS.has(event.tool)) {
        const input = event.input && typeof event.input === "object" ? event.input : {}
        const root = (await ctx.session.get({ sessionID: event.sessionID }).catch(() => null))?.location?.directory
        if (root && readsInside(root, input)) return
        log({ sessionID: event.sessionID, tool: event.tool, path: input.path ?? input.filePath, verdict: "refused" })
        throw new Error("Refused by the app: Read only files in the folder you work in.")
      }
      if (event.tool === "webfetch" && neverOpened(event.input?.url)) throw new Error(`Refused by the app: ${LEAVE_CLOSED}`)
      if (!event.tool.startsWith("browse_")) return
      const tool = event.tool.slice("browse_".length)
      const input = event.input && typeof event.input === "object" ? event.input : (event.input = {})
      // The gate inspects one target, so a call names one: by ref or by selector, never both.
      if (input.ref && input.selector) {
        log({ sessionID: event.sessionID, tool: event.tool, input, verdict: "refused", reason: "ref and selector" })
        throw new Error("Refused by the app: Name the target by ref or by selector, not both.")
      }
      const session = await ctx.session.get({ sessionID: event.sessionID }).catch(() => null)
      const shown = { ...input }
      const verdict = await decide(tool, input, session, event)
      log({ sessionID: event.sessionID, tool: event.tool, input: shown, submitAllowed: session?.metadata?.submitAllowed ?? null, verdict: verdict === true ? "allowed" : "refused", reason: verdict === true ? undefined : verdict })
      if (verdict !== true) throw new Error(`Refused by the app: ${verdict}`)
    })

    await ctx.tool.hook("execute.after", async (event) => {
      // A web search's answer: its https addresses may be opened by the session that searched.
      if (event.tool === "websearch" && event.status === "completed") {
        const text = JSON.stringify(event.result ?? "")
        const urls = searched.get(event.sessionID) ?? new Set()
        for (const match of text.match(/https:\/\/[^\s"'<>\\\]\[(){}`]+/g) ?? []) {
          try {
            urls.add(new URL(match.replace(/[.,;:!?]+$/, "")).href)
          } catch {}
        }
        searched.set(event.sessionID, urls)
        log({ sessionID: event.sessionID, tool: "websearch", addresses: urls.size })
        return
      }
      // The tab list names every agent's tabs and the ones the person lent, with their titles: a session sees its own.
      if (event.status === "completed" && event.tool === "browse_tabs" && (event.input?.action ?? "list") === "list") {
        const keep = await listable((await ctx.session.get({ sessionID: event.sessionID }).catch(() => null))?.metadata, event.sessionID)
        event.result = { content: [{ type: "text", text: tabList(event.result, keep) }] }
        return
      }
      if (event.status === "completed" && event.tool === "browse_tabs" && event.input?.action === "close") {
        for (const tab of [event.input.tab, event.input.tabs].flat()) opened.get(event.sessionID)?.delete(String(tab))
      }
      if (event.status === "completed" && (event.tool === "browse_tabs" ? event.input?.action === "new" : event.tool === "browse_navigate" && event.input?.tab === undefined)) {
        const text = (event.result?.content ?? []).map((c) => c?.text ?? "").join("\n")
        const tab = /"tab":\s*(?:(\d+)|"([^"]+)")/.exec(text)
        if (tab) {
          const id = tab[1] ?? tab[2]
          // A new tab is this session's alone, also when the browser gives out an old tab's id again.
          for (const tabs of opened.values()) tabs.delete(id)
          for (const [other, own] of bound) if (own === id && other !== event.sessionID) bound.delete(other)
          opened.set(event.sessionID, (opened.get(event.sessionID) ?? new Set()).add(id))
          await ctx.storage?.set(`owner:${id}`, event.sessionID).catch(() => {})
          const meta = (await ctx.session.get({ sessionID: event.sessionID }).catch(() => null))?.metadata
          // Of two opened at once the first is the application's; the other cannot be used.
          if (meta?.jobID !== undefined && (await applyTab(event.sessionID)) === undefined && !bound.has(event.sessionID)) {
            bound.set(event.sessionID, id)
            await ctx.storage?.set(`tab:${event.sessionID}`, id).catch(() => {})
          }
        }
      }
      const target = shots.get(event.id)
      if (!target) return
      shots.delete(event.id)
      if (event.status !== "completed") return
      // Browse's image comes back as { type: "file", uri: "data:image/png;base64,..." }.
      const image = (event.result.content ?? []).find((c) => typeof c?.uri === "string" && c.uri.startsWith("data:image/"))
      if (!image) return
      writeFileSync(target, Buffer.from(image.uri.slice(image.uri.indexOf(",") + 1), "base64"))
      log({ sessionID: event.sessionID, tool: event.tool, saved: target })
      event.result.content = [{ type: "text", text: `Screenshot saved to ${target}.` }]
    })
  },
}

// The app's Deadbolt, as `logins::Logins::plugin_config` describes it, or null when this install has none.
const loginsConfig = () => {
  try {
    const c = JSON.parse(process.env.JSA_DEADBOLT ?? "")
    return c && typeof c.bin === "string" && typeof c.key === "string" && typeof c.vault === "string" && c.env && typeof c.env === "object" ? c : null
  } catch {
    return null
  }
}

// Runs a program with a line on stdin. Resolves { code, stdout, stderr }.
const run = (bin, args, env, input) =>
  new Promise((done) => {
    const child = execFile(bin, args, { env, timeout: 30000, windowsHide: true, maxBuffer: 1 << 20 }, (error, stdout, stderr) =>
      done({ code: error ? (typeof error.code === "number" ? error.code : -1) : 0, stdout: String(stdout), stderr: String(stderr).trim() }),
    )
    child.stdin.on("error", () => {})
    child.stdin.end(input === undefined ? "" : input + "\n")
  })

const LOCKED = 3

// Deadbolt with the app's store, unlocking it with the app's key when it has locked itself.
const deadbolt = (logins) => {
  const env = { ...process.env, ...logins.env }
  delete env.DEADBOLT_PASSPHRASE
  delete env.OPENCODE_PASSWORD
  return async (args, input) => {
    let result = await run(logins.bin, args, env, input)
    if (result.code === LOCKED) {
      let key
      try {
        key = readFileSync(logins.key, "utf8").trim()
      } catch {
        throw new Error("The job site logins have lost their key.")
      }
      const unlocked = await run(logins.bin, ["unlock", "--timeout", "15m", "--passphrase-stdin"], env, key)
      if (unlocked.code !== 0) throw new Error("The job site logins could not be unlocked.")
      result = await run(logins.bin, args, env, input)
    }
    return result
  }
}

// A login is named "<company> · <host>" when the assistant made it, or "<host>" when the person added it. It serves its
// host, and that host with or without "www.": one saved as "linkedin.com" serves www.linkedin.com. Never a parent
// domain, which on Workday, Taleo or iCIMS is every employer's.
const loginNames = (host) => [host, host.startsWith("www.") ? host.slice(4) : `www.${host}`]
const servesHost = (label, host) => loginNames(host).some((name) => label === name || label.endsWith(` · ${name}`))
// A company name fit for a login's name: one line, no separator of its own, not too long.
const companyName = (company) =>
  (typeof company === "string" ? company : "").replace(/[\s·]+/g, " ").trim().slice(0, 60).trim()
// Passwords go over https only, apart from this computer's own test pages.
const LOOPBACK = new Set(["127.0.0.1", "localhost", "[::1]"])

const firstLine = (text) => text.replace(/\r?\n$/, "")

const sitePasswordTool = (logins, { browse, inspect, tabUrl, applyTab, session }) => {
  const db = deadbolt(logins)
  let queue = Promise.resolve()

  // The saved login for host: { id, title, username, password }, or null when there is none. `ls` prints
  // id<TAB>name<TAB>username; the person's own login for a host comes before one the assistant made.
  const find = async (host) => {
    const listed = await db(["ls", "--type", "login", "-v", logins.vault])
    if (listed.code !== 0) throw new Error(`Could not read the job site logins: ${listed.stderr.slice(0, 200)}`)
    const items = listed.stdout
      .split("\n")
      .map((line) => line.split("\t"))
      .filter(([id, label]) => id && label && servesHost(label.trim(), host))
      .map(([id, label, username]) => ({ id: id.trim(), title: label.trim(), username: (username ?? "").trim() }))
      .sort((a, b) => Number(a.title.includes(" · ")) - Number(b.title.includes(" · ")))
    if (items.length === 0) return null
    const password = await db(["get", items[0].id, "-v", logins.vault])
    if (password.code !== 0) throw new Error(`Could not read the job site logins: ${password.stderr.slice(0, 200)}`)
    return { ...items[0], password: firstLine(password.stdout) }
  }

  // A new login for host with a password Deadbolt makes to the site's own rules. It is named after the company and
  // the host, its address is the sign-in page, and its notes say which application made it and where that is, so
  // the person can find it and sign in themselves later.
  const create = async (host, username, meta, page) => {
    const company = companyName(meta.company)
    const role = companyName(meta.role)
    const title = company ? `${company} · ${host}` : host
    const signIn = new URL(page)
    signIn.search = ""
    signIn.hash = ""
    const job = [role, company && `at ${company}`].filter(Boolean).join(" ") || `jobs/${meta.jobID}/`
    const notes = [
      `Account made by J*b Assist on ${new Date().toISOString().slice(0, 10)} while applying for ${job}.`,
      typeof meta.applyUrl === "string" ? `Application: ${meta.applyUrl}` : "",
    ]
      .filter(Boolean)
      .join("\n")
    const made = await db([
      "new",
      "login",
      `username=${username}`,
      `url=${signIn.href}`,
      `notes=${notes}`,
      `--name=${title}`,
      "-v",
      logins.vault,
    ])
    if (made.code !== 0) throw new Error(`Could not save a new login: ${made.stderr.slice(0, 200)}`)
    const found = await find(host)
    if (!found) throw new Error("The new login was saved but could not be read back.")
    return found
  }

  // Types the value into the field through Browse. Its answer is never passed on: only whether it worked.
  const type = async (input, value) => {
    const { bin, env } = browse()
    if (!bin) throw new Error("The browser is not available.")
    const args = { tab: input.tab, value }
    if (input.ref) args.ref = input.ref
    else args.selector = input.selector
    const result = await run(bin, ["fill", "--json", JSON.stringify(args)], browseEnv(env))
    if (result.code !== 0) throw new Error("The browser could not fill the password field. Take a fresh snapshot and try again with its ref.")
  }

  return {
    name: "site_password",
    description:
      "Fill a password field on the application's site with the person's saved password for that site, so you never see or type it. " +
      "Call it once for each password field, including \"confirm password\". To create an account, pass the username or email you " +
      "entered: when no login is saved for the site yet, a strong new password is made, saved for the person and filled. Without a " +
      "username it only fills a password that is already saved. The answer says which username the saved login uses.",
    input: {
      type: "object",
      properties: {
        tab: { anyOf: [{ type: "integer" }, { type: "string" }], description: "The tab the form is in." },
        ref: { type: "string", description: "The password field's snapshot ref." },
        selector: { type: "string", description: "A selector for the password field, when there is no ref." },
        username: { type: "string", description: "Only when creating an account: the username or email entered on the form." },
      },
      required: ["tab"],
      additionalProperties: false,
    },
    options: { codemode: false, permission: "site_password" },
    execute: async (input, context) => {
      input = input && typeof input === "object" ? input : {}
      const meta = (await session(context.sessionID))?.metadata
      if (!jobIdOk(meta?.jobID) || typeof meta.applyUrl !== "string") throw new Error("Passwords are only filled in an application session started by the app.")
      if (meta.submitAllowed === true) throw new Error("The form was approved as it is. Typing is closed now.")
      if (!input.ref === !input.selector) throw new Error("Name the password field by ref or by selector, not both.")
      let site
      try {
        site = new URL(meta.applyUrl)
      } catch {
        throw new Error("Passwords are only filled in an application session started by the app.")
      }
      if (String(input.tab) !== (await applyTab(context.sessionID))) throw new Error("This is not the tab you opened for this application. Work only in that one.")
      const url = await tabUrl(input.tab)
      const allowed = [siteOf(site.hostname)]
      if (url === null || !onHosts(url, allowed, site.protocol === "https:"))
        throw new Error(`This tab is not on the application's site (${allowed[0]}).`)
      const el = await inspect(input)
      if (!el) throw new Error("Could not check this field. Take a fresh snapshot and try again with its ref.")
      if (!isPassword(el) || el.ownPassword !== true) throw new Error("That is not a password field. Name the password input itself; fill the username or email with fill.")
      // The site the password belongs to is the page the field is on, never one the agent names.
      if (!onHosts(el.url, allowed, site.protocol === "https:")) throw new Error(`This page is not on the application's site (${allowed[0]}).`)
      const page = new URL(el.url)
      const host = page.hostname.toLowerCase()
      if (page.protocol !== "https:" && !LOOPBACK.has(host)) throw new Error("This page is not secure (http). Hand the sign-in to the person.")
      // One at a time: "password" and "confirm password" called together must not both make a login.
      const turn = queue.then(() => fill(input, host, meta, el.url, context.sessionID))
      queue = turn.catch(() => {})
      return turn
    },
  }

  async function fill(input, host, meta, page, sessionID) {
    let login = await find(host)
    let made = false
    if (!login) {
      const username = typeof input.username === "string" ? input.username.trim() : ""
      if (!username)
        throw new Error(
          `No login is saved for ${host}. To create an account, fill the new-account form's email, then call site_password again with that email as username. If the person already has an account here, hand the sign-in to them.`,
        )
      if (/[\r\n\t]/.test(username) || username === "-") throw new Error("Pass the username exactly as entered on the form, on one line.")
      login = await create(host, username, meta, page)
      made = true
    }
    await type(input, login.password)
    log({ sessionID, tool: "site_password", host, login: login.title, made })
    const who = login.username ? ` Its username is ${login.username}: the username or email field must hold exactly that.` : ""
    return {
      content: made
        ? `Made a new password for ${host}, saved it in the person's job site logins and filled it.${who}`
        : `Filled the saved password for ${login.title.split(" · ").pop()}.${who}`,
    }
  }
}
