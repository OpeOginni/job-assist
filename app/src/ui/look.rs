//! Paper and Ink: the app's visual system, and the only place colours, radii, shadows and type
//! sizes are defined. Screens build from the pieces here and use its names. `STYLE.md` beside
//! this file says what the style is and which rules a change must keep.
//!
//! rune-kit is still used for what it does well (text editing, the spinner, scroll bars); its
//! palette is overwritten with ours so those pieces wear the same ink. Every visible control is
//! drawn here from Rune primitives.

use std::cell::OnceCell;

use rune::{
    Color, El, Icon, Pixels, ScrollSpec, Shadow, TextEdit, TextStyle, Tx, col, el, icon, row, text,
};
use rune_kit::{Kit, Loader, ScrollBar, ScrollBarStyle, TextArea, TextInput};

use super::icons;

// ---- Tokens -------------------------------------------------------------------------------------

/// Spacing, on a 4-point grid. Gaps between things are 8, 12, 20 or 32.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 20.0;
    pub const XL: f32 = 32.0;
    /// Inside a sheet.
    pub const SHEET: f32 = 24.0;
}

/// Corner radii.
pub mod radius {
    /// Buttons, inputs, rows, tiles.
    pub const CONTROL: f32 = 8.0;
    /// Sheets.
    pub const SHEET: f32 = 12.0;
}

/// Control heights.
pub const CONTROL_H: f32 = 34.0;
pub const CONTROL_H_SMALL: f32 = 28.0;
/// The one big choice on a setup screen.
pub const CONTROL_H_LARGE: f32 = 44.0;
/// Status chips.
pub const CHIP_H: f32 = 24.0;

/// Icon sizes: the two there are.
pub const ICON: f32 = 16.0;
pub const ICON_SMALL: f32 = 14.0;
/// A brand mark standing for a product in a tile (sign-in, the extension).
pub const BRAND_MARK: f32 = 22.0;

/// Reading width: setup, profile and applications are one column no wider than this.
pub const READ_W: f32 = 760.0;
/// The widest the jobs list grows when it has the page to itself.
pub const WIDE_W: f32 = 960.0;
/// The bar across the top of a screen: its title or search, and its action.
pub const TOP_BAR_H: f32 = 58.0;

/// Type, all in the bundled Inter. Hierarchy comes from size, weight and space first.
pub mod ty {
    use rune::TextStyle;
    /// The one line on a setup screen.
    pub const DISPLAY: TextStyle = TextStyle::new(28.0, 600.0).lh(35.0).tracking(-0.6);
    /// A screen's title.
    pub const TITLE: TextStyle = TextStyle::new(24.0, 600.0).lh(30.0).tracking(-0.4);
    /// The open job's title.
    pub const HEADLINE: TextStyle = TextStyle::new(20.0, 600.0).lh(26.0).tracking(-0.3);
    /// A section's title, a sheet's heading, a question.
    pub const SECTION: TextStyle = TextStyle::new(16.0, 600.0).lh(23.0).tracking(-0.1);
    /// Reading text.
    pub const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0);
    /// A row's name, a field's name.
    pub const BODY_STRONG: TextStyle = TextStyle::new(14.0, 560.0).lh(21.0);
    /// Buttons, chips' bigger sibling, nav items.
    pub const LABEL: TextStyle = TextStyle::new(13.5, 520.0).lh(18.0);
    /// A row's name where rows are tight.
    pub const LABEL_STRONG: TextStyle = TextStyle::new(13.5, 620.0).lh(18.0).tracking(-0.1);
    /// Hints, meta lines, captions, eyebrows.
    pub const META: TextStyle = TextStyle::new(12.5, 400.0).lh(18.0);
    pub const META_STRONG: TextStyle = TextStyle::new(12.5, 560.0).lh(18.0);
    /// How long ago, at the end of a row in the sidebar.
    pub const AGO: TextStyle = TextStyle::new(11.5, 400.0).lh(18.0).features("'tnum' 1");
    /// A count beside a title.
    pub const FIGURE: TextStyle = TextStyle::new(13.5, 600.0).lh(18.0).features("'tnum' 1");
}

fn hex(s: &str) -> Color {
    rune::color::hex(s).expect("a valid colour")
}

/// A status colour: ink for words and icons, a soft tint behind them.
#[derive(Clone, Copy, Debug)]
pub struct Tint {
    pub fg: Color,
    pub bg: Color,
}

/// Every colour on screen, for light or dark.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The warm paper the window is.
    pub canvas: Color,
    /// Raised sheets.
    pub sheet: Color,
    /// The sidebar: a deeper paper, set off from the canvas by a hairline.
    pub rail: Color,
    pub rail_hover: Color,
    /// Inputs, hover and selection.
    pub well: Color,
    pub well_hover: Color,
    pub well_press: Color,
    /// Hairlines.
    pub line: Color,
    /// An outline that must read as an edge (a choice at rest).
    pub line_strong: Color,
    /// Text.
    pub ink: Color,
    pub ink_2: Color,
    pub hint: Color,
    /// The primary button.
    pub ink_hover: Color,
    pub ink_press: Color,
    pub on_ink: Color,
    /// Cobalt: selection, focus, links, "this needs you".
    pub accent: Color,
    pub accent_tint: Color,
    pub good: Tint,
    pub caution: Tint,
    pub bad: Tint,
    pub neutral: Tint,
    /// The Stop button, the same in light and dark: its fill, hover and press, and what is on it.
    pub stop: [Color; 4],
    /// Shadow colour (light only).
    pub shade: Color,
}

const STOP: [&str; 4] = ["#CB2F26", "#B42318", "#8F1C13", "#FFFFFF"];

impl Palette {
    pub fn light() -> Self {
        Palette {
            canvas: hex("#F7F5F1"),
            sheet: hex("#FFFFFF"),
            rail: hex("#F0EDE7"),
            rail_hover: hex("#E7E3DB"),
            well: hex("#F0EDE7"),
            well_hover: hex("#E7E3DB"),
            well_press: hex("#DFDAD0"),
            line: hex("#E4E0D8"),
            line_strong: hex("#D3CEC4"),
            ink: hex("#1B1A17"),
            ink_2: hex("#5E5B54"),
            hint: hex("#6F6A61"),
            ink_hover: hex("#34322D"),
            ink_press: hex("#000000"),
            on_ink: hex("#F5F3EE"),
            accent: hex("#2F5BEA"),
            accent_tint: hex("#EAEFFD"),
            good: Tint {
                fg: hex("#1E7348"),
                bg: hex("#E4F2E9"),
            },
            caution: Tint {
                fg: hex("#8F5300"),
                bg: hex("#FBF0DC"),
            },
            bad: Tint {
                fg: hex("#B42318"),
                bg: hex("#FCE9E6"),
            },
            neutral: Tint {
                fg: hex("#5E5B54"),
                bg: hex("#E9E5DE"),
            },
            stop: STOP.map(hex),
            shade: hex("#1B1A17"),
        }
    }

    pub fn dark() -> Self {
        Palette {
            canvas: hex("#131210"),
            sheet: hex("#24221E"),
            rail: hex("#1B1A17"),
            rail_hover: hex("#26241F"),
            well: hex("#302E29"),
            well_hover: hex("#393731"),
            well_press: hex("#423F39"),
            line: hex("#3A3832"),
            line_strong: hex("#504D46"),
            ink: hex("#EDEAE3"),
            ink_2: hex("#B3AFA6"),
            hint: hex("#9E998F"),
            ink_hover: hex("#FFFFFF"),
            ink_press: hex("#D6D2C9"),
            on_ink: hex("#131210"),
            accent: hex("#86A2FF"),
            accent_tint: hex("#222B45"),
            good: Tint {
                fg: hex("#7BD19F"),
                bg: hex("#1D3226"),
            },
            caution: Tint {
                fg: hex("#EBBE6E"),
                bg: hex("#3A2F19"),
            },
            bad: Tint {
                fg: hex("#F3968B"),
                bg: hex("#3E211D"),
            },
            neutral: Tint {
                fg: hex("#B3AFA6"),
                bg: hex("#383630"),
            },
            stop: STOP.map(hex),
            shade: hex("#000000"),
        }
    }
}

/// The look for one window: our palette, and a kit dressed in it for the pieces kept from
/// rune-kit.
pub struct Look {
    pub dark: bool,
    pub c: Palette,
    pub kit: Kit,
}

impl Look {
    pub fn new(dark: bool) -> Self {
        let c = if dark {
            Palette::dark()
        } else {
            Palette::light()
        };
        let mut kit = Kit::neutral(dark);
        // The kit draws text editing, the spinner and scroll bars; give them our ink.
        kit.c.text_base = c.ink;
        kit.c.text_strong = c.ink;
        kit.c.text_muted = c.ink_2;
        kit.c.text_faint = c.hint;
        kit.c.text_accent = c.accent;
        kit.c.icon_base = c.ink;
        kit.c.icon_muted = c.ink_2;
        kit.c.icon_faint = c.hint;
        kit.c.border_focus = c.accent;
        kit.c.border_base = c.line;
        kit.c.border_weak = c.line;
        // Dialogs (the document preview) are sheets.
        kit.c.layer_01 = c.sheet;
        kit.metrics.dialog = Some(rune_kit::DialogMetrics {
            radius: radius::SHEET,
            ..rune_kit::DialogMetrics::kit(&kit)
        });
        Look { dark, c, kit }
    }
}

/// What a control sits on. Rule: a control's fill always differs from the fill behind it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    Canvas,
    Sheet,
}

/// What a status, chip or line is saying, so colour always means the same thing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Good,
    Caution,
    Bad,
    /// Needs the person: cobalt.
    Accent,
    Quiet,
}

impl Tone {
    pub fn tint(self, t: &Look) -> Tint {
        match self {
            Tone::Good => t.c.good,
            Tone::Caution => t.c.caution,
            Tone::Bad => t.c.bad,
            Tone::Accent => Tint {
                fg: t.c.accent,
                bg: t.c.accent_tint,
            },
            Tone::Quiet => t.c.neutral,
        }
    }
}

/// A raised edge: a hairline, and in light mode a tight shadow under it.
fn lift(e: El, t: &Look, strength: f32) -> El {
    let e = e.border(1.0, t.c.line);
    if t.dark {
        return e;
    }
    e.box_shadow(Shadow {
        y: 1.0,
        blur: 2.0,
        color: t.c.shade.alpha(0.05 * strength),
        ..Shadow::default()
    })
}

/// What floats over the screen casts a real shadow.
fn float(e: El, t: &Look) -> El {
    lift(e, t, 1.0).box_shadow(Shadow {
        y: 8.0,
        blur: 24.0,
        color: t.c.shade.alpha(if t.dark { 0.4 } else { 0.12 }),
        ..Shadow::default()
    })
}

// ---- Text ---------------------------------------------------------------------------------------

/// Wrapping text in one style and colour. Every block of words goes through here, so none runs
/// off the edge.
/// Reading text: it wraps, and the person can drag across it to select and copy it. Text on a
/// button or a one-line row is [`line`], which they can't.
pub fn words(content: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(content.into())
        .font(style)
        .color(color)
        .selectable(true)
        .wrap()
        .w_full()
        .min_w(0.0)
}

pub fn body(content: impl Into<String>, t: &Look) -> El {
    words(content, ty::BODY, t.c.ink)
}

/// Secondary reading text.
pub fn body_2(content: impl Into<String>, t: &Look) -> El {
    words(content, ty::BODY, t.c.ink_2)
}

pub fn hint(content: impl Into<String>, t: &Look) -> El {
    words(content, ty::META, t.c.hint)
}

pub fn meta(content: impl Into<String>, t: &Look) -> El {
    words(content, ty::META, t.c.ink_2)
}

/// A section's title.
pub fn heading(content: impl Into<String>, t: &Look) -> El {
    words(content, ty::SECTION, t.c.ink)
        .role("heading")
        .level(2)
}

/// A file's name for a button, cut in the middle when long so its ending still shows.
pub fn short_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= 36 {
        return name.to_owned();
    }
    let part = |c: &[char]| c.iter().collect::<String>();
    format!(
        "{}…{}",
        part(&chars[..22]),
        part(&chars[chars.len() - 12..])
    )
}

/// One line that ends in "…" when it does not fit.
pub fn line(content: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(content.into())
        .font(style)
        .color(color)
        .truncate()
        .min_w(0.0)
        .shrink()
}

/// An icon in a colour; decoration, so assistive tech skips it (its words carry the meaning).
pub fn glyph(i: &'static Icon, size: f32, color: Color) -> El {
    icon(i, size).color(color).a11y_hidden()
}

/// An icon and a few words on one line: meta lines, statuses.
pub fn with_icon(
    i: &'static Icon,
    content: impl Into<String>,
    style: TextStyle,
    color: Color,
    icon_color: Color,
) -> El {
    row()
        .gap(6.0)
        .center_y()
        .min_w(0.0)
        .shrink()
        .child(glyph(i, ICON_SMALL, icon_color))
        .child(line(content, style, color))
}

// ---- Surfaces -----------------------------------------------------------------------------------

/// A raised white sheet on the canvas.
pub fn sheet(t: &Look) -> El {
    lift(
        col()
            .w_full()
            .radius(radius::SHEET)
            .fill(t.c.sheet)
            .padding(space::SHEET)
            .gap(space::L),
        t,
        1.0,
    )
}

/// A hairline between rows.
pub fn rule(t: &Look) -> El {
    el().w_full().h(1.0).fill(t.c.line).a11y_hidden()
}

/// A vertically scrolling area. The bar shows while the pointer is over it or it scrolls, so a
/// mouse without a wheel (common on Windows) still has a thumb to drag.
pub fn scroll_area(key: &str, content: El, t: &Look) -> El {
    scroll_area_with(key, content, false, t)
}

/// A scrolling area that stays at its end as content arrives, like a conversation.
pub fn scroll_area_at_end(key: &str, content: El, t: &Look) -> El {
    scroll_area_with(key, content, true, t)
}

/// How far text fades out as it slides under a bar.
const FADE: f32 = 20.0;

fn scroll_area_with(key: &str, content: El, stick_bottom: bool, t: &Look) -> El {
    // In a lane of its own beside the content, never over the ends of its lines.
    let style = ScrollBarStyle::scroll_view(&t.kit)
        .thumb(t.c.line_strong)
        .thumb_hover(t.c.hint)
        .gutter();
    col()
        .key(key.to_owned())
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom })
        // Text dims before it meets the bar above or below, instead of being cut off.
        .scroll_edge_fade(FADE)
        // A drag selects across all of the screen's text, as on a web page.
        .selection_group(true)
        .child(content)
        .scroll_bar_styled(style)
        .grow(1.0)
        .shrink()
        .min_h(0.0)
}

// ---- Buttons ------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Filled ink: the one thing to do next.
    Primary,
    /// Everything else that is a button.
    Secondary,
    /// Red: ends what is running.
    Stop,
}

/// A button. Build with [`primary`] or [`secondary`], then `.icon`, `.small`, and
/// `.press`/`.press_tx`/`.busy`.
pub struct Button {
    label: String,
    kind: Kind,
    on: On,
    icon: Option<&'static Icon>,
    /// A brand's mark before the label, in its own colour.
    mark: Option<El>,
    /// An icon after the label (a forward arrow, a menu's chevron); a leading icon may sit too.
    end: Option<&'static Icon>,
    small: bool,
    large: bool,
    busy: bool,
    disabled: bool,
}

pub fn primary(label: impl Into<String>) -> Button {
    Button {
        label: label.into(),
        kind: Kind::Primary,
        on: On::Sheet,
        icon: None,
        mark: None,
        end: None,
        small: false,
        large: false,
        busy: false,
        disabled: false,
    }
}

/// The red button that ends what is running.
pub fn stop(label: impl Into<String>) -> Button {
    Button {
        kind: Kind::Stop,
        ..primary(label)
    }
}

pub fn secondary(label: impl Into<String>, on: On) -> Button {
    Button {
        label: label.into(),
        kind: Kind::Secondary,
        on,
        icon: None,
        mark: None,
        end: None,
        small: false,
        large: false,
        busy: false,
        disabled: false,
    }
}

impl Button {
    /// An icon before the label.
    pub fn icon(mut self, i: &'static Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// A brand's mark before the label, in place of an icon.
    pub fn mark(mut self, mark: El) -> Self {
        self.mark = Some(mark);
        self
    }
    /// An icon after the label (a forward arrow).
    pub fn icon_end(mut self, i: &'static Icon) -> Self {
        self.end = Some(i);
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    /// The full width of its column and taller: the one choice on a setup screen.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }
    /// Working: a spinner instead of the icon, and no press.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Shown but not usable yet; say nearby what would make it usable.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn build(self, t: &Look) -> El {
        let c = &t.c;
        let (h, px, icon_size) = if self.large {
            (CONTROL_H_LARGE, 16.0, ICON)
        } else if self.small {
            (CONTROL_H_SMALL, space::M, ICON_SMALL)
        } else {
            (CONTROL_H, 14.0, ICON)
        };
        let (fg, fill, hover, press) = match (self.kind, self.on) {
            (Kind::Stop, _) => (c.stop[3], c.stop[0], c.stop[1], c.stop[2]),
            (Kind::Primary, _) => (c.on_ink, c.ink, c.ink_hover, c.ink_press),
            (Kind::Secondary, On::Canvas) => (c.ink, c.sheet, c.sheet, c.well),
            (Kind::Secondary, On::Sheet) => (c.ink, c.well, c.well_hover, c.well_press),
        };
        let mark = if self.busy {
            Some(spinner(icon_size, fg, t))
        } else {
            self.mark
                .or_else(|| self.icon.map(|i| glyph(i, icon_size, fg)))
        };
        let label = text(self.label.clone())
            .font(ty::LABEL)
            .color(fg)
            .single_line();
        let mut b = row()
            .role("button")
            .label(self.label)
            .h(h)
            .px(px)
            .gap(space::S)
            .center()
            .self_start()
            .radius(radius::CONTROL)
            .fill(fill);
        if self.large {
            b = b.w_full();
        }
        // While busy, the spinner takes the trailing icon's place when there is no leading one.
        let (mark, end) = match (self.icon, self.busy) {
            (None, true) => (None, mark),
            _ => (mark, self.end.map(|i| glyph(i, icon_size, fg))),
        };
        b = b.children(mark).child(label).children(end);
        if self.kind == Kind::Secondary {
            b = match self.on {
                On::Canvas => lift(b.border(1.0, c.line), t, 0.8).hover_border(c.line_strong),
                On::Sheet => b.border(1.0, c.line).hover_border(c.line_strong),
            };
        }
        if self.busy {
            return b.aria_disabled(true);
        }
        if self.disabled {
            return b.opacity(0.4).aria_disabled(true);
        }
        b.focusable(true)
            .hover_fill(hover)
            .press_fill(press)
            .focus_ring(2.0, 2.0, c.accent)
    }
}

// ---- Fields -------------------------------------------------------------------------------------

/// The line round a field being typed in. It sits on the field's own edge: these frames clip what
/// they hold, and a ring outside them would be clipped away too.
const FOCUS_W: f32 = 1.5;

/// A field's frame: the well on a sheet, white with a hairline on the canvas; no border on the
/// sheet; a cobalt ring while focused.
fn field_frame(on: On, t: &Look) -> El {
    let c = &t.c;
    let e = col()
        .w_full()
        .radius(radius::CONTROL)
        .focus_within_ring(FOCUS_W, -FOCUS_W, c.accent)
        .clip_rounded(radius::CONTROL);
    match on {
        On::Sheet => e.fill(c.well),
        On::Canvas => lift(e.fill(c.sheet).border(1.0, c.line), t, 0.6),
    }
}

/// What Return in a field does.
pub type Submit<S> = Box<dyn Fn(&mut S, &mut Tx)>;

/// A one-line text field. The kit edits; we draw.
pub struct Input<'a> {
    edit: &'a TextEdit,
    label: String,
    placeholder: String,
    on: On,
    leading: Option<&'static Icon>,
    secure: bool,
}

pub fn input<'a>(
    edit: &'a TextEdit,
    label: impl Into<String>,
    placeholder: impl Into<String>,
    on: On,
) -> Input<'a> {
    Input {
        edit,
        label: label.into(),
        placeholder: placeholder.into(),
        on,
        leading: None,
        secure: false,
    }
}

impl Input<'_> {
    pub fn leading(mut self, i: &'static Icon) -> Self {
        self.leading = Some(i);
        self
    }
    /// Shows dots instead of what is typed (an API key).
    pub fn secure(mut self) -> Self {
        self.secure = true;
        self
    }
    pub fn build<S: 'static>(
        self,
        get: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        submit: Option<Submit<S>>,
        t: &Look,
    ) -> El {
        self.build_with(get, submit, None, t)
    }

    /// Like [`Self::build`], with `change` called after every edit, once the text has changed.
    pub fn build_live<S: 'static>(
        self,
        get: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        change: Submit<S>,
        submit: Option<Submit<S>>,
        t: &Look,
    ) -> El {
        self.build_with(get, submit, Some(change), t)
    }

    fn build_with<S: 'static>(
        self,
        get: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        submit: Option<Submit<S>>,
        change: Option<Submit<S>>,
        t: &Look,
    ) -> El {
        let mut field = TextInput::new(self.edit)
            .plain()
            .width(None)
            .height(CONTROL_H)
            .text_style(ty::BODY)
            .label(self.label)
            .placeholder(self.placeholder)
            .on_edit(get);
        if self.secure {
            field = field.secure();
        }
        if let Some(i) = self.leading {
            field = field.leading(glyph(i, ICON_SMALL, t.c.hint));
        }
        if let Some(f) = submit {
            field = field.on_submit(move |s: &mut S, tx: &mut Tx| f(s, tx));
        }
        if let Some(f) = change {
            field = field.on_change(move |s: &mut S, tx: &mut Tx| f(s, tx));
        }
        let pad_l = if self.leading.is_some() { 4.0 } else { 6.0 };
        let mut frame = field_frame(self.on, t).child(
            row()
                .w_full()
                .pl(pad_l)
                .pr(6.0)
                .gap(space::S)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(field.build(&t.kit)),
                ),
        );
        frame = frame.min_h(CONTROL_H);
        frame
    }
}

/// A text area: the well, no border, a cobalt ring while focused.
pub fn text_area<S: 'static>(
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    rows: usize,
    get: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    t: &Look,
) -> El {
    field_frame(On::Sheet, t).padding(6.0).child(
        TextArea::new(edit)
            .plain()
            .width(None)
            .label(label.to_owned())
            .placeholder(placeholder.to_owned())
            .rows(rows)
            .on_edit(get)
            .build(&t.kit),
    )
}

/// A chat composer: a white sheet on the canvas holding a message box that grows with what is
/// typed (`min_rows` to `max_rows`, then it scrolls), and a toolbar under it with `left` and
/// `right` controls (New chat; the model and Send). `above` sits over the message: the documents
/// going with it. Return sends; Shift+Return starts a new line.
#[allow(clippy::too_many_arguments)]
pub fn composer<S: 'static>(
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    rows: (usize, usize),
    get: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    submit: Submit<S>,
    above: Option<El>,
    left: Vec<El>,
    right: Vec<El>,
    t: &Look,
) -> El {
    let area = TextArea::new(edit)
        .plain()
        .width(None)
        .auto_grow(rows.0, rows.1)
        .label(label.to_owned())
        .placeholder(placeholder.to_owned())
        .on_edit(get)
        .on_submit(move |s: &mut S, tx: &mut Tx| submit(s, tx))
        .build(&t.kit);
    composer_frame(t)
        .focus_within_ring(FOCUS_W, -FOCUS_W, t.c.accent)
        .children(above)
        .child(col().w_full().px(space::XS).child(area))
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .children(left)
                .child(el().grow(1.0))
                .children(right),
        )
}

/// What the composer is drawn in. A question from the assistant takes the composer's place in the
/// same frame.
pub fn composer_frame(t: &Look) -> El {
    let c = &t.c;
    lift(
        col()
            .w_full()
            .radius(radius::SHEET)
            .fill(c.sheet)
            .border(1.0, c.line)
            .clip_rounded(radius::SHEET)
            .padding(space::S)
            .gap(space::XS),
        t,
        1.0,
    )
}

/// The foot of a [`composer_frame`], on the muted fill out to the frame's edges: where the person
/// types and moves on, set apart from what they are asked above it.
pub fn composer_tray(t: &Look) -> El {
    // No set width: a full one would stop short of the far edge.
    col()
        .mx(-space::S)
        .mb(-space::S)
        .padding(space::S)
        .gap(space::S)
        .fill(t.c.well)
}

/// A text field on a [`composer_tray`] that grows with what is typed: white with a hairline, so it
/// looks like somewhere to type. Return sends; Shift+Return starts a new line.
pub fn answer_area<S: 'static>(
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    get: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    submit: Submit<S>,
    t: &Look,
) -> El {
    let area = TextArea::new(edit)
        .plain()
        .width(None)
        .auto_grow(1, 6)
        .label(label.to_owned())
        .placeholder(placeholder.to_owned())
        .on_edit(get)
        .on_submit(move |s: &mut S, tx: &mut Tx| submit(s, tx))
        .build(&t.kit);
    field_frame(On::Canvas, t).padding(2.0).child(area)
}

/// One offered answer to a question: a row with a ring, and the number key that picks it.
pub fn answer_row(n: usize, label: &str, picked: bool, t: &Look) -> El {
    let c = &t.c;
    let ring = if picked {
        el().size(18.0, 18.0)
            .radius(9.0)
            .center()
            .fill(c.accent)
            .child(glyph(&icons::CHECK, 12.0, c.sheet).icon_stroke_scale(1.4))
    } else {
        el().size(18.0, 18.0)
            .radius(9.0)
            .fill(c.sheet)
            .border(1.5, c.line_strong)
    };
    row()
        .role("radio")
        .label(label.to_owned())
        .checked(picked)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.accent)
        .w_full()
        .px(space::S)
        .py(7.0)
        .gap(10.0)
        .items_start()
        .radius(radius::CONTROL)
        .fill(if picked {
            c.accent_tint
        } else {
            c.well.alpha(0.0)
        })
        .hover_fill(if picked { c.accent_tint } else { c.well })
        .press_fill(c.well_press)
        .child(ring.mt(1.5))
        .child(
            text(label.to_owned())
                .font(if picked { ty::BODY_STRONG } else { ty::BODY })
                .color(c.ink)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children((n <= 9).then(|| {
            el().size(20.0, 20.0)
                .center()
                .radius(5.0)
                .border(1.0, c.line)
                .a11y_hidden()
                .child(text(n.to_string()).font(ty::META).color(c.hint))
        }))
}

// ---- Menus --------------------------------------------------------------------------------------

/// A small menu that opens from a button: a narrow sheet of [`menu_item`] rows.
pub fn menu(w: f32, t: &Look) -> El {
    float(
        col()
            .w(w)
            .radius(radius::CONTROL + 4.0)
            .fill(t.c.sheet)
            .padding(space::XS)
            .gap(2.0),
        t,
    )
}

/// A quiet heading over a group of [`menu_item`] rows.
pub fn menu_heading(label: &str, t: &Look) -> El {
    line(label.to_owned(), ty::META_STRONG, t.c.hint)
        .role("heading")
        .px(space::S)
        .pt(space::XS)
        .pb(2.0)
}

/// One choice in a [`menu`]: a short row, the well on hover, a cobalt check when picked.
pub fn menu_item(mark: Option<El>, label: &str, picked: bool, t: &Look) -> El {
    let c = &t.c;
    row()
        .role("menuitemradio")
        .label(label.to_owned())
        .checked(picked)
        .focusable(true)
        .w_full()
        .h(CONTROL_H_SMALL)
        .px(space::S)
        .gap(space::S)
        .center_y()
        .radius(radius::CONTROL - 2.0)
        .fill(if picked { c.well } else { c.sheet })
        .hover_fill(c.well)
        .press_fill(c.well_press)
        .focus_ring(2.0, 0.0, c.accent)
        .children(mark)
        .child(line(label.to_owned(), ty::LABEL, c.ink).grow(1.0))
        .children(picked.then(|| glyph(&icons::CHECK, ICON_SMALL, c.accent)))
}

/// Something to do, in a [`menu`]: an icon and words.
pub fn menu_action(i: &'static Icon, label: &str, danger: bool, t: &Look) -> El {
    let c = &t.c;
    let (fg, mark, hover) = if danger {
        (c.bad.fg, c.bad.fg, c.bad.bg)
    } else {
        (c.ink, c.ink_2, c.well)
    };
    row()
        .role("menuitem")
        .label(label.to_owned())
        .focusable(true)
        .w_full()
        .h(CONTROL_H_SMALL + 2.0)
        .px(space::S)
        .gap(space::S)
        .center_y()
        .radius(radius::CONTROL - 2.0)
        .fill(c.sheet)
        .hover_fill(hover)
        .press_fill(c.well_press)
        .focus_ring(2.0, 0.0, c.accent)
        .child(glyph(i, ICON_SMALL, mark))
        .child(line(label.to_owned(), ty::LABEL, fg).grow(1.0))
}

// ---- Choice -------------------------------------------------------------------------------------

/// An answer option: a pill with a radio ring. At rest it is filled and outlined so it never
/// blends into the sheet; picked, it turns cobalt and the ring fills with a check.
pub fn choice(label: &str, picked: bool, t: &Look) -> El {
    choice_inner(label, None, picked, t)
}

/// An answer option with a small icon before the label (e.g. a provider mark).
pub fn choice_with_icon(label: &str, i: &'static Icon, picked: bool, t: &Look) -> El {
    choice_inner(label, Some(i), picked, t)
}

fn choice_inner(label: &str, i: Option<&'static Icon>, picked: bool, t: &Look) -> El {
    let c = &t.c;
    let fg = if picked { c.accent } else { c.ink };
    let ring = if picked {
        el().size(18.0, 18.0)
            .radius(9.0)
            .center()
            .fill(c.accent)
            .child(glyph(&icons::CHECK, ICON_SMALL - 2.0, c.sheet).icon_stroke_scale(1.4))
    } else {
        el().size(18.0, 18.0)
            .radius(9.0)
            .fill(c.sheet)
            .border(1.5, c.line_strong)
    };
    let e = row()
        .role("radio")
        .label(label.to_owned())
        .checked(picked)
        .focusable(true)
        .h(CONTROL_H)
        .pl(10.0)
        .pr(16.0)
        .gap(8.0)
        .center_y()
        .radius(CONTROL_H / 2.0)
        .child(ring)
        .children(i.map(|i| glyph(i, ICON_SMALL, fg)))
        .child(
            text(label.to_owned())
                .font(ty::LABEL)
                .color(fg)
                .single_line(),
        )
        .focus_ring(2.0, 2.0, c.accent);
    if picked {
        e.fill(c.accent_tint).border(1.5, c.accent)
    } else {
        e.fill(c.well)
            .border(1.0, c.line_strong)
            .hover_fill(c.well_hover)
            .hover_border(c.hint)
            .press_fill(c.well_press)
    }
}

// ---- Chips, rows, notices -----------------------------------------------------------------------

/// A status chip: tinted, fully round, 24 high. Says something; never pressable.
pub fn chip(label: &str, tone: Tone, i: Option<&'static Icon>, t: &Look) -> El {
    let tint = tone.tint(t);
    row()
        .h(CHIP_H)
        .px(if i.is_some() { 8.0 } else { 10.0 })
        .gap(5.0)
        .center_y()
        .self_start()
        .radius(CHIP_H / 2.0)
        .fill(tint.bg)
        .children(i.map(|i| glyph(i, ICON_SMALL, tint.fg)))
        .child(
            text(label.to_owned())
                .font(ty::META_STRONG)
                .color(tint.fg)
                .single_line(),
        )
}

/// Something is happening: a turning ring in a colour.
pub fn spinner(size: f32, color: Color, t: &Look) -> El {
    el().size(size, size)
        .center()
        .a11y_hidden()
        .child(Loader::new().size(size - 2.0).color(color).build(&t.kit))
}

/// The status icon (or spinner while busy) in a tone, for both full and compact status rows.
pub fn status_mark(tone: Tone, busy: bool, i: &'static Icon, t: &Look) -> El {
    let fg = if tone == Tone::Quiet {
        t.c.ink_2
    } else {
        tone.tint(t).fg
    };
    let mark = if busy {
        spinner(ICON_SMALL, fg, t)
    } else {
        glyph(i, ICON_SMALL, fg)
    };
    el().size(ICON_SMALL, ICON_SMALL).center().child(mark)
}

/// A small status: an icon (or a spinner while busy) and a few words, in a tone.
pub fn status(tone: Tone, busy: bool, i: &'static Icon, label: &str, t: &Look) -> El {
    let fg = if tone == Tone::Quiet {
        t.c.ink_2
    } else {
        tone.tint(t).fg
    };
    row()
        .gap(6.0)
        .center_y()
        .min_w(0.0)
        .shrink()
        .child(status_mark(tone, busy, i, t))
        .child(line(label, ty::META_STRONG, fg))
}

/// A list row: the well on hover and while selected.
pub fn list_row(selected: bool, t: &Look) -> El {
    let c = &t.c;
    row()
        .w_full()
        .radius(radius::CONTROL)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.accent)
        .press_fill(c.well_press)
        .fill(if selected { c.well } else { c.well.alpha(0.0) })
        .hover_fill(c.well)
}

/// A rounded square holding a mark: a step's product, the question's icon.
pub fn tile(content: El, size: f32, fill: Color) -> El {
    el().size(size, size)
        .radius(radius::CONTROL)
        .center()
        .fill(fill)
        .a11y_hidden()
        .child(content)
}

/// A number in a small cobalt circle, for an ordered list.
pub fn count_dot(n: usize, t: &Look) -> El {
    el().size(24.0, 24.0)
        .radius(12.0)
        .center()
        .fill(t.c.accent_tint)
        .a11y_hidden()
        .child(text(n.to_string()).font(ty::META_STRONG).color(t.c.accent))
}

/// A spinner in a well circle, where a notice's icon would be.
pub fn busy_dot(t: &Look) -> El {
    el().size(36.0, 36.0)
        .radius(18.0)
        .center()
        .fill(t.c.well)
        .child(spinner(ICON, t.c.ink_2, t))
}

/// The sidebar: the rail tone with a hairline on its inner edge.
pub fn rail(t: &Look) -> El {
    col()
        .h_full()
        .fill(t.c.rail)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.c.line)
}

/// A sidebar item. Selected, it is a raised tab (white in light, the well in dark) with a
/// hairline; at rest, the rail darkens on hover.
pub fn rail_item(selected: bool, t: &Look) -> El {
    let c = &t.c;
    let r = row()
        .w_full()
        .radius(radius::CONTROL)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.accent);
    if selected {
        r.fill(if t.dark { c.well } else { c.sheet })
            .border(1.0, c.line)
    } else {
        r.fill(c.rail.alpha(0.0))
            .hover_fill(c.rail_hover)
            .press_fill(c.well_press)
    }
}

/// How many things need the person, in a small cobalt pill.
pub fn need_count(n: usize, t: &Look) -> El {
    el().h(18.0)
        .min_w(18.0)
        .px(6.0)
        .center()
        .radius(9.0)
        .fill(t.c.accent)
        .child(
            text(n.to_string())
                .font(TextStyle::new(11.5, 620.0).lh(16.0).features("'tnum' 1"))
                .color(t.c.sheet),
        )
}

/// The bar across the top of every screen. It stays put while the screen scrolls under it, and
/// moves the window when dragged.
pub fn top_bar(key: &str, t: &Look) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .h(TOP_BAR_H)
        .gap(space::S)
        .center_y()
        .justify_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.c.line)
        .window_drag()
}

/// What a [`top_bar`] holds over a screen that is one reading column, in line with the column.
pub fn bar_column() -> El {
    row()
        .w_full()
        .h_full()
        .max_w(READ_W)
        .px(space::XL)
        .gap(space::S)
        .center_y()
}

/// Tabs for the parts of one screen, filling a [`top_bar`]: the open one is underlined in cobalt
/// on the bar's own hairline. Fill it with [`tab`].
pub fn tabs(label: &str) -> El {
    row()
        .role("tablist")
        .label(label.to_owned())
        .h_full()
        .gap(space::XS)
        .items_center()
}

pub fn tab(label: &str, open: bool, t: &Look) -> El {
    let c = &t.c;
    row()
        .role("tab")
        .label(label.to_owned())
        .checked(open)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.accent)
        .h(TOP_BAR_H)
        .items_center()
        .child(
            row()
                .h(CONTROL_H_SMALL)
                .px(space::S)
                .center_y()
                .radius(radius::CONTROL)
                .fill(c.well.alpha(0.0))
                .hover_fill(if open { c.well.alpha(0.0) } else { c.well })
                .child(
                    text(label.to_owned())
                        .font(ty::LABEL)
                        .color(if open { c.ink } else { c.ink_2 })
                        .single_line(),
                ),
        )
        .children(open.then(|| {
            el().absolute(0.0, TOP_BAR_H - 2.0)
                .w_full()
                .px(space::S)
                .child(el().w_full().h(2.0).fill(c.accent))
        }))
}

/// A switch between a few views or settings, one always on: a well with the one in use raised.
/// Fill it with [`segment`]. An answer the person has yet to give is a [`choice`].
pub fn segmented(label: &str, t: &Look) -> El {
    row()
        .role("radiogroup")
        .label(label.to_owned())
        .self_start()
        .padding(2.0)
        .gap(2.0)
        .flex_wrap()
        .radius(radius::CONTROL)
        .fill(t.c.well)
}

pub fn segment(label: &str, on: bool, t: &Look) -> El {
    let c = &t.c;
    let e = row()
        .role("radio")
        .label(label.to_owned())
        .checked(on)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.accent)
        .h(CONTROL_H_SMALL)
        .px(space::M)
        .center_y()
        .radius(radius::CONTROL - 2.0)
        .child(
            text(label.to_owned())
                .font(ty::LABEL)
                .color(if on { c.ink } else { c.ink_2 })
                .single_line(),
        );
    if on {
        lift(e.fill(if t.dark { c.line_strong } else { c.sheet }), t, 1.0)
    } else {
        e.border(1.0, c.well.alpha(0.0))
            .fill(c.well.alpha(0.0))
            .hover_fill(c.well_press)
    }
}

/// Work in a few known steps: ticks for what is over, a spinner on the one going on, and the
/// rest quiet.
pub fn steps(steps: &[&str], at: usize, t: &Look) -> El {
    col()
        .w_full()
        .gap(space::M)
        .children(steps.iter().enumerate().map(|(i, step)| {
            let (mark, style, color) = match i.cmp(&at) {
                std::cmp::Ordering::Less => (
                    glyph(&icons::CHECK, ICON_SMALL, t.c.good.fg),
                    ty::BODY,
                    t.c.ink_2,
                ),
                std::cmp::Ordering::Equal => {
                    (spinner(ICON_SMALL, t.c.accent, t), ty::BODY_STRONG, t.c.ink)
                }
                std::cmp::Ordering::Greater => (
                    el().size(6.0, 6.0).radius(3.0).fill(t.c.line_strong),
                    ty::BODY,
                    t.c.hint,
                ),
            };
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(el().size(ICON, ICON).center().child(mark))
                .child(line(*step, style, color))
        }))
}

/// One thing in a list the person keeps (a role, a place). `remove` is the × at its end, from
/// [`tag_remove`]: only that takes it out, so a stray click on the words does nothing. `warn`
/// marks one that needs a look.
pub fn tag(label: &str, warn: bool, remove: Option<El>, t: &Look) -> El {
    let c = &t.c;
    row()
        .h(CONTROL_H_SMALL)
        .max_w(320.0)
        .min_w(0.0)
        .shrink()
        .pl(10.0)
        .pr(if remove.is_some() { 4.0 } else { 10.0 })
        .gap(if remove.is_some() { 2.0 } else { 6.0 })
        .center_y()
        .radius(radius::CONTROL - 1.0)
        .fill(c.well)
        .children(warn.then(|| glyph(&icons::CIRCLE_ALERT, ICON_SMALL, c.caution.fg).mr(4.0)))
        .child(line(label.to_owned(), ty::LABEL, c.ink))
        .children(remove)
}

/// A document going with a message: its own icon and colour, like its card once sent. `end` is the
/// × that leaves it out, or a spinner while it is read.
pub fn file_chip(name: &str, end: El, t: &Look) -> El {
    let (icon, _, light, dark) = file_kind(name);
    row()
        .h(CONTROL_H_SMALL)
        .max_w(320.0)
        .min_w(0.0)
        .shrink()
        .pl(space::S)
        .pr(4.0)
        .gap(6.0)
        .center_y()
        .radius(radius::CONTROL - 1.0)
        .fill(t.c.well)
        .child(glyph(
            icon,
            ICON_SMALL,
            hex(if t.dark { dark } else { light }),
        ))
        .child(line(short_name(name), ty::LABEL, t.c.ink))
        .child(end)
}

/// Laid over a part of the screen while files are dragged on it: what letting go does.
pub fn drop_here(words: &str, t: &Look) -> El {
    let c = &t.c;
    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .padding(space::S)
        .fill(c.canvas.alpha(0.95))
        .child(
            col()
                .w_full()
                .h_full()
                .center()
                .gap(space::S)
                .radius(radius::SHEET)
                .fill(c.accent_tint.alpha(0.7))
                .border(2.0, c.accent)
                .child(glyph(&icons::UPLOAD, 22.0, c.accent))
                .child(text(words.to_owned()).font(ty::BODY_STRONG).color(c.accent)),
        )
}

/// The × in a [`tag`].
pub fn tag_remove(label: &str, t: &Look) -> El {
    let c = &t.c;
    row()
        .role("button")
        .label(format!("Remove {label}"))
        .help(format!("Remove {label}"))
        .focusable(true)
        .focus_ring(2.0, 0.0, c.accent)
        .size(20.0, 20.0)
        .center()
        .radius(5.0)
        .fill(c.well.alpha(0.0))
        .hover_fill(c.well_press)
        .press_fill(c.line_strong)
        .child(glyph(&icons::X, 12.0, c.ink_2))
}

/// One entry of a suggestion, ticked or not: a press flips it.
pub fn pick(label: &str, on: bool, t: &Look) -> El {
    let c = &t.c;
    let fg = if on { c.accent } else { c.ink_2 };
    let r = row()
        .role("checkbox")
        .label(label.to_owned())
        .checked(on)
        .focusable(true)
        .focus_ring(2.0, 2.0, c.accent)
        .h(CONTROL_H_SMALL)
        .max_w(320.0)
        .min_w(0.0)
        .shrink()
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(radius::CONTROL - 1.0)
        .child(glyph(
            if on { &icons::CHECK } else { &icons::PLUS },
            ICON_SMALL,
            fg,
        ))
        .child(line(label.to_owned(), ty::LABEL, fg));
    if on {
        r.fill(c.accent_tint).border(1.0, c.accent)
    } else {
        r.fill(c.well)
            .border(1.0, c.line_strong)
            .hover_fill(c.well_hover)
    }
}

/// A compact square icon button on the sidebar rail, with a visible fill and hairline at rest.
pub fn rail_icon_button(i: &'static Icon, label: impl Into<String>, t: &Look) -> El {
    let c = &t.c;
    let fill = if t.dark { c.well } else { c.sheet };
    let hover = if t.dark { c.well_hover } else { c.well };
    row()
        .role("button")
        .label(label.into())
        .size(CONTROL_H_SMALL, CONTROL_H_SMALL)
        .center()
        .radius(radius::CONTROL)
        .fill(fill)
        .border(1.0, c.line)
        .hover_fill(hover)
        .hover_border(c.line_strong)
        .press_fill(c.well_press)
        .focusable(true)
        .focus_ring(2.0, 2.0, c.accent)
        .child(glyph(i, ICON_SMALL, c.ink_2))
}

/// A small icon button at the end of a [`rail_item`], with a tooltip from `label`. Its fill differs
/// from the item's own, raised or at rest.
pub fn rail_item_button(i: &'static Icon, label: &str, raised: bool, t: &Look) -> El {
    let c = &t.c;
    let b = rail_icon_button(i, label, t)
        .size(CHIP_H, CHIP_H)
        .radius(radius::CONTROL - 2.0)
        .help(label)
        .help_side(rune::Side::Right);
    match (raised, t.dark) {
        (true, true) => b.fill(c.well_hover).hover_fill(c.well_press),
        (true, false) => b.fill(c.well).hover_fill(c.well_hover),
        (false, _) => b,
    }
}

/// The arrow after a [`rail_item`]'s name that folds what is under it. Quiet until the pointer or
/// the keyboard is on the item, which is a `hover_group`.
pub fn rail_fold(open: bool, label: &str, raised: bool, t: &Look) -> El {
    let c = &t.c;
    let i = match open {
        true => &icons::CHEVRON_DOWN,
        false => &icons::CHEVRON_RIGHT,
    };
    let lit = match (raised, t.dark) {
        (true, true) => c.well_hover,
        (false, false) => c.sheet,
        _ => c.well,
    };
    rail_item_button(i, label, raised, t)
        .size(22.0, 22.0)
        .fill(lit.alpha(0.0))
        .border(1.0, c.line.alpha(0.0))
        .group_fill(lit)
        .group_border(c.line)
}

/// What can be done with a row of the rail, over its end while the pointer or the keyboard is on
/// it (or while `shown`). Nothing moves: it lies there in the row's own fill, and the words under
/// it fade out. The row is a `hover_group`.
pub fn rail_row_actions(actions: Vec<El>, raised: bool, shown: bool, t: &Look) -> El {
    let c = &t.c;
    let under = match (raised, t.dark) {
        (true, true) => c.well,
        (true, false) => c.sheet,
        (false, _) => c.rail_hover,
    };
    let side = std::f32::consts::FRAC_PI_2;
    row()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .pr(space::XS)
        .justify_end()
        .center_y()
        .group_opacity(if shown { 1.0 } else { 0.0 }, 1.0)
        .child(
            el().size(14.0, 22.0)
                .linear_gradient(side, [(0.0, under.alpha(0.0)), (1.0, under)]),
        )
        .child(
            row()
                .h(22.0)
                .pl(2.0)
                .gap(2.0)
                .center_y()
                .fill(under)
                .children(actions),
        )
}

/// One of [`rail_row_actions`]. `danger` removes something.
pub fn rail_row_button(i: &'static Icon, label: &str, raised: bool, danger: bool, t: &Look) -> El {
    let b = rail_item_button(i, label, raised, t)
        .size(20.0, 20.0)
        .radius(radius::CONTROL - 3.0);
    match danger {
        true => b.hover_fill(t.c.bad.bg).hover_border(t.c.bad.fg.alpha(0.5)),
        false => b,
    }
}

/// How an [`icon_button`] reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IconKind {
    Plain,
    /// On: pinned, or its menu is open. Cobalt tint and edge.
    On,
    /// Removes something: the bad tint on hover.
    Danger,
}

/// A small square icon button on a sheet: the well with a hairline at rest, a tooltip and an
/// accessible name from `label`. For a job's housekeeping beside its main actions.
pub fn icon_button(i: &'static Icon, label: impl Into<String>, kind: IconKind, t: &Look) -> El {
    let c = &t.c;
    let label = label.into();
    let b = row()
        .role("button")
        .label(label.clone())
        .help(label)
        .size(CONTROL_H_SMALL, CONTROL_H_SMALL)
        .center()
        .radius(radius::CONTROL)
        .press_fill(c.well_press)
        .focusable(true)
        .focus_ring(2.0, 2.0, c.accent);
    match kind {
        IconKind::On => b
            .fill(c.accent_tint)
            .border(1.0, c.accent.alpha(0.55))
            .hover_border(c.accent)
            .child(glyph(i, ICON_SMALL, c.accent)),
        IconKind::Danger => b
            .fill(c.well)
            .border(1.0, c.line)
            .hover_fill(c.bad.bg)
            .hover_border(c.bad.fg.alpha(0.5))
            .child(glyph(i, ICON_SMALL, c.ink_2)),
        IconKind::Plain => b
            .fill(c.well)
            .border(1.0, c.line)
            .hover_fill(c.well_hover)
            .hover_border(c.line_strong)
            .child(glyph(i, ICON_SMALL, c.ink_2)),
    }
}

/// A few facts on one line, split by quiet middots: "Moniepoint · Lagos, hybrid".
pub fn dotted(parts: impl IntoIterator<Item = String>) -> String {
    parts
        .into_iter()
        .filter(|p| !p.trim().is_empty())
        .collect::<Vec<_>>()
        .join("  \u{00B7}  ")
}

/// An icon in a tinted circle.
pub fn icon_dot(i: &'static Icon, tone: Tone, t: &Look) -> El {
    let tint = tone.tint(t);
    el().size(36.0, 36.0)
        .radius(18.0)
        .center()
        .fill(tint.bg)
        .child(glyph(i, ICON, tint.fg))
}

/// A notice: an icon in a tinted circle, a title, words, and optional actions. No box of its own;
/// it sits on whatever surface holds it.
pub fn notice(
    i: &'static Icon,
    tone: Tone,
    title: &str,
    about: Option<String>,
    actions: Option<El>,
    t: &Look,
) -> El {
    row()
        .role(if matches!(tone, Tone::Bad) {
            "alert"
        } else {
            "status"
        })
        .w_full()
        .gap(14.0)
        .items_start()
        .child(icon_dot(i, tone, t))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .pt(7.0)
                .child(words(title, ty::BODY_STRONG, t.c.ink))
                .children(about.map(|a| body_2(a, t)))
                .children(actions.map(|a| a.mt(space::M))),
        )
}

/// The employer's cached logo inside a crisp light badge so dark marks stay legible in dark mode,
/// falling back to [`employer_tile`] when no logo is cached yet.
pub fn employer_logo(name: &str, logo: Option<&Pixels>, size: f32, t: &Look) -> El {
    let Some(px) = logo else {
        return employer_tile(name, size, t);
    };
    let pad = (size * 0.14).round().max(3.0);
    let inner = (size - pad * 2.0).max(12.0);
    el().size(size, size)
        .radius(if size >= 40.0 {
            11.0
        } else {
            radius::CONTROL - 2.0
        })
        .center()
        .fill(if t.dark {
            hex("#F4F2ED")
        } else {
            hex("#FFFFFF")
        })
        .border(1.0, t.c.line)
        .a11y_hidden()
        .child(el().size(inner, inner).pixels(px).a11y_hidden())
}

/// A rounded square with the company's first letter, its colour picked from a small palette by
/// a hash of the name, so the same employer always looks the same.
pub fn employer_tile(name: &str, size: f32, t: &Look) -> El {
    const LIGHT: [(&str, &str); 6] = [
        ("#E3ECFB", "#2A4FA8"),
        ("#E4F2E9", "#1E6B45"),
        ("#FBEBDD", "#94501C"),
        ("#F1E6F7", "#6E3A8C"),
        ("#E2F1F2", "#1D6A70"),
        ("#F6E5E8", "#9A3348"),
    ];
    const DARK: [(&str, &str); 6] = [
        ("#22304D", "#A9C1FF"),
        ("#1F3528", "#94D8AE"),
        ("#3B2C1F", "#F0BE91"),
        ("#33263D", "#D5B1EA"),
        ("#1C3436", "#8FD3D8"),
        ("#3A2228", "#F0A9B7"),
    ];
    let trimmed = name.trim();
    let letter = trimmed
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    let hash = trimmed
        .to_lowercase()
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let (bg, fg) = if t.dark { DARK } else { LIGHT }[hash as usize % 6];
    el().size(size, size)
        .radius(if size >= 40.0 {
            12.0
        } else {
            radius::CONTROL - 2.0
        })
        .center()
        .fill(hex(bg))
        .a11y_hidden()
        .child(
            text(letter)
                .font(TextStyle::new((size * 0.44).round(), 620.0))
                .color(hex(fg)),
        )
}

/// A small square with a letter, for a brand whose mark the app does not carry.
pub fn letter_mark(letter: char, size: f32, t: &Look) -> El {
    el().size(size, size)
        .radius((size * 0.28).round())
        .center()
        .fill(t.c.well_hover)
        .a11y_hidden()
        .child(
            text(letter.to_string())
                .font(TextStyle::new((size * 0.62).round(), 700.0))
                .color(t.c.ink_2),
        )
}

/// An AI provider's Simple Icons mark (OpenCode Go is OpenCode's). Drawn in one colour, so it
/// takes the text colour beside it; Claude's keeps its own terracotta.
pub fn provider_icon(provider: &str) -> &'static Icon {
    match provider {
        "opencode" | "opencode-go" => &icons::brand::OPENCODE,
        "openrouter" => &icons::brand::OPENROUTER,
        "claude-agent" => &icons::brand::CLAUDE,
        _ => &icons::brand::OPENAI,
    }
}

/// [`provider_icon`] in ink, at `size`.
pub fn provider_mark(provider: &str, size: f32, t: &Look) -> El {
    glyph(provider_icon(provider), size, t.c.ink)
}

/// What an empty screen says: what goes here, how it gets here, and the next step.
pub fn empty_state(title: &str, about: &str, action: Option<El>, t: &Look) -> El {
    col()
        .key("empty")
        .w_full()
        .max_w(420.0)
        .self_center()
        .items_center()
        .gap(space::S)
        .py(space::XL)
        .child(words(title, ty::TITLE, t.c.ink).align(rune::Align::Center))
        .child(words(about, ty::BODY, t.c.ink_2).align(rune::Align::Center))
        .children(action.map(|a| a.self_center().mt(space::M)))
}

/// A section: a title, an optional line saying what it is for, then its content. Separated
/// from the one before by space, not a box.
pub fn section(key: &str, title: &str, about: Option<&str>, content: El, t: &Look) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .gap(space::M)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(heading(title, t))
                .children(about.map(|a| meta(a, t))),
        )
        .child(content)
}

// ---- Brands -------------------------------------------------------------------------------------

/// A product the app names by its mark: where a job came from, or what a setup step uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Brand {
    LinkedIn,
    Indeed,
    Greenhouse,
    Lever,
    Ashby,
    Workable,
    SmartRecruiters,
    Recruitee,
    Chrome,
}

impl Brand {
    pub fn name(self) -> &'static str {
        match self {
            Brand::LinkedIn => "LinkedIn",
            Brand::Indeed => "Indeed",
            Brand::Greenhouse => "Greenhouse",
            Brand::Lever => "Lever",
            Brand::Ashby => "Ashby",
            Brand::Workable => "Workable",
            Brand::SmartRecruiters => "SmartRecruiters",
            Brand::Recruitee => "Recruitee",
            Brand::Chrome => "Chrome",
        }
    }

    /// The job sites, matched on a name as `Job.source` writes it.
    pub fn job_site(name: &str) -> Option<Brand> {
        let n: String = name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        [
            Brand::LinkedIn,
            Brand::Indeed,
            Brand::Greenhouse,
            Brand::Lever,
            Brand::Ashby,
            Brand::Workable,
            Brand::SmartRecruiters,
            Brand::Recruitee,
        ]
        .into_iter()
        .find(|b| n == b.name().to_lowercase())
    }

    /// The job site a link is on, from its host (and Greenhouse's embed parameter).
    pub fn from_url(url: &str) -> Option<Brand> {
        let rest = url.split("://").nth(1).unwrap_or(url);
        let host = rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .to_lowercase();
        let on = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
        Some(match () {
            _ if on("linkedin.com") => Brand::LinkedIn,
            _ if on("indeed.com") => Brand::Indeed,
            _ if on("greenhouse.io") || rest.contains("gh_jid=") => Brand::Greenhouse,
            _ if on("lever.co") => Brand::Lever,
            _ if on("ashbyhq.com") => Brand::Ashby,
            _ if on("workable.com") => Brand::Workable,
            _ if on("smartrecruiters.com") => Brand::SmartRecruiters,
            _ if on("recruitee.com") => Brand::Recruitee,
            _ => return None,
        })
    }
}

/// A brand's mark at `size`: the Simple Icons mark in the brand's colour where the set has it,
/// otherwise a neutral square with its first letter. Never a redrawn logo.
pub fn brand_mark(b: Brand, size: f32, t: &Look) -> El {
    let (mark, light, dark): (&'static Icon, &str, &str) = match b {
        Brand::Indeed => (&icons::brand::INDEED, "#003A9B", "#8FB0FF"),
        Brand::Greenhouse => (&icons::brand::GREENHOUSE, "#24A47F", "#4CC59F"),
        Brand::Chrome => (&icons::brand::GOOGLECHROME, "#4285F4", "#7DA9F7"),
        other => return letter_mark(other.name().chars().next().unwrap_or('?'), size, t),
    };
    glyph(mark, size, hex(if t.dark { dark } else { light }))
}

// ---- Documents ------------------------------------------------------------------------------------

/// What a document is, from its name: its Lucide icon, a word for it, and its colour in light and
/// dark (the colours people know these files by: PDF red, Word blue, spreadsheets green).
pub fn file_kind(name: &str) -> (&'static Icon, &'static str, &'static str, &'static str) {
    let ext = name
        .rsplit_once('.')
        .map_or(String::new(), |(_, e)| e.to_lowercase());
    match ext.as_str() {
        "pdf" => (&icons::FILE_TEXT, "PDF", "#D93025", "#FF8A80"),
        "docx" => (&icons::FILE_TEXT, "Word", "#2B579A", "#8AB4F8"),
        "csv" | "tsv" => (
            &icons::FILE_SPREADSHEET,
            "Spreadsheet",
            "#1E7E45",
            "#5DD39E",
        ),
        "html" | "htm" => (&icons::FILE_CODE, "Web page", "#C2571A", "#F5A26B"),
        "json" => (&icons::FILE_BRACES, "JSON", "#6B5BB5", "#B3A8F0"),
        "png" | "jpg" | "jpeg" | "webp" => (&icons::FILE_IMAGE, "Picture", "#A2367F", "#F09AD3"),
        "md" => (&icons::FILE_TYPE, "Markdown", "#5E5B54", "#AAA69D"),
        _ => (&icons::FILE_TEXT, "Text", "#5E5B54", "#AAA69D"),
    }
}

/// A document as a card on the canvas: white with a hairline and a small lift, like a secondary
/// button, so it reads as something to press.
pub fn file_card(t: &Look) -> El {
    lift(
        row()
            .radius(radius::CONTROL)
            .fill(t.c.sheet)
            .border(1.0, t.c.line),
        t,
        0.8,
    )
}

/// A document's icon on a soft tint of its colour, in a rounded square `size` across.
pub fn file_tile(name: &str, size: f32, t: &Look) -> El {
    let (icon, _, light, dark) = file_kind(name);
    let color = hex(if t.dark { dark } else { light });
    row()
        .size(size, size)
        .center()
        .radius(radius::CONTROL)
        .fill(color.alpha(if t.dark { 0.16 } else { 0.10 }))
        .child(glyph(icon, (size * 0.5).round(), color))
        .a11y_hidden()
}

// ---- The app's mark -----------------------------------------------------------------------------

thread_local! {
    static MARK: OnceCell<Pixels> = const { OnceCell::new() };
}

/// The app's own mark (`assets/icon.png`, decoded at 192 px ahead of time, for 96 points on a sharp screen).
pub fn app_mark(size: f32) -> El {
    let px = MARK.with(|m| {
        m.get_or_init(|| {
            Pixels::from_rgba(192, 192, include_bytes!("assets/mark-192.rgba").to_vec())
        })
        .clone()
    });
    el().size(size, size).pixels(&px).a11y_hidden()
}

/// "2026-12-07" as "7 Dec".
pub fn short_date(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = date.split('-');
    let (_, Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return date.to_owned();
    };
    match (m.parse::<usize>(), d.parse::<u32>()) {
        (Ok(m @ 1..=12), Ok(d)) => format!("{d} {}", MONTHS[m - 1]),
        _ => date.to_owned(),
    }
}
