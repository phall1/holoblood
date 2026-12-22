//! Noto Sans Medium, unmodified from notofonts/noto-fonts, hinted/ttf/NotoSans.
//! Distributed under the SIL Open Font License (see OFL.txt).
use super::{Canvas, Ink};
use ab_glyph::{Font, FontRef, Glyph, ScaleFont, point};
use std::sync::LazyLock;

static FONT: LazyLock<FontRef<'static>> = LazyLock::new(|| {
    FontRef::try_from_slice(include_bytes!("NotoSans-Medium.ttf")).expect("bundled Noto Sans")
});

pub(super) struct Line {
    glyphs: Vec<Glyph>,
    px: f32,
    pub width: i32,
}

impl Line {
    // ab_glyph's scale is ascent minus descent; callers specify pixels per em.
    pub fn fit(text: &str, px: f32, limit: i32) -> Option<Self> {
        let font = FONT.as_scaled(px * FONT.height_unscaled() / FONT.units_per_em()?);
        let mut glyphs: Vec<Glyph> = Vec::new();
        let mut pen = 0.0_f32;
        for ch in text.trim().chars() {
            let ch = if ch.is_control() { ' ' } else { ch };
            let id = font.glyph_id(ch);
            if let Some(prev) = glyphs.last() {
                pen += font.kern(prev.id, id);
            }
            let x = pen;
            pen += font.h_advance(id);
            if pen.ceil() as i32 > limit {
                let ellipsis = font.glyph_id('…');
                let dots = font.h_advance(ellipsis);
                let mut end = x;
                while end + dots > limit as f32 {
                    end = glyphs.pop()?.position.x;
                }
                glyphs.push(ellipsis.with_scale_and_position(font.scale(), point(end, 0.)));
                pen = end + dots;
                break;
            }
            glyphs.push(id.with_scale_and_position(font.scale(), point(x, 0.)));
        }
        (!glyphs.is_empty()).then_some(Self {
            glyphs,
            px,
            width: pen.ceil() as i32,
        })
    }

    pub fn draw(&self, canvas: &mut Canvas, x: i32, baseline: i32, ink: Ink, halo: Ink) {
        // Paint all halos first so overlapping bearings never erase adjacent letters.
        let glyphs: Vec<_> = self
            .glyphs
            .iter()
            .cloned()
            .filter_map(|g| FONT.outline_glyph(g))
            .collect();
        let r = (self.px / 11.).round() as i32;
        for (color, radius) in [(halo, r), (ink, 0)] {
            for glyph in &glyphs {
                let origin = glyph.px_bounds().min;
                glyph.draw(|i, j, alpha| {
                    let coverage = (alpha * 255.).round() as u8;
                    if coverage == 0 {
                        return;
                    }
                    let x = x + origin.x as i32 + i as i32;
                    let y = baseline + origin.y as i32 + j as i32;
                    let opacity = if radius == 0 { coverage } else { coverage / 2 };
                    for dy in -radius..=radius {
                        for dx in -radius..=radius {
                            canvas.blend(x + dx, y + dy, color, opacity);
                        }
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportional_unicode_and_ellipsis() {
        for c in "αΔПā°…".chars() {
            assert_ne!(FONT.glyph_id(c).0, 0);
        }
        let narrow = Line::fit("iii", 16., 100).unwrap();
        let wide = Line::fit("WWW", 16., 100).unwrap();
        assert!(narrow.width < wide.width);
        let line = Line::fit("  αβγδεζη  ", 16., 40).unwrap();
        assert_eq!(line.glyphs[0].id, FONT.glyph_id('α'));
        assert_eq!(line.glyphs.last().unwrap().id, FONT.glyph_id('…'));
        assert!(line.width <= 40);
    }
}
