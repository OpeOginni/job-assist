// CV template. All text arrives as data in `/data.json` and is only ever
// placed as strings, so nothing in it is read as Typst markup or code.
#let d = json("/data.json")

#set document(title: d.name.text, author: d.name.text)
// A CV of two or more pages carries the name and page number at the foot of each page.
#set page(paper: d.paper, margin: (x: 0.8in, y: 0.7in), footer: context {
  let total = counter(page).final().first()
  if total > 1 {
    align(end, text(size: 9pt, fill: luma(110), d.name.text + "  |  " + str(here().page()) + " / " + str(total)))
  }
})
#set text(font: "Source Sans 3", size: 10.5pt, hyphenate: false, lang: d.lang, fill: luma(25))
#set par(leading: 0.5em, spacing: 0.6em)
#set list(indent: 0.3em, body-indent: 0.55em, spacing: 0.45em, marker: [•])

#show heading.where(level: 1): set text(size: 21pt, weight: "bold")
#show heading.where(level: 1): set block(below: 0.45em)
#show heading.where(level: 2): it => block(above: 1.2em, below: 0.6em, sticky: true, {
  set text(size: 11.5pt, weight: "bold")
  it.body
  v(-0.55em)
  line(length: 100%, stroke: 0.5pt + luma(150))
})

#heading(level: 1, d.name.text)
#text(fill: luma(70), d.contact.map(c => c.text).join("  |  "))

#if d.summary.len() > 0 {
  v(0.4em)
  par(d.summary.map(s => s.text).join(" "))
}

#for section in d.sections {
  // A title taken out for want of a source leaves the section under the one before.
  if section.title != "" { heading(level: 2, section.title) }
  for (i, e) in section.entries.enumerate() {
    if i > 0 { v(0.5em) }
    // Dates keep their own column: a long title or organisation wraps beside them.
    block(sticky: e.bullets.len() > 0, below: 0.5em, grid(
      columns: (1fr, auto),
      column-gutter: 1em,
      {
        strong(e.title)
        if e.org != "" and e.title != "" [, ]
        e.org
      },
      text(fill: luma(70), e.dates),
    ))
    if e.bullets.len() > 0 {
      list(..e.bullets.map(b => b.text))
    }
  }
  for l in section.lines {
    par(l.text)
  }
}
