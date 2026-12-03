extern crate alloc;
use alloc::vec::Vec;

pub type Rect = [i32; 4];
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Region(pub Vec<Rect>);

impl Region {
    fn push(&mut self, rect: Rect) -> Result<(), &'static str> {
        if rect[0] < rect[2] && rect[1] < rect[3] {
            if self.0.len() == 64 {
                return Err("region rectangle limit");
            }
            self.0.try_reserve(1).map_err(|_| "region allocation")?;
            self.0.push(rect);
        }
        Ok(())
    }

    fn difference(&mut self, rect: Rect, cut: Rect) -> Result<(), &'static str> {
        let [left, top, right, bottom] = rect;
        let x1 = left.max(cut[0]);
        let y1 = top.max(cut[1]);
        let x2 = right.min(cut[2]);
        let y2 = bottom.min(cut[3]);
        if x1 >= x2 || y1 >= y2 {
            return self.push(rect);
        }
        for piece in [
            [left, top, right, y1],
            [left, y2, right, bottom],
            [left, y1, x1, y2],
            [x2, y1, right, y2],
        ] {
            self.push(piece)?;
        }
        Ok(())
    }

    pub fn edit(&mut self, add: bool, x: i32, y: i32, w: i32, h: i32) -> Result<(), &'static str> {
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        let rect = [
            x,
            y,
            x.checked_add(w).ok_or("region x overflow")?,
            y.checked_add(h).ok_or("region y overflow")?,
        ];
        let mut next = Self::default();
        if add
            && self
                .0
                .iter()
                .any(|r| r[0] <= x && r[1] <= y && r[2] >= rect[2] && r[3] >= rect[3])
        {
            return Ok(());
        }
        for old in &self.0 {
            next.difference(*old, rect)?;
        }
        if add {
            next.push(rect)?;
        }
        *self = next;
        Ok(())
    }
}

#[derive(Default, Clone)]
pub struct Attributes {
    pub input: Option<Region>,
    pub opaque: Region,
}

#[derive(Default)]
pub struct Surface {
    pub pending: Attributes,
    pub current: Attributes,
}

impl Surface {
    pub fn commit(&mut self) {
        self.current = self.pending.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operations_match_pixel_oracle_without_overlaps() {
        let mut region = Region::default();
        let mut pixels = [[false; 16]; 16];
        for (add, x, y, width, height) in [
            (true, -6, -6, 9, 9),
            (true, -3, -2, 9, 8),
            (false, -2, -4, 6, 7),
            (true, 0, 0, 4, 4),
            (false, 0, 0, 0, 10),
            (true, -6, -6, 9, 9),
        ] {
            region.edit(add, x, y, width, height).unwrap();
            for (row, scanline) in pixels.iter_mut().enumerate() {
                for (column, pixel) in scanline.iter_mut().enumerate() {
                    let (px, py) = (column as i32 - 8, row as i32 - 8);
                    if (x..x + width).contains(&px) && (y..y + height).contains(&py) {
                        *pixel = add;
                    }
                    let intersections = region
                        .0
                        .iter()
                        .filter(|&&[left, top, right, bottom]| {
                            (left..right).contains(&px) && (top..bottom).contains(&py)
                        })
                        .count();
                    assert_eq!(intersections, usize::from(*pixel));
                }
            }
        }
    }

    #[test]
    fn limit_and_overflow_are_atomic() {
        let mut region = Region::default();
        for index in 0..64 {
            region.edit(true, index * 2, 0, 1, 1).unwrap();
        }
        let before = region.clone();
        assert!(region.edit(true, 128, 0, 1, 1).is_err());
        assert!(region.edit(false, i32::MAX, 0, 1, 1).is_err());
        assert!(region.edit(true, 0, i32::MAX, 1, 1).is_err());
        assert_eq!(region, before);
    }

    #[test]
    fn committed_regions_survive_source_and_pending_changes() {
        let mut region = Region::default();
        region.edit(true, 1, 2, 3, 4).unwrap();
        let mut surface = Surface::default();
        surface.pending.input = Some(region.clone());
        surface.pending.opaque = region.clone();
        drop(region);
        assert_eq!(surface.current.input, None);
        surface.commit();
        surface.pending = Attributes::default();
        assert_eq!(surface.current.input.as_ref().unwrap().0, [[1, 2, 4, 6]]);
        assert_eq!(surface.current.opaque.0, [[1, 2, 4, 6]]);
        surface.commit();
        assert_eq!(surface.current.input, None);
        assert_eq!(surface.current.opaque, Region::default());
    }
}
