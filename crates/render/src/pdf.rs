//! Pages of a PDF from anywhere (a certificate, a transcript) as images, for a preview. Uses
//! hayro, which Typst already brings along: pure Rust, no unsafe code.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings, render};

use crate::Page;

/// How wide a page is drawn, and the tallest it gets, in pixels.
const WIDTH: f32 = 1200.0;
const TALLEST: f32 = 3600.0;

/// The first `most` pages, and how many there are in all. A file that is broken, locked or too
/// odd to draw is an error, never a panic.
pub fn pdf_pages(bytes: Vec<u8>, most: usize) -> Result<(Vec<Page>, usize), String> {
    std::panic::catch_unwind(move || draw(bytes, most))
        .unwrap_or_else(|_| Err("The PDF could not be drawn.".into()))
}

fn draw(bytes: Vec<u8>, most: usize) -> Result<(Vec<Page>, usize), String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("The PDF could not be opened: {e:?}"))?;
    let (cache, settings) = (RenderCache::new(), InterpreterSettings::default());
    let mut pages = Vec::new();
    for page in pdf.pages().iter().take(most) {
        let (w, h) = page.render_dimensions();
        if !(w > 0.0 && h > 0.0) {
            return Err("The PDF has a page without a size.".into());
        }
        let scale = (WIDTH / w).min(TALLEST / h);
        let map = render(
            page,
            &cache,
            &settings,
            &RenderSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
                ..RenderSettings::default()
            },
        );
        pages.push(Page {
            width: map.width().into(),
            height: map.height().into(),
            rgba: map.data_as_u8_slice().to_vec(),
        });
    }
    match pdf.pages().len() {
        0 => Err("The PDF has no pages.".into()),
        all => Ok((pages, all)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_pdf_from_elsewhere() {
        let bytes = include_bytes!("../../../tests/fixtures/cv.pdf").to_vec();
        let (pages, all) = pdf_pages(bytes, 1).unwrap();
        assert_eq!((pages.len(), all >= 1), (1, true));
        let p = &pages[0];
        assert_eq!(p.rgba.len(), (p.width * p.height * 4) as usize);
        assert!((1190..=1200).contains(&p.width), "{}", p.width);
        let dark = p.rgba.chunks(4).filter(|c| c[0] < 100).count();
        assert!(dark > 500, "words are drawn: {dark}");
        assert_eq!(p.rgba[..4], [255, 255, 255, 255], "on white");
    }

    #[test]
    fn a_broken_pdf_is_an_error() {
        assert!(pdf_pages(b"not a pdf".to_vec(), 3).is_err());
        let mut cut = include_bytes!("../../../tests/fixtures/cv.pdf").to_vec();
        cut.truncate(cut.len() / 3);
        let _ = pdf_pages(cut, 3);
    }
}
