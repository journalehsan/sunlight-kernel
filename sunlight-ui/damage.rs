use crate::geom::Rect;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DamageRegion {
    rects: [Rect; 2],
    count: u8,
    full: bool,
}

impl DamageRegion {
    pub fn full() -> Self {
        Self {
            full: true,
            ..Self::default()
        }
    }
    pub fn is_full(&self) -> bool {
        self.full
    }
    pub fn is_empty(&self) -> bool {
        !self.full && self.count == 0
    }
    pub fn rects(&self) -> &[Rect] {
        &self.rects[..self.count as usize]
    }

    pub fn union(&mut self, other: &Self) {
        if other.full {
            *self = Self::full();
            return;
        }
        for &rect in other.rects() {
            self.insert(rect);
        }
    }

    pub fn clipped(&self, width: u32, height: u32) -> Self {
        if self.full {
            return *self;
        }
        let mut result = Self::default();
        for &rect in self.rects() {
            let left = rect.x.max(0);
            let top = rect.y.max(0);
            let right = (i64::from(rect.x) + i64::from(rect.w)).min(width.into());
            let bottom = (i64::from(rect.y) + i64::from(rect.h)).min(height.into());
            if right > left.into() && bottom > top.into() {
                result.insert(Rect::new(
                    left,
                    top,
                    (right - left as i64) as u32,
                    (bottom - top as i64) as u32,
                ));
            }
        }
        result
    }

    pub fn insert(&mut self, mut rect: Rect) {
        if self.full || rect.w == 0 || rect.h == 0 {
            return;
        }
        let right = |item: Rect| i64::from(item.x) + i64::from(item.w);
        let bottom = |item: Rect| i64::from(item.y) + i64::from(item.h);
        let mut index = 0;
        while index < self.count as usize {
            let old = self.rects[index];
            if right(old) < rect.x.into()
                || right(rect) < old.x.into()
                || bottom(old) < rect.y.into()
                || bottom(rect) < old.y.into()
            {
                index += 1;
                continue;
            }
            let left = old.x.min(rect.x);
            let top = old.y.min(rect.y);
            let (Ok(width), Ok(height)) = (
                u32::try_from(right(old).max(right(rect)) - left as i64),
                u32::try_from(bottom(old).max(bottom(rect)) - top as i64),
            ) else {
                *self = Self::full();
                return;
            };
            rect = Rect::new(left, top, width, height);
            self.count -= 1;
            self.rects[index] = self.rects[self.count as usize];
            index = 0;
        }
        if self.count as usize == self.rects.len() {
            *self = Self::full();
            return;
        }
        self.rects[self.count as usize] = rect;
        self.count += 1;
    }

    #[cfg(feature = "app")]
    pub fn publication(&self, window: u64, generation: u64) -> Option<sunlight_ipc::IpcMsg> {
        if self.is_empty() {
            return None;
        }
        let mut msg = sunlight_ipc::IpcMsg::with_label(sunlight_ipc::sgp::SgpMsg::COMMIT_DAMAGE_V1)
            .word(0, window)
            .word(1, generation);
        for (index, rect) in self.rects().iter().enumerate() {
            let packed = u64::from(u16::try_from(rect.x).ok()?)
                | (u64::from(u16::try_from(rect.y).ok()?) << 16)
                | (u64::from(u16::try_from(rect.w).ok()?) << 32)
                | (u64::from(u16::try_from(rect.h).ok()?) << 48);
            msg = msg.word(2 + index, packed);
        }
        Some(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bridge_clip_and_overflow() {
        let mut region = DamageRegion::default();
        for left in [-2, 8, 2, 0] {
            region.insert(Rect::new(left, 0, if left == 2 { 6 } else { 4 }, 4));
        }
        assert_eq!(region.clipped(10, 10).rects(), &[Rect::new(0, 0, 10, 4)]);
        region.insert(Rect::new(i32::MAX, 0, u32::MAX, 1));
        assert_eq!(region.clipped(10, 10).rects().len(), 1);
        region.insert(Rect::new(20, 0, 1, 1));
        region.insert(Rect::new(30, 0, 1, 1));
        assert!(region.is_full());
    }
}
