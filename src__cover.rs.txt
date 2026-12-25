use image::{imageops::FilterType, DynamicImage, RgbImage};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Color,
    widgets::Widget,
};
use std::io::Read;

/// Compact in-memory cover art (max 96x96 RGB = ~27 KB RAM).
#[derive(Clone)]
pub struct CoverArt {
    pub url: String,
    pub img: DynamicImage,
}

pub fn fetch_cover(url: &str) -> Option<CoverArt> {
    let resp = ureq::get(url).call().ok()?;
    let mut bytes = Vec::with_capacity(32 * 1024);
    resp.into_reader()
        .take(2 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    let decoded = image::load_from_memory(&bytes).ok()?;
    // Downscale immediately so we never hold large textures in RAM
    let thumb = decoded.thumbnail(96, 96);
    Some(CoverArt {
        url: url.to_string(),
        img: thumb,
    })
}

/// Renders an album cover inside any terminal using TrueColor Unicode half-blocks (`▀`).
/// Each terminal cell displays 2 vertical pixels (fg = top, bg = bottom), producing
/// crisp square pixels across Windows Terminal, Alacritty, Kitty, WezTerm, Ghostty, iTerm2, etc.
pub struct CoverWidget<'a> {
    pub cover: &'a CoverArt,
}

impl Widget for CoverWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width < 2 || area.height < 2 {
            return;
        }

        // Terminal cells are roughly 1:2 (width:height), so a square cover has
        // pixel dimensions (side, side) where cell width = side and cell height = side / 2.
        let max_px_w = area.width as u32;
        let max_px_h = (area.height as u32) * 2;
        let side = max_px_w.min(max_px_h);
        if side < 2 {
            return;
        }

        let cell_w = side as u16;
        let cell_h = ((side + 1) / 2) as u16;
        let offset_x = area.x + (area.width.saturating_sub(cell_w)) / 2;
        let offset_y = area.y + (area.height.saturating_sub(cell_h)) / 2;

        let resized: RgbImage = self
            .cover
            .img
            .resize_exact(side, (cell_h as u32) * 2, FilterType::Triangle)
            .to_rgb8();

        for row in 0..cell_h {
            let py_top = (row as u32) * 2;
            let py_bot = py_top + 1;
            for col in 0..cell_w {
                let top = resized.get_pixel(col as u32, py_top).0;
                let bot = resized.get_pixel(col as u32, py_bot).0;
                if let Some(cell) = buf.cell_mut((offset_x + col, offset_y + row)) {
                    cell.set_char('▀')
                        .set_fg(Color::Rgb(top[0], top[1], top[2]))
                        .set_bg(Color::Rgb(bot[0], bot[1], bot[2]));
                }
            }
        }
    }
}
