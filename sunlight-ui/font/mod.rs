pub mod label;
pub mod ui_symbols;

pub use ui_symbols::{UiGlyph, UiSymbol};

use crate::paint::Canvas;
use crate::theme::Color;

/// Anti-aliased vector text renderer.
///
/// Widgets in `sunlight-ui` accept an optional `&dyn VecText` to render labels
/// at GUI quality. When `None`, the built-in 5×7 bitmap font is used as
/// fallback (early-boot screens, TTY, panic handlers).
///
/// `sun-font` provides the concrete implementation (`VecFont`). App code passes
/// a reference to avoid a circular dependency between `sunlight-ui` and `sun-font`.
pub trait VecText {
    #[cfg(feature = "rich-label")]
    fn editing_line(&self, _text: &str) -> Option<alloc::rc::Rc<dyn EditingLine>> {
        None
    }
    #[cfg(feature = "rich-label")]
    fn paragraph_rows(
        &self,
        _text: &str,
        _width: u32,
        _rtl: Option<bool>,
    ) -> Option<alloc::vec::Vec<alloc::boxed::Box<dyn PreparedRow + '_>>> {
        None
    }
    /// Draw `text` at `(x, y)` — `y` is the top of the em box. Returns new x.
    fn draw(&self, canvas: &mut Canvas, text: &str, x: i32, y: i32, color: Color) -> i32;
    /// Draw `text` vertically centred within a `height`-px band starting at `y`.
    fn draw_vcenter(
        &self,
        canvas: &mut Canvas,
        text: &str,
        x: i32,
        y: i32,
        height: u32,
        color: Color,
    ) -> i32;
    /// Pixel width of `text` rendered in this style.
    fn measure_w(&self, text: &str) -> u32;
    /// Em-box height (line height) in pixels.
    fn line_height(&self) -> u32;
}
#[cfg(feature = "rich-label")]
pub trait EditingLine {
    fn stops(&self) -> usize;
    fn stop(&self, index: usize) -> (usize, i32);
    fn hit(&self, x: i32) -> usize;
    fn highlight(&self, range: core::ops::Range<usize>, emit: &mut dyn FnMut(i32, u32));
}

#[cfg(feature = "rich-label")]
pub trait PreparedRow {
    fn width(&self) -> u32;
    fn paint(&self, canvas: &mut Canvas, x: i32, y: i32, color: Color);
}
