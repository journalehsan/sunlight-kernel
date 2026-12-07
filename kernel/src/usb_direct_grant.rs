//! Single-generation initial controller grant. A claim survives owner exit.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Owner {
    pub pid: usize,
    pub incarnation: u64,
    pub address_space: u64,
}

pub(crate) struct Grant {
    owner: Owner,
    bar: u64,
    size: u64,
    dma: Option<(u64, usize)>,
}

impl Grant {
    pub fn claim(slot: &mut Option<Self>, owner: Option<Owner>, bar: u64, size: u64) -> bool {
        let Some(owner) = owner else {
            return false;
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(Self {
            owner,
            bar,
            size,
            dma: None,
        });
        true
    }

    pub fn belongs_to(&self, owner: Owner) -> bool {
        self.owner == owner
    }

    pub fn permits_mmio(&self, owner: Owner, bar: u64, size: u64) -> bool {
        self.belongs_to(owner) && self.bar == bar && self.size == size
    }

    pub fn permits_dma(&self, owner: Owner) -> bool {
        self.belongs_to(owner) && self.dma.is_none()
    }

    pub fn record_dma(&mut self, physical: u64, pages: usize) {
        self.dma = Some((physical, pages));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: Owner = Owner {
        pid: 9,
        incarnation: 56,
        address_space: 36,
    };
    const BAR: u64 = 0xfebd_4000;
    const SIZE: u64 = 0x4000;

    #[test]
    fn rejects_unauthenticated_duplicate_and_stale_claims() {
        let mut slot = None;
        assert!(!Grant::claim(&mut slot, None, BAR, SIZE));
        assert!(Grant::claim(&mut slot, Some(OWNER), BAR, SIZE));
        assert!(!Grant::claim(&mut slot, Some(OWNER), BAR, SIZE));
        for other in [
            Owner { pid: 10, ..OWNER },
            Owner {
                incarnation: 57,
                ..OWNER
            },
            Owner {
                address_space: 37,
                ..OWNER
            },
        ] {
            assert!(!Grant::claim(&mut slot, Some(other), BAR, SIZE));
            let grant = slot.as_ref().unwrap();
            assert!(!grant.permits_mmio(other, BAR, SIZE));
            assert!(!grant.permits_dma(other));
        }
    }

    #[test]
    fn binds_exact_bar_and_allows_only_one_dma_allocation() {
        let mut slot = None;
        assert!(Grant::claim(&mut slot, Some(OWNER), BAR, SIZE));
        let grant = slot.as_mut().unwrap();
        assert!(grant.permits_mmio(OWNER, BAR, SIZE));
        assert!(!grant.permits_mmio(OWNER, BAR + 4096, SIZE));
        assert!(!grant.permits_mmio(OWNER, BAR, SIZE + 4096));
        assert!(grant.permits_dma(OWNER));
        grant.record_dma(0x20_0000, 13);
        assert!(!grant.permits_dma(OWNER));
        assert!(grant.permits_mmio(OWNER, BAR, SIZE));
    }
}
