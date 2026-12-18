# Paper and Ink

The app is a well-set document about your job search: warm paper, a few white sheets laid on it, and near-black ink doing the work. One cobalt accent marks only what needs you, so the screen stays calm until it matters.

`look.rs` is the only place colours, radii, shadows, sizes and type are defined. Screens use its names.

## Tokens

| | Light | Dark | Use |
|---|---|---|---|
| canvas | `#F5F3EE` | `#151412` | the window |
| sheet | `#FFFFFF` | `#1E1D1A` | raised sheets |
| rail / hover | `#ECE9E2` `#E3DFD6` | `#1C1B18` `#25241F` | the sidebar, set off by a hairline on its inner edge |
| well / hover / press | `#EFECE6` `#E7E3DB` `#DFDAD0` | `#2A2925` `#33312D` `#3B3934` | inputs, secondary buttons on a sheet, hover, selection |
| line / line strong | `#E7E3DC` `#D3CEC4` | `#2F2D29` `#46433D` | hairlines; an edge that must read (a choice at rest) |
| ink / ink 2 / hint | `#1B1A17` `#5E5B54` `#8C887F` | `#EDEAE3` `#AAA69D` `#7F7B72` | text |
| accent / tint | `#2F5BEA` `#EAEFFD` | `#86A2FF` `#222B45` | selection, focus, links, "this needs you" |
| good, caution, bad, neutral | soft tint + ink each | same, dark | chips, the score, small icons only |

- Radius: 10 controls, 18 sheets, fully round chips and choices.
- Height: 38 controls, 30 small, 24 chips.
- Space: 4-point grid; gaps 8, 12, 20, 32; sheets pad 24.
- Shadow: sheets in light mode get two soft layers (1/2 and 6/20, 5 %); in dark mode a hairline instead.
- Type (Inter): title 26/600 tight, section 18/600, body 14.5/400 at 22 line height, label 13.5/520, meta 12.5, score 44/600 tabular.
- Icons: Lucide, one stroke, 18 or 14. Brand marks: Simple Icons where it has them, else a lettered square.

## Components

- `sheet`: the one raised surface. A screen's detail, a question, a group of fields.
- `primary`: filled ink; the one next step on a screen or sheet.
- `stop`: white on solid red (`#CB2F26`), light and dark alike, with the filled stop square. Only for Stop, while the assistant works.
- `secondary(On::Canvas | On::Sheet)`: white + hairline + small shadow on the canvas; the well + hairline on a sheet. Every button has a visible fill and edge at rest.
- `choice`: an answer option. Filled and outlined at rest; picked turns cobalt with a filled ring and a check.
- `input`, `text_area`: kit editing in our frame. Well on a sheet, white on the canvas, cobalt ring on focus.
- `chip`: tinted status, never pressable. `figure_chip` for a score in a list.
- `status`: icon (or spinner) and words in a tone, for a single line of state.
- `list_row`: rows on a surface; well on hover; selected is the well plus a 3 pt cobalt bar.
- `icon_button(icon, label, Plain | On | Danger)`: a 30 pt square on a sheet, the well and a hairline at rest, a tooltip and accessible name from the label. `On` is the cobalt tint (pinned, menu open); `Danger` tints red on hover. For housekeeping beside a sheet's main actions, so they never wrap into a wall of pills.
- `dotted`: facts on one line split by middots (`Moniepoint · Lagos, hybrid`), instead of an icon per fact.
- `rail`, `rail_item`, `rail_icon_button`: the sidebar and its items. Collapses to an icon-only rail with hover tooltips. The selected item is a raised tab (white with a soft lift in light, the well in dark) with the cobalt bar. The app's mark and name sit on one line when expanded, with no tagline. On a Mac the window's buttons are pinned at the rail's top left (`TRAFFIC_LIGHTS`) in their own band, with the mark lined up under the close button; the collapsed rail is as wide as the three buttons.
- `notice`: an icon in a tinted circle with words beside it. No coloured box.
- `employer_logo` / `employer_tile`: the company's cached logo (`jobs/<id>/logo.png`) on a crisp light badge so dark marks read cleanly in dark mode, falling back to the company initial on a colour hashed from the name.
- `brand_mark`, `app_mark`, `empty_state`, `page_header`, `section`, `meter`, `tile`.

## Rules a change must keep

1. Two surfaces for content, canvas and sheet, plus the rail for the sidebar; the well is for controls. Never a bordered box inside a bordered box. Lists are rows with space and hairlines, never a box per item.
2. A control's fill always differs from the fill right behind it. Nothing interactive is transparent on a tint.
3. Cobalt only for selection, focus, links and what needs the person. Status colours only as tints on chips, the score and small icons; the one solid red is Stop.
4. Hierarchy from size, weight and space before boxes or colour.
5. Reading screens are one column at most 760 wide. In Jobs, the list is rows on the canvas with inset hairlines; with no job open it fills the page, a row a line with where it stands on the right; beside an open job the rows are set a size smaller (label type, 24 pt logo) so titles wrap less. An open job is one sheet beside it (close with its ×, Escape, or its row); inside it, the header (employer, utilities, title, main actions on one row) ends in a hairline, then sections are separated by space and a title.
6. An icon always has a label or accessible name beside it, and colour is never the only signal.
7. Brand marks only name the thing itself; never redraw a logo. Employer logos are fetched once off the UI thread and cached per job in `jobs/<id>/logo.png`; nothing is fetched while drawing.
8. Light and dark follow the system; there is no theme setting.
