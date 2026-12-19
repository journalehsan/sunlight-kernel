use sunlight_ui::Rect;

pub const DAMAGE_CAPACITY: usize = 16;

#[derive(Clone, Copy)]
pub struct DirtyList<const CAPACITY: usize = DAMAGE_CAPACITY> {
    pub rects: [Rect; CAPACITY],
    pub count: usize,
    /// When true the entire screen must be presented (list overflowed or a
    /// whole-screen event occurred).
    pub full: bool,
    pub overflowed: bool,
}

impl<const CAPACITY: usize> DirtyList<CAPACITY> {
    pub const fn new() -> Self {
        Self {
            rects: [Rect::new(0, 0, 0, 0); CAPACITY],
            count: 0,
            full: false,
            overflowed: false,
        }
    }

    pub fn mark_full(&mut self) {
        self.full = true;
        self.count = 0;
    }

    pub fn mark(&mut self, r: Rect) {
        let r = clip(r, i32::MAX as u32, i32::MAX as u32);
        if self.full || r.w == 0 || r.h == 0 {
            return;
        }
        let mut merged = r;
        let mut i = 0;
        while i < self.count {
            let previous = self.rects[i];
            let union = union_rect(previous, merged);
            if previous.intersect(merged).is_some() || area(union) == area(previous) + area(merged)
            {
                merged = union;
                self.count -= 1;
                self.rects[i] = self.rects[self.count];
                i = 0;
            } else {
                i += 1;
            }
        }
        if self.count < CAPACITY {
            self.rects[self.count] = merged;
            self.count += 1;
        } else {
            self.mark_full();
            self.overflowed = true;
        }
    }

    pub fn as_slice(&self) -> &[Rect] {
        &self.rects[..self.count]
    }

    pub fn is_empty(&self) -> bool {
        !self.full && self.count == 0
    }

    pub fn pixels(&self) -> u64 {
        self.as_slice().iter().copied().map(area).sum()
    }

    #[cfg(test)]
    pub fn clear(&mut self) {
        *self = Self::new();
    }
}

impl<const CAPACITY: usize> Default for DirtyList<CAPACITY> {
    fn default() -> Self {
        Self::new()
    }
}

pub fn clip(rect: Rect, width: u32, height: u32) -> Rect {
    let width = i64::from(width.min(i32::MAX as u32));
    let height = i64::from(height.min(i32::MAX as u32));
    let left = i64::from(rect.x);
    let top = i64::from(rect.y);
    let right = (left + i64::from(rect.w)).clamp(0, width);
    let bottom = (top + i64::from(rect.h)).clamp(0, height);
    let left = left.clamp(0, width);
    let top = top.clamp(0, height);
    if right == left || bottom == top {
        Rect::new(0, 0, 0, 0)
    } else {
        Rect::new(
            left as i32,
            top as i32,
            (right - left) as u32,
            (bottom - top) as u32,
        )
    }
}

pub fn area(rect: Rect) -> u64 {
    u64::from(rect.w) * u64::from(rect.h)
}

pub fn union_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.right().max(b.right());
    let y1 = a.bottom().max(b.bottom());
    Rect::new(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_touching_chain_into_one_transfer_region() {
        let mut dirty = DirtyList::<DAMAGE_CAPACITY>::new();
        dirty.mark(Rect::new(0, 0, 10, 10));
        dirty.mark(Rect::new(20, 0, 10, 10));
        dirty.mark(Rect::new(10, 0, 10, 10));

        assert_eq!(dirty.count, 1);
        assert_eq!(dirty.rects[0], Rect::new(0, 0, 30, 10));
        assert!(!dirty.full);
    }

    #[test]
    fn keeps_separated_regions_separate() {
        let mut dirty = DirtyList::<DAMAGE_CAPACITY>::new();
        dirty.mark(Rect::new(0, 0, 8, 8));
        dirty.mark(Rect::new(100, 100, 8, 8));

        assert_eq!(dirty.count, 2);
        assert!(!dirty.full);
    }

    #[test]
    fn bounded_damage_contains_independent_pixel_reference() {
        const WIDTH: usize = 53;
        const HEIGHT: usize = 37;
        fn run<const CAPACITY: usize>() -> usize {
            let mut seed = 0x9e3779b9u32;
            let mut next = || {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed
            };
            let mut overflows = 0;
            for batch in 0..100 {
                let mut required = [[false; WIDTH]; HEIGHT];
                let mut list = DirtyList::<CAPACITY>::new();
                for _ in 0..64 {
                    let left = (next() % 75) as i32 - 10;
                    let top = (next() % 55) as i32 - 10;
                    let limit = if batch % 2 == 0 { 5 } else { 21 };
                    let width = next() % limit;
                    let height = next() % limit;
                    for (row_index, row) in required.iter_mut().enumerate() {
                        for (column, flag) in row.iter_mut().enumerate() {
                            *flag |= left <= column as i32
                                && (column as i32) < left + width as i32
                                && top <= row_index as i32
                                && (row_index as i32) < top + height as i32;
                        }
                    }
                    list.mark(clip(
                        Rect::new(left, top, width, height),
                        WIDTH as u32,
                        HEIGHT as u32,
                    ));
                    let mut coverage = [[0u8; WIDTH]; HEIGHT];
                    for rect in list.as_slice() {
                        assert!(rect.w > 0 && rect.h > 0);
                        for row in rect.y..rect.bottom() {
                            for column in rect.x..rect.right() {
                                coverage[row as usize][column as usize] += 1;
                            }
                        }
                    }
                    for (actual, expected) in
                        coverage.iter().flatten().zip(required.iter().flatten())
                    {
                        assert!(*actual <= 1);
                        assert!(!expected || list.full || *actual == 1);
                    }
                }
                overflows += usize::from(list.overflowed);
            }
            overflows
        }
        let counts = [run::<16>(), run::<32>(), run::<64>()];
        assert!(
            counts[0] > counts[1] && counts[1] >= counts[2] && counts[2] == 0,
            "{counts:?}"
        );
        std::println!("REGIONS operations_per_capacity=6400 overflow_batches={counts:?}");
        assert_eq!(
            clip(Rect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX), 53, 37),
            Rect::new(0, 0, 53, 37),
        );
    }
}
