use crate::{
    font::{label::wrap_label, VecText},
    layout::{Arrange, LayoutConstraints, Measure},
    theme::Theme,
    Canvas, Rect, Size,
};
use alloc::{string::String, vec::Vec};
use core::cell::RefCell;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default, Clone, Copy)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

enum Row<'a> {
    Plain(String, u32),
    Prepared(alloc::boxed::Box<dyn crate::font::PreparedRow + 'a>),
}
impl Row<'_> {
    fn width(&self) -> u32 {
        match self {
            Self::Plain(_, width) => *width,
            Self::Prepared(row) => row.width(),
        }
    }
}
struct Rows<'a> {
    width: u32,
    rows: Vec<Row<'a>>,
    size: Size,
}

pub struct RichLabel<'a> {
    bounds: Rect,
    text: &'a str,
    font: &'a dyn VecText,
    rows: RefCell<Option<Rows<'a>>>,
    rtl: Option<bool>,
    pub align: TextAlign,
    pub dim: bool,
}

impl<'a> RichLabel<'a> {
    pub fn new(bounds: Rect, text: &'a str, font: &'a dyn VecText) -> Option<Self> {
        (text.len() <= 4096 && !text.replace("\r\n", "").contains('\r')).then(|| Self {
            bounds,
            text,
            font,
            rows: Default::default(),
            rtl: None,
            align: Default::default(),
            dim: false,
        })
    }
    pub fn set_text(&mut self, text: &'a str) -> bool {
        if text.len() > 4096 || text.replace("\r\n", "").contains('\r') {
            return false;
        }
        if self.text != text {
            self.rows.get_mut().take();
            self.text = text;
        }
        true
    }
    pub fn set_font(&mut self, font: &'a dyn VecText) {
        if !core::ptr::eq(self.font, font) {
            self.font = font;
            self.rows.get_mut().take();
        }
    }
    pub fn set_paragraph_rtl(&mut self, rtl: Option<bool>) {
        if self.rtl != rtl {
            self.rows.get_mut().take();
            self.rtl = rtl;
        }
    }
    pub fn minimum_size(&self) -> Size {
        Size::new(
            self.text
                .lines()
                .flat_map(|s| s.graphemes(true))
                .map(|s| self.font.measure_w(s))
                .max()
                .unwrap_or(0),
            self.font.line_height(),
        )
    }
    fn with_rows<R>(&self, width: u32, read: impl FnOnce(&Rows) -> R) -> R {
        let mut slot = self.rows.borrow_mut();
        if slot.as_ref().map(|rows| rows.width) != Some(width) {
            let mut rows = Vec::new();
            let mut widest = 0;
            for paragraph in self.text.split('\n') {
                let paragraph = paragraph.strip_suffix('\r').unwrap_or(paragraph);
                if paragraph.is_empty() {
                    rows.push(Row::Plain(String::new(), 0));
                    continue;
                }
                if let Some(prepared) = self.font.paragraph_rows(paragraph, width, self.rtl) {
                    for row in prepared {
                        widest = widest.max(row.width());
                        rows.push(Row::Prepared(row));
                    }
                    continue;
                }
                for line in wrap_label(paragraph, width, self.font) {
                    let advance = self.font.measure_w(&line);
                    widest = widest.max(advance);
                    rows.push(Row::Plain(line, advance));
                }
            }
            let size = Size::new(
                widest,
                (rows.len() as u32).saturating_mul(self.font.line_height()),
            );
            *slot = Some(Rows { width, rows, size });
        }
        read(slot.as_ref().unwrap())
    }
    pub fn draw(&self, canvas: &mut Canvas, theme: &Theme) {
        let bounds = self.bounds;
        let Some(clip) = bounds.intersect(Rect::new(0, 0, canvas.width, canvas.height)) else {
            return;
        };
        let mut canvas = canvas.sub_canvas(clip);
        let color = if self.dim { theme.text_dim } else { theme.text };
        self.with_rows(bounds.w, |layout| {
            let mut top = bounds.y - clip.y;
            for row in &layout.rows {
                if top >= clip.h as i32 {
                    break;
                }
                let spare = bounds.w as i32 - row.width() as i32;
                let offset = match self.align {
                    TextAlign::Left => 0,
                    TextAlign::Right => spare,
                    TextAlign::Center => spare / 2,
                };
                if top + self.font.line_height() as i32 > 0 {
                    let x = bounds.x - clip.x + offset;
                    match row {
                        Row::Plain(text, _) => {
                            self.font.draw(&mut canvas, text, x, top, color);
                        }
                        Row::Prepared(row) => row.paint(&mut canvas, x, top, color),
                    }
                }
                top += self.font.line_height() as i32;
            }
        });
    }
}
impl Measure for RichLabel<'_> {
    fn measure(&self, constraints: LayoutConstraints) -> Size {
        let width = constraints.constrain(constraints.available).w;
        self.with_rows(width, |rows| constraints.constrain(rows.size))
    }
}
impl Arrange for RichLabel<'_> {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds
    }
}
