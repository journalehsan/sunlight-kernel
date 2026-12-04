use super::*;
use ab_glyph_rasterizer::{point, Point, Rasterizer};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
#[derive(Clone, Copy, Default)]
pub struct Metrics {
    pub xmin: i32,
    pub ymin: i32,
    pub width: usize,
    pub height: usize,
}
struct Pen {
    raster: Rasterizer,
    scale: f32,
    left: f32,
    top: f32,
    current: Point,
    first: Point,
}
impl Pen {
    fn at(&self, x: f32, y: f32) -> Point {
        point(x * self.scale - self.left, self.top - y * self.scale)
    }
}
impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.current = self.at(x, y);
        self.first = self.current;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let end = self.at(x, y);
        self.raster.draw_line(self.current, end);
        self.current = end;
    }
    fn quad_to(&mut self, x: f32, y: f32, a: f32, b: f32) {
        let end = self.at(a, b);
        self.raster.draw_quad(self.current, self.at(x, y), end);
        self.current = end;
    }
    fn curve_to(&mut self, x: f32, y: f32, a: f32, b: f32, c: f32, d: f32) {
        let end = self.at(c, d);
        self.raster
            .draw_cubic(self.current, self.at(x, y), self.at(a, b), end);
        self.current = end;
    }
    fn close(&mut self) {
        self.raster.draw_line(self.current, self.first);
        self.current = self.first;
    }
}
pub(super) fn render(face: &Face, glyph: u16, pixels: u8) -> Option<(Metrics, Vec<u8>)> {
    let id = GlyphId(glyph);
    let Some(bounds) = face.glyph_bounding_box(id) else {
        return Some((Metrics::default(), Vec::new()));
    };
    let scale = pixels as f32 / face.units_per_em() as f32;
    let floor = |n: f32| {
        let v = n as i32;
        v - i32::from((v as f32) > n)
    };
    let ceil = |n: f32| -floor(-n);
    let xmin = floor(bounds.x_min as f32 * scale);
    let ymin = floor(bounds.y_min as f32 * scale);
    let top = ceil(bounds.y_max as f32 * scale);
    let width = (ceil(bounds.x_max as f32 * scale) - xmin) as usize;
    let height = (top - ymin) as usize;
    if width > 512 || height > 512 {
        return None;
    }
    let metrics = Metrics {
        xmin,
        ymin,
        width,
        height,
    };
    if width * height == 0 {
        return Some((metrics, Vec::new()));
    }
    let mut pen = Pen {
        raster: Rasterizer::new(width, height),
        scale,
        left: xmin as f32,
        top: top as f32,
        current: point(0., 0.),
        first: point(0., 0.),
    };
    face.outline_glyph(id, &mut pen)?;
    let mut mask = alloc::vec![0;width*height];
    pen.raster
        .for_each_pixel(|i, v| mask[i] = (v * 255. + 0.5) as u8);
    Some((metrics, mask))
}
