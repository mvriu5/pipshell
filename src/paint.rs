use gpui::{
    App, Bounds, FontStyle, FontWeight, Hsla, Pixels, TextAlign, TextRun, UnderlineStyle, Window,
    fill, font, point, px, rgb, size,
};
use vt100::{Cell, Color, Screen};

pub const LINE: f32 = 22.;
const FONT_SIZE: f32 = 16.;
const FONT: &str = "Consolas";
const BG: u32 = 0x101217;
const FG: u32 = 0xdce3ee;
const ACCENT: u32 = 0x69e1bd;
const ANSI: [u32; 16] = [
    0x20232b, 0xff7888, 0x73dba1, 0xf2c579, 0x76a9ff, 0xc499f8, 0x60ccde, 0xc3cede, 0x818b9d,
    0xff9ca5, 0x96edb8, 0xffde9d, 0xa2c9ff, 0xdfbaff, 0x94ebf7, 0xf7f9ff,
];

pub fn cell_width(window: &Window) -> Pixels {
    let system = window.text_system();
    system
        .advance(system.resolve_font(&font(FONT)), px(FONT_SIZE), '0')
        .map_or(px(9.), |advance| advance.width)
}

fn color(value: Color, default: u32) -> u32 {
    match value {
        Color::Default => default,
        Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
        Color::Idx(i @ 0..=15) => ANSI[i as usize],
        Color::Idx(i @ 16..=231) => {
            let i = i - 16;
            let channel = |n: u8| [0, 95, 135, 175, 215, 255][n as usize];
            u32::from_be_bytes([0, channel(i / 36), channel(i / 6 % 6), channel(i % 6)])
        }
        Color::Idx(i) => (8 + u32::from(i - 232) * 10) * 0x010101,
    }
}

#[derive(PartialEq, Eq)]
struct Style {
    fg: u32,
    bg: u32,
    bold: bool,
    italic: bool,
    dim: bool,
    underline: bool,
}

impl Style {
    fn new(cell: &Cell, selected: bool) -> Self {
        let mut fg = color(cell.fgcolor(), FG);
        let mut bg = color(cell.bgcolor(), BG);
        if cell.inverse() {
            std::mem::swap(&mut fg, &mut bg);
        }
        if selected {
            fg = 0xffffff;
            bg = 0x305764;
        }
        Self {
            fg,
            bg,
            bold: cell.bold(),
            italic: cell.italic(),
            dim: cell.dim() && !selected,
            underline: cell.underline(),
        }
    }

    fn run(&self, len: usize) -> TextRun {
        let mut face = font(FONT);
        if self.bold {
            face.weight = FontWeight::BOLD;
        }
        if self.italic {
            face.style = FontStyle::Italic;
        }
        let mut color: Hsla = rgb(self.fg).into();
        if self.dim {
            color.a = 0.65;
        }
        TextRun {
            len,
            font: face,
            color,
            background_color: None,
            underline: self.underline.then_some(UnderlineStyle {
                thickness: px(1.),
                color: None,
                wavy: false,
            }),
            strikethrough: None,
        }
    }
}

type Position = (u16, u16);

pub fn draw(
    (screen, suggestion): (&Screen, Option<String>),
    bounds: Bounds<Pixels>,
    selection: Option<(Position, Position)>,
    hovered: Option<&crate::links::Link>,
    focused: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let width = cell_width(window);
    let (rows, cols) = screen.size();
    let mut text = String::with_capacity(cols as usize);
    for row in 0..rows {
        let y = bounds.origin.y + px(LINE * f32::from(row));
        let style_at = |col: u16, cell: &Cell| {
            let selected = selection.is_some_and(|(start, end)| {
                start <= (row, col + u16::from(cell.is_wide())) && (row, col) <= end
            });
            let mut style = Style::new(cell, selected);
            style.underline |=
                hovered.is_some_and(|link| link.start <= (row, col) && (row, col) <= link.end);
            style
        };
        let mut col = 0;
        while col < cols {
            let Some(first) = screen.cell(row, col) else {
                break;
            };
            if first.is_wide_continuation() {
                col += 1;
                continue;
            }
            let start = col;
            let style = style_at(start, first);
            text.clear();
            // Restart shaping after a double-width glyph so fallback font metrics
            // cannot shift subsequent characters off the terminal grid.
            while col < cols {
                let Some(cell) = screen.cell(row, col) else {
                    break;
                };
                if col != start && (cell.is_wide() || style_at(col, cell) != style) {
                    break;
                }
                text.push_str(if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                });
                col += 1;
                if cell.is_wide() {
                    col = col.saturating_add(1).min(cols);
                    break;
                }
            }
            let origin = point(bounds.origin.x + width * f32::from(start), y);
            if style.bg != BG {
                let extent = size(width * f32::from(col - start), px(LINE));
                window.paint_quad(fill(Bounds::new(origin, extent), rgb(style.bg)));
            }
            let content = if style.underline {
                text.as_str()
            } else {
                text.trim_end_matches(' ')
            };
            if !content.is_empty() {
                let line = window.text_system().shape_line(
                    content.to_owned().into(),
                    px(FONT_SIZE),
                    &[style.run(content.len())],
                    Some(width),
                );
                let _ = line.paint(origin, px(LINE), TextAlign::Left, None, window, cx);
            }
        }
    }
    if focused && !screen.hide_cursor() && screen.scrollback() == 0 {
        let (row, col) = screen.cursor_position();
        if let Some(rest) = suggestion {
            let mut style = Style::new(screen.cell(row, col).unwrap(), false);
            style.fg = 0x8892a4;
            style.underline = false;
            let line = window.text_system().shape_line(
                rest.clone().into(),
                px(FONT_SIZE),
                &[style.run(rest.len())],
                Some(width),
            );
            let origin = bounds.origin + point(width * f32::from(col), px(LINE * f32::from(row)));
            let _ = line.paint(origin, px(LINE), TextAlign::Left, None, window, cx);
        }
        let origin = bounds.origin
            + point(
                width * f32::from(col.min(cols.saturating_sub(1))),
                px(LINE * f32::from(row) + 2.),
            );
        window.paint_quad(fill(
            Bounds::new(origin, size(px(2.), px(LINE - 4.))),
            rgb(ACCENT),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xterm_cube_and_grayscale() {
        for (index, expected) in [
            (16, 0),
            (67, 0x5f87af),
            (231, 0xffffff),
            (232, 0x080808),
            (255, 0xeeeeee),
        ] {
            assert_eq!(color(Color::Idx(index), FG), expected);
        }
    }

    #[test]
    fn selection_overrides_inverse_truecolor() {
        let mut parser = vt100::Parser::new(1, 4, 0);
        parser.process(b"\x1b[7;38;2;12;34;56mX");
        let cell = parser.screen().cell(0, 0).unwrap();
        let style = Style::new(cell, false);
        assert_eq!((style.fg, style.bg), (BG, 0x0c2238));
        assert_ne!(Style::new(cell, true).bg, style.bg);
    }
}
