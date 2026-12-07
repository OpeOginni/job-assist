// Cover letter template. Text arrives as data in `sys.inputs.data`; see cv.typ.
#let d = json(bytes(sys.inputs.data))

#set document(title: "Cover letter, " + d.name, author: d.name)
#set page(paper: sys.inputs.paper, margin: (x: 1in, y: 0.9in))
#set text(font: "Source Sans 3", size: 11pt, hyphenate: false, lang: "en", fill: luma(25))
#set par(leading: 0.62em, spacing: 1.05em)

#text(size: 18pt, weight: "bold", d.name) \
#text(fill: luma(70), d.contact.join("  |  "))
#v(0.2em)
#line(length: 100%, stroke: 0.5pt + luma(150))
#v(1.2em)

#par(d.date)
#v(0.6em)
#par(d.greeting)
#for p in d.paragraphs { par(p) }
#v(0.4em)
#d.closing \
#v(1.2em)
#d.signature
