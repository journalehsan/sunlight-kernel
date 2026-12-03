#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry(pub [i32; 4]);

impl Geometry {
    pub fn new(args: [i32; 4]) -> Option<Self> {
        (args[2] > 0 && args[3] > 0).then_some(Self(args))
    }

    pub fn clamp(self, [width, height]: [i32; 2]) -> Option<Self> {
        let [x, y, w, h] = self.0;
        let left = x.max(0);
        let top = y.max(0);
        let right = (i64::from(x) + i64::from(w)).min(i64::from(width));
        let bottom = (i64::from(y) + i64::from(h)).min(i64::from(height));
        Self::new([
            left,
            top,
            i32::try_from(right - i64::from(left)).ok()?,
            i32::try_from(bottom - i64::from(top)).ok()?,
        ])
    }
}

#[derive(Default)]
pub struct WindowGeometry {
    pub pending: Option<Geometry>,
    explicit: Option<Geometry>,
    effective: Option<Geometry>,
}

impl WindowGeometry {
    pub fn commit(&mut self, bounds: Option<[i32; 2]>) -> Result<Option<Geometry>, ()> {
        if let Some(pending) = self.pending {
            let effective = bounds.map(|size| pending.clamp(size).ok_or(())).transpose()?;
            self.pending = None;
            self.explicit = Some(pending);
            self.effective = effective;
        }
        let Some([width, height]) = bounds else {
            return Ok(None);
        };
        match self.explicit {
            Some(rect) => {
                if self.effective.is_none() {
                    self.effective = Some(rect.clamp([width, height]).ok_or(())?);
                }
                Ok(self.effective)
            }
            None => Ok(Geometry::new([0, 0, width, height])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_clamp_is_latched_across_buffer_changes() {
        let mut state = WindowGeometry::default();
        assert_eq!(
            state.commit(Some([90, 45])),
            Ok(Geometry::new([0, 0, 90, 45]))
        );
        state.pending = Geometry::new([1, 2, 3, 4]);
        state.pending = Geometry::new([-5, 7, 50, i32::MAX]);
        assert_eq!(state.commit(None), Ok(None));
        let expected = Geometry::new([0, 7, 45, 38]);
        assert_eq!(state.commit(Some([90, 45])), Ok(expected));
        assert_eq!(state.commit(Some([200, 200])), Ok(expected));
    }

    #[test]
    fn rejects_invalid_dimensions_and_empty_intersections() {
        assert_eq!(Geometry::new([0, 0, 0, 1]), None);
        assert_eq!(Geometry::new([0, 0, 1, -1]), None);
        assert_eq!(Geometry([i32::MAX, 0, i32::MAX, 1]).clamp([10, 10]), None);
    }

    #[test]
    fn rejected_commit_preserves_prior_geometry() {
        let mut state = WindowGeometry::default();
        let bounds = Some([80, 48]);
        state.pending = Geometry::new([2, 3, 20, 30]);
        let original = state.commit(bounds).unwrap();
        state.pending = Geometry::new([80, 0, 1, 1]);
        assert_eq!(state.commit(bounds), Err(()));
        assert_eq!(state.effective, original);
        assert_eq!(state.explicit, original);
    }
}
