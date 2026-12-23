use crate::config::{parse_hex_color, ThemeConfig};
use cairo::{Context, Format, ImageSurface};
use pango::FontDescription;
use std::f64::consts::PI;

pub struct RenderedPopup {
    pub width: i32,
    pub height: i32,
    pub scale: i32,
    pub data: Vec<u8>,
}

fn color_or(hex: &str, fallback: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    parse_hex_color(hex).unwrap_or(fallback)
}

fn rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

/// Measures per-cell widths so single glyphs stay uniform (`min_cell_w`)
/// while longer words, symbols, or kaomoji expand cleanly with padding.
fn measure_cell_widths(variants: &[String], char_font: &FontDescription, min_cell_w: i32) -> Vec<i32> {
    let cell_pad_x = 12;
    let probe = ImageSurface::create(Format::ARgb32, 1, 1)
        .expect("failed to create probe ImageSurface");
    let cr = Context::new(&probe).expect("failed to create probe Context");

    variants
        .iter()
        .map(|text| {
            let layout = pangocairo::functions::create_layout(&cr);
            layout.set_font_description(Some(char_font));
            layout.set_text(text);
            let (tw, _th) = layout.pixel_size();
            (tw + cell_pad_x * 2).max(min_cell_w)
        })
        .collect()
}

/// Renders a themed macOS-style accent/snippet picker pill into a HiDPI ARGB8888 buffer.
pub fn render_popup(
    variants: &[String],
    selected: usize,
    theme: &ThemeConfig,
    scale: i32,
) -> RenderedPopup {
    let scale = scale.max(1);
    let min_cell_w = 46;
    let cell_h = 56;
    let pad = 8;
    let gap = 4;

    let char_font =
        FontDescription::from_string(&format!("{} Bold {}", theme.font, theme.font_size));
    let num_font =
        FontDescription::from_string(&format!("{} {}", theme.font, theme.number_font_size));

    let cell_widths = if variants.is_empty() {
        vec![min_cell_w]
    } else {
        measure_cell_widths(variants, &char_font, min_cell_w)
    };

    // Keep every custom variant accessible if the list exceeds the keypad.
    let numpad = theme.layout.uses_numpad(variants.len());
    let (columns, rows) = if numpad {
        let mut widths = vec![min_cell_w; 3];
        for (i, width) in cell_widths.iter().enumerate() {
            widths[i % 3] = widths[i % 3].max(*width);
        }
        (widths, 3)
    } else {
        (cell_widths, 1)
    };
    let logical_w = pad * 2 + columns.iter().sum::<i32>() + (columns.len() as i32 - 1) * gap;
    let logical_h = pad * 2 + rows * cell_h + (rows - 1) * gap;
    let width = logical_w * scale;
    let height = logical_h * scale;

    let bg = color_or(&theme.background, (0.043, 0.055, 0.078, 0.96));
    let bg_alpha = theme
        .background_opacity
        .filter(|alpha| alpha.is_finite())
        .map_or(bg.3, |alpha| alpha.clamp(0.0, 1.0));
    let border = color_or(&theme.border, (0.122, 0.141, 0.188, 0.9));
    let text_col = color_or(&theme.text, (0.902, 0.882, 0.812, 1.0));
    let num_col = color_or(&theme.number, (0.361, 0.404, 0.451, 1.0));
    let sel_bg = color_or(&theme.selected_background, (1.0, 0.706, 0.329, 1.0));
    let sel_text = color_or(&theme.selected_text, (0.043, 0.055, 0.078, 1.0));
    let sel_num = color_or(&theme.selected_number, (0.043, 0.055, 0.078, 0.8));

    let mut surface = ImageSurface::create(Format::ARgb32, width, height)
        .expect("failed to create cairo ImageSurface");

    {
        let cr = Context::new(&surface).expect("failed to create cairo Context");
        cr.scale(scale as f64, scale as f64);

        // Transparent clear
        cr.set_operator(cairo::Operator::Clear);
        cr.paint().unwrap();
        cr.set_operator(cairo::Operator::Over);

        // Background pill
        rounded_rect(
            &cr,
            1.0,
            1.0,
            (logical_w - 2) as f64,
            (logical_h - 2) as f64,
            theme.border_radius,
        );
        cr.set_source_rgba(bg.0, bg.1, bg.2, bg_alpha);
        cr.fill_preserve().unwrap();

        // Subtle border
        cr.set_source_rgba(border.0, border.1, border.2, border.3);
        cr.set_line_width(1.5);
        cr.stroke().unwrap();

        let cell_radius = (theme.border_radius - 3.0).max(3.0);
        let mut cursor_x = pad as f64;

        for (i, ch) in variants.iter().enumerate() {
            let col = i % columns.len();
            if col == 0 {
                cursor_x = pad as f64;
            }
            let row = rows - 1 - (i / columns.len()) as i32;
            let cell_w = columns[col] as f64;
            let x = cursor_x;
            let y = (pad + row * (cell_h + gap)) as f64;
            let is_sel = i == selected;

            if is_sel {
                rounded_rect(&cr, x, y, cell_w, cell_h as f64, cell_radius);
                cr.set_source_rgba(sel_bg.0, sel_bg.1, sel_bg.2, sel_bg.3);
                cr.fill().unwrap();
            }

            // Character / word / kaomoji glyph
            let layout = pangocairo::functions::create_layout(&cr);
            layout.set_font_description(Some(&char_font));
            layout.set_text(ch);
            let (tw, _th) = layout.pixel_size();
            cr.move_to(x + (cell_w - tw as f64) / 2.0, y + 6.0);
            let fg = if is_sel { sel_text } else { text_col };
            cr.set_source_rgba(fg.0, fg.1, fg.2, fg.3);
            pangocairo::functions::show_layout(&cr, &layout);

            // Number label (1..9)
            let num_layout = pangocairo::functions::create_layout(&cr);
            num_layout.set_font_description(Some(&num_font));
            let label = format!("{}", i + 1);
            num_layout.set_text(&label);
            let (nw, _nh) = num_layout.pixel_size();
            cr.move_to(x + (cell_w - nw as f64) / 2.0, y + 36.0);
            let nfg = if is_sel { sel_num } else { num_col };
            cr.set_source_rgba(nfg.0, nfg.1, nfg.2, nfg.3);
            pangocairo::functions::show_layout(&cr, &num_layout);

            cursor_x += cell_w + gap as f64;
        }
    }

    surface.flush();
    let data = surface.data().expect("surface data").to_vec();
    RenderedPopup {
        width,
        height,
        scale,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numpad_matches_physical_keys_even_with_missing_variants() {
        let config = crate::config::Config::from_toml("[theme]\nlayout = 'numpad'").unwrap();
        let variants = vec!["a".to_string(); 9];
        for (selected, col, row) in [(0, 0, 2), (4, 1, 1), (8, 2, 0)] {
            let popup = render_popup(&variants[..=selected], selected, &config.theme, 1);
            assert_eq!((popup.width, popup.height), (162, 192));
            // Sample the selection background away from the glyph and corners.
            let pixel = ((8 + row * 60 + 28) * 162 + 8 + col * 50 + 5) * 4;
            assert_eq!(&popup.data[pixel..pixel + 4], &0xffffb454_u32.to_ne_bytes());
        }
    }

    #[test]
    fn background_opacity_overrides_only_the_backdrop() {
        let config = crate::config::Config::from_toml("[theme]\nbackground_opacity = 0.5").unwrap();
        let mut theme = config.theme;
        let cases = [
            (None, 245),
            (theme.background_opacity, 128),
            (Some(-0.1), 0),
            (Some(1.2), 255),
        ];
        for (opacity, expected) in cases {
            theme.background_opacity = opacity;
            let popup = render_popup(&["a".into()], 0, &theme, 1);
            let alpha = |x: usize| {
                let offset = (36 * popup.width as usize + x) * 4;
                u32::from_ne_bytes(popup.data[offset..offset + 4].try_into().unwrap()) >> 24
            };
            assert_eq!(alpha(4), expected);
            assert_eq!(alpha(13), 255);
        }
    }

    #[test]
    fn expands_width_for_long_words_and_kaomoji() {
        let theme = ThemeConfig::default();
        let short = render_popup(&["á".into(), "à".into()], 0, &theme, 1);
        let long = render_popup(&["¯\\_(ツ)_/¯".into(), "hello world".into()], 0, &theme, 1);
        assert!(long.width > short.width * 2);
        assert_eq!(short.height, long.height);
    }
}
