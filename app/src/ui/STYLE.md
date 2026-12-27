# Paper and Ink

The app is a well-set document about your job search: warm paper, a few white sheets laid on it, and near-black ink doing the work. One cobalt accent marks only what needs you, so the screen stays calm until it matters.

`look.rs` is the only place colours, radii, shadows, sizes and type are defined. Screens use its names.

## Tokens

| | Light | Dark | Use |
|---|---|---|---|
| canvas | `#F7F5F1` | `#131210` | the window |
| sheet | `#FFFFFF` | `#24221E` | raised sheets, the open job |
| rail / hover | `#F0EDE7` `#E7E3DB` | `#1B1A17` `#26241F` | the sidebar, set off by a hairline on its inner edge |
| well / hover / press | `#F0EDE7` `#E7E3DB` `#DFDAD0` | `#302E29` `#393731` `#423F39` | inputs, secondary buttons on a sheet, tags, hover, selection |
| line / line strong | `#E4E0D8` `#D3CEC4` | `#3A3832` `#504D46` | hairlines; an edge that must read (a choice at rest) |
| ink / ink 2 / hint | `#1B1A17` `#5E5B54` `#6F6A61` | `#EDEAE3` `#B3AFA6` `#9E998F` | text; every pair reads at 4.5:1 or better on canvas, sheet and well |
| accent / tint | `#2F5BEA` `#EAEFFD` | `#86A2FF` `#222B45` | selection, focus, links, "this needs you" |
| good, caution, bad, neutral | soft tint + ink each | same, dark | chips, the verdict, small icons only |

- Radius: 8 controls, 12 sheets, fully round chips and choices.
- Height: 34 controls, 28 small, 44 for a setup screen's choices, 24 chips.
- Space: 4-point grid; gaps 8, 12, 20, 32; sheets pad 24.
- Shadow: raised things get a hairline, and in light mode a tight 1/2 shadow at 5 %. Only what floats (menus) casts a wide one.
- Type (Inter): display 28/600 (setup only), title 24/600, headline 20/600 (the open job and its verdict), section 16/600, body 14/400 at 21 line height, label 13.5/520, meta 12.5.
- Icons: Lucide, one stroke, 16 or 14. Brand marks: Simple Icons where it has them, else a lettered square.

## Components

- `sheet`: the one raised surface. A screen's detail, a question, a group of fields.
- `primary`: filled ink; the one next step on a screen or sheet.
- `stop`: white on solid red (`#CB2F26`), light and dark alike, with the filled stop square. Only for Stop, while the assistant works.
- `secondary(On::Canvas | On::Sheet)`: white + hairline + small shadow on the canvas; the well + hairline on a sheet. Every button has a visible fill and edge at rest.
- `choice`: an answer option. Filled and outlined at rest; picked turns cobalt with a filled ring and a check.
- `input`, `text_area`: kit editing in our frame. Well on a sheet, white on the canvas, cobalt ring on focus.
- `chip`: tinted status, never pressable.
- `status`: icon (or spinner) and words in a tone, for a single line of state.
- `list_row`: rows on a surface; well on hover and while selected.
- `icon_button(icon, label, Plain | On | Danger)`: a 28 pt square on a sheet, the well and a hairline at rest, a tooltip and accessible name from the label. `On` is the cobalt tint (pinned, menu open); `Danger` tints red on hover. Two or three at most; more go in a menu behind "More" (`menu`, `menu_action`).
- `dotted`: facts on one line split by middots (`Moniepoint · Lagos, hybrid`), instead of an icon per fact.
- `top_bar`: the bar across the top of every screen, the same height everywhere: Jobs and Applications put their search in it, Profile its tabs, the Assistant the open chat's name (its own while the chat is new). `bar_column` lines it up with a reading column. It stays put, text fades out as it scrolls under it, and dragging it moves the window.
- `tabs`, `tab`: parts of one screen (Profile), in its top bar. Never a second sidebar.
- `segmented`, `segment`: a switch where one is always on (CV or letter, level, appearance). An answer still to give is a `choice`.
- `steps`: work in known steps, ticked off as it goes, instead of a paragraph about waiting.
- `tag`: one thing in a list the person keeps. Only its × (`tag_remove`) takes it out, never a click on the words. Never "separate with commas". Past 12 a list folds to 10 with "Show all"; a warning about several entries is one line, with the entries marked.
- `file_chip`: a document going with a message, in its own icon and colour; its end is the × or, while it is read, a spinner. `drop_here`: laid over a part of the screen while files are dragged on it.
- `composer_frame`, `answer_row`: a question from the assistant takes the composer's place, one part at a time: offered answers as rows with a number key, the person's own words in a white `answer_area` under them on a muted `composer_tray`, Next or Send. The same piece sits in a job's detail. A draft in the composer waits and comes back.
- `pick`: one entry of a suggestion, ticked or not.
- `rail`, `rail_item`, `rail_icon_button`: the sidebar and its items. Collapses to an icon-only rail with hover tooltips. The selected item is a raised tab (white in light, the well in dark) with a hairline. On a Mac the window's buttons are pinned at the rail's top left (`TRAFFIC_LIGHTS`) beside the collapse button. Navigation starts below them. The version and update check sit at the foot. The saved chats are one-line rows under Assistant in its three columns: a mark under the icon (only while the assistant works or waits), the name in meta type under the name, and how long ago, or a pin, under the plus. Only one item is raised at a time: the open chat or, when its row is out of sight, Assistant.
- `rail_item_button`: a 24 pt icon button at the end of a rail item (new chat), filled against the item's own fill. `rail_fold`: the arrow after its name, quiet until the pointer or the keyboard is on the item.
- `rail_row_actions`, `rail_row_button`: what can be done with a chat (delete, pin), over the end of its row while the pointer or the keyboard is on it. Nothing moves; the name fades out under them. The one place where actions wait for a hover, as a row is too short for buttons at rest.
- `need_count`: how many things wait for the person, a small cobalt pill.
- `notice`: an icon in a tinted circle with words beside it. No coloured box.
- `employer_logo` / `employer_tile`: the company's cached logo (`jobs/<id>/logo.png`) on a crisp light badge so dark marks read cleanly in dark mode, falling back to the company initial on a colour hashed from the name.
- `brand_mark`, `app_mark`, `empty_state`, `section`, `tile`.

## Rules a change must keep

1. Two surfaces for content, canvas and sheet, plus the rail for the sidebar; the well is for controls. Never a bordered box inside a bordered box. Lists are rows with space and hairlines, never a box per item.
2. A control's fill always differs from the fill right behind it. Nothing interactive is transparent on a tint.
3. Cobalt only for selection, focus, links and what needs the person. Status colours only as tints on chips, the score and small icons; the one solid red is Stop.
4. Hierarchy from size, weight and space before boxes or colour.
5. Reading screens are one column at most 760 wide. In Jobs, the list is rows on the canvas; with no job open it fills the page, with where each stands on the right. An open job fills the right of the page: its name on top, the findings scrolling, and the next step always in reach at the foot. It says one thing once: the verdict in a word, then why.
6. An icon always has a label or accessible name beside it, and colour is never the only signal.
7. Brand marks only name the thing itself; never redraw a logo. Employer logos are fetched once off the UI thread and cached per job in `jobs/<id>/logo.png`; nothing is fetched while drawing.
8. Light and dark follow the computer unless the person picks one under Profile > Settings.
9. The people using this are not technical. One way to do a thing, one question a setup screen, one primary button in view. Say a thing once: a group's title is not repeated in its rows, a tab's name not in a heading. Numbers in the sidebar only count what waits for the person. Detail stays folded until asked for. Every failure offers a next step they can take themselves, and nothing is deleted without asking.
