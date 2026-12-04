//! Single-line prototype. Faces borrow bytes supplied by the application.
extern crate alloc;

use alloc::vec::Vec;
use rustybuzz::{Direction, Face, UnicodeBuffer};
use unicode_bidi::BidiInfo;
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
mod cache;
#[cfg(feature = "rich-label")]
mod widget;
pub use cache::*;
#[cfg(feature = "rich-label")]
pub use widget::SizedFont;
mod outline;
pub use outline::Metrics;

pub struct RegisteredFace<'a> {
    shape: Face<'a>,
}

fn coordinate_carets(table: &[u8], glyph: u16, count: usize) -> Option<Vec<i16>> {
    fn word(data: &[u8], offset: usize) -> Option<u16> {
        Some(u16::from_be_bytes(
            data.get(offset..offset + 2)?.try_into().ok()?,
        ))
    }
    fn child(data: &[u8], offset: usize) -> Option<&[u8]> {
        let start = word(data, offset)? as usize;
        if start == 0 {
            return None;
        }
        data.get(start..)
    }
    let list = child(table, 8)?;
    let coverage = child(list, 0)?;
    let index = match word(coverage, 0)? {
        1 => (0..usize::from(word(coverage, 2)?))
            .find(|index| word(coverage, 4 + 2 * index) == Some(glyph))?,
        2 => (0..usize::from(word(coverage, 2)?)).find_map(|index| {
            let offset = 4 + 6 * index;
            let start = word(coverage, offset)?;
            let end = word(coverage, offset + 2)?;
            if (start..=end).contains(&glyph) {
                Some(usize::from(word(coverage, offset + 4)?) + usize::from(glyph - start))
            } else {
                None
            }
        })?,
        _ => return None,
    };
    if index >= usize::from(word(list, 2)?) {
        return None;
    }
    let ligature = child(list, 4 + 2 * index)?;
    if usize::from(word(ligature, 0)?) != count {
        return None;
    }
    (0..count)
        .map(|index| {
            let value = child(ligature, 2 + 2 * index)?;
            if word(value, 0)? != 1 {
                return None;
            }
            Some(word(value, 2)? as i16)
        })
        .collect()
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
    resolved_line(&bidi, 0..text.len(), faces, pixels)
}

fn resolved_line(
    bidi: &BidiInfo<'_>,
    range: core::ops::Range<usize>,
    faces: &[RegisteredFace<'_>],
    pixels: u8,
) -> Option<Line> {
    let text = bidi.text;
    let mut line = Line {
        glyphs: Vec::new(),
        width: 0.0,
        carets: Vec::new(),
        spans: Vec::new(),
    };
    if range.is_empty() {
        line.carets.push(Caret {
            byte: range.start,
            x: 0.0,
        });
        return Some(line);
    }
    let para = bidi
        .paragraphs
        .iter()
        .find(|p| p.range.start <= range.start && range.end <= p.range.end)?;
    let (levels, runs) = bidi.visual_runs(para, range);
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
                let positions = if stops.len() > 2 && count == 1 {
                    face.raw_face()
                        .table(rustybuzz::ttf_parser::Tag::from_bytes(b"GDEF"))
                        .and_then(|table| {
                            coordinate_carets(
                                table,
                                result.glyph_infos()[glyph_index].glyph_id as u16,
                                stops.len() - 2,
                            )
                        })
                        .filter(|values| {
                            values.windows(2).all(|pair| pair[0] < pair[1])
                                && values
                                    .iter()
                                    .all(|&value| value > 0 && (value as f32) * scale < width)
                        })
                } else {
                    None
                };
                for (step, &byte) in stops.iter().enumerate() {
                    let x = base
                        + positions
                            .as_ref()
                            .and_then(|coords| {
                                step.checked_sub(1).and_then(|index| coords.get(index))
                            })
                            .map_or_else(
                                || width * (step as f32 / (stops.len() - 1) as f32),
                                |&coord| coord as f32 * scale,
                            );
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

#[cfg(test)]
mod paragraph_tests {
    use super::*;
    #[test]
    fn neutral_continuation_uses_paragraph_and_original_clusters() {
        let text = "فارسی (ABC) 42 ...";
        let offset = text.find("ABC").unwrap();
        let face = RegisteredFace::load(include_bytes!(
            "../../docs/fonts/Inter/static/Inter_18pt-Regular.ttf"
        ))
        .unwrap();
        for (direction, rtl) in [
            (None, true),
            (Some(unicode_bidi::Level::ltr()), false),
            (Some(unicode_bidi::Level::rtl()), true),
        ] {
            let bidi = BidiInfo::new(text, direction);
            let line =
                resolved_line(&bidi, offset..text.len(), core::slice::from_ref(&face), 18).unwrap();
            assert_eq!(line.glyphs[0].byte == text.len() - 1, rtl);
            assert!(line
                .carets
                .iter()
                .all(|stop| stop.byte >= offset && text.is_char_boundary(stop.byte)));
            assert!(line
                .glyphs
                .iter()
                .any(|glyph| glyph.byte == offset && !glyph.rtl));
        }
    }
}
