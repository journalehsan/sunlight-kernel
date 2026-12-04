//! Single-line prototype. Faces borrow bytes supplied by the application.
extern crate alloc;

use alloc::vec::Vec;
use rustybuzz::{Direction, Face, UnicodeBuffer};
use unicode_bidi::BidiInfo;
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
mod cache;
pub use cache::*;
mod outline;
pub use outline::Metrics;

pub struct RegisteredFace<'a> {
    shape: Face<'a>,
}

impl<'a> RegisteredFace<'a> {
    pub fn load(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() > 16 * 1024 * 1024 {
            return None;
        }
        Some(Self {
            shape: Face::from_slice(bytes, 0)?,
        })
    }

    pub fn metadata(&self) -> (i32, u16) {
        (self.shape.units_per_em(), self.shape.number_of_glyphs())
    }
    pub fn rasterize(&self, glyph: u16, pixels: u8) -> Option<(Metrics, Vec<u8>)> {
        if pixels == 0 || pixels > 96 || glyph >= self.shape.number_of_glyphs() {
            return None;
        }
        outline::render(&self.shape, glyph, pixels)
    }
}

pub struct Glyph {
    pub face: usize,
    pub id: u16,
    pub byte: usize,
    pub rtl: bool,
    pub x: f32,
    pub y_offset_up: f32,
    pub advance: f32,
}

pub struct Line {
    pub glyphs: Vec<Glyph>,
    pub width: f32,
    pub carets: Vec<Caret>,
    spans: Vec<(usize, usize, f32, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub byte: usize,
    pub x: f32,
}
impl Line {
    pub fn hit(&self, x: f32) -> usize {
        self.carets
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
            .map_or(0, |(index, _)| index)
    }
    pub fn selection(
        &self,
        range: core::ops::Range<usize>,
    ) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.spans
            .iter()
            .filter(move |&&(start, end, _, _)| start >= range.start && end <= range.end)
            .map(|&(_, _, left, right)| (left, right))
    }
}

pub fn layout(text: &str, faces: &[RegisteredFace<'_>], pixels: u8) -> Option<Line> {
    if text.len() > 4096
        || text.contains(['\n', '\r'])
        || faces.is_empty()
        || !(1..=96).contains(&pixels)
    {
        return None;
    }
    let bidi = BidiInfo::new(text, None);
    let mut line = Line {
        glyphs: Vec::new(),
        width: 0.0,
        carets: Vec::new(),
        spans: Vec::new(),
    };
    if text.is_empty() {
        line.carets.push(Caret { byte: 0, x: 0.0 });
        return Some(line);
    }
    if bidi.paragraphs.len() != 1 {
        return None;
    }
    let (levels, runs) = bidi.visual_runs(&bidi.paragraphs[0], 0..text.len());
    for run in runs {
        let rtl = levels[run.start].is_rtl();
        let slice = &text[run.clone()];
        let mut items: Vec<(usize, usize, Script)> = Vec::new();
        for (offset, g) in slice.grapheme_indices(true) {
            let script = g
                .chars()
                .map(|ch| ch.script())
                .find(|s| !matches!(s, Script::Inherited | Script::Common))
                .unwrap_or(Script::Common);
            if let Some(last) = items.last_mut() {
                if last.2 == script {
                    last.1 = offset + g.len();
                    continue;
                }
            }
            items.push((offset, offset + g.len(), script));
        }
        let mut segments: Vec<(usize, usize, usize)> = Vec::new();
        for (start, end, script) in items {
            let choose = |part: &str| {
                faces.iter().position(|face| {
                    part.chars().all(|ch| {
                        matches!(ch, '\u{200c}' | '\u{200d}' | '\u{fe0f}')
                            || face.shape.glyph_index(ch).is_some()
                    })
                })
            };
            let mut add = |start, end, index| {
                if let Some(last) = segments.last_mut() {
                    if last.2 == index && last.1 == start {
                        last.1 = end;
                        return;
                    }
                }
                segments.push((start, end, index));
            };
            if let Some(index) = choose(&slice[start..end]) {
                add(start, end, index);
            } else if script == Script::Common || script == Script::Latin {
                for (off, g) in slice[start..end].grapheme_indices(true) {
                    add(start + off, start + off + g.len(), choose(g).unwrap_or(0));
                }
            } else {
                add(start, end, 0);
            }
        }
        if rtl {
            segments.reverse();
        }
        for (start, end, index) in segments {
            let slice = &slice[start..end];
            let face = &faces[index].shape;
            let scale = pixels as f32 / face.units_per_em() as f32;
            let mut buffer = UnicodeBuffer::new();
            buffer.push_str(slice);
            buffer.set_direction(if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            });
            buffer.guess_segment_properties();
            let result = rustybuzz::shape(face, &[], buffer);
            let mut boundaries: Vec<_> = result
                .glyph_infos()
                .iter()
                .map(|i| i.cluster as usize)
                .collect();
            boundaries.push(slice.len());
            boundaries.sort_unstable();
            boundaries.dedup();
            let mut glyph_index = 0;
            while glyph_index < result.len() {
                let cluster = result.glyph_infos()[glyph_index].cluster as usize;
                let count = result.glyph_infos()[glyph_index..]
                    .iter()
                    .take_while(|i| i.cluster as usize == cluster)
                    .count();
                let width = result.glyph_positions()[glyph_index..glyph_index + count]
                    .iter()
                    .map(|p| p.x_advance as f32 * scale)
                    .sum::<f32>();
                let end = boundaries[boundaries.binary_search(&cluster).ok()? + 1];
                let mut stops: Vec<_> = slice[cluster..end]
                    .grapheme_indices(true)
                    .map(|(offset, _)| run.start + start + cluster + offset)
                    .collect();
                stops.push(run.start + start + end);
                if rtl {
                    stops.reverse();
                }
                let base = line.width;
                for (step, &byte) in stops.iter().enumerate() {
                    let x = base + width * (step as f32 / (stops.len() - 1) as f32);
                    let caret = Caret { byte, x };
                    if step > 0 {
                        let prev = stops[step - 1];
                        line.spans
                            .push((prev.min(byte), prev.max(byte), line.carets.last()?.x, x));
                    }
                    if line.carets.last() != Some(&caret) {
                        line.carets.push(caret);
                    }
                }
                for (info, pos) in result.glyph_infos()[glyph_index..glyph_index + count]
                    .iter()
                    .zip(&result.glyph_positions()[glyph_index..glyph_index + count])
                {
                    let advance = pos.x_advance as f32 * scale;
                    line.glyphs.push(Glyph {
                        face: index,
                        id: info.glyph_id as u16,
                        byte: run.start + start + info.cluster as usize,
                        rtl,
                        x: line.width + pos.x_offset as f32 * scale,
                        y_offset_up: pos.y_offset as f32 * scale,
                        advance,
                    });
                    line.width += advance;
                }
                glyph_index += count;
            }
        }
    }
    Some(line)
}
