use super::lifecycle::{Caller, RequestIds, Service};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Binding {
    verified_app: u64,
    interactive_epoch: u64,
    provider: u64,
    caller: Caller,
    uid: u32,
    gid: u32,
    device_generation: u64,
    session: (u64, u64),
    owner: Service,
    broker: Service,
    mount: u64,
    connection: u64,
    lease: u64,
    parent: u64,
}

const OWNER: Service = Service {
    endpoint: 4,
    owner_pid: 5,
    owner_incarnation: 6,
    mount_epoch: 7,
};
const LIVE: Binding = Binding {
    verified_app: 31,
    interactive_epoch: 32,
    provider: 33,
    caller: Caller {
        pid: 8,
        incarnation: 9,
        address_space_generation: 10,
    },
    uid: 1000,
    gid: 1000,
    device_generation: 38,
    session: (11, 12),
    owner: OWNER,
    broker: Service {
        endpoint: 13,
        owner_pid: 14,
        ..OWNER
    },
    mount: 15,
    connection: 16,
    lease: 17,
    parent: 18,
};

#[derive(Default)]
enum Slot {
    #[default]
    Empty,
    Pending(u64, Binding),
    Granted(u64, Binding),
    Draining(u64, Binding),
}

impl Slot {
    fn request(&mut self, ids: &mut RequestIds, binding: Binding) -> Option<u64> {
        if !matches!(self, Self::Empty)
            || binding.verified_app == 0
            || binding.interactive_epoch == 0
            || binding.provider == 0
        {
            return None;
        }
        let id = ids.allocate()?;
        *self = Self::Pending(id, binding);
        Some(id)
    }

    fn approve(&mut self, id: u64, peer: Service, live: Binding) -> bool {
        let Self::Pending(expected, binding) = *self else {
            return false;
        };
        if id != expected || peer != binding.broker || live != binding {
            return false;
        }
        *self = Self::Granted(id, live);
        true
    }

    fn admit_mkdir(&mut self, id: u64, live: Binding, media: Media, parent_allowed: bool) -> bool {
        if !matches!(*self, Self::Granted(key, binding) if key == id && binding == live)
            || !matches!(media, Media::EligibleWritable)
            || !parent_allowed
        {
            return false;
        }
        *self = Self::Draining(id, live);
        true
    }

    fn revoke(&mut self) {
        if !matches!(self, Self::Draining(..)) {
            *self = Self::Empty;
        }
    }

    fn settled(&mut self, id: u64, original: Binding, terminal: bool, released: bool) {
        if terminal
            && released
            && matches!(*self, Self::Draining(key, b) if key == id && b == original)
        {
            *self = Self::Empty;
        }
    }
}

enum Media {
    Unknown,
    Protected,
    ReadOnly,
    EligibleWritable,
}

#[test]
fn observation_never_advertises_or_accepts_any_effect() {
    use super::access::{State, Status};
    for state in [
        State::Unknown,
        State::Absent,
        State::ReadOnly,
        State::Restricted,
        State::Stale,
        State::Busy,
        State::Uncertain,
    ] {
        let publication = if matches!(state, State::Unknown | State::Absent) {
            0
        } else {
            LIVE.mount
        };
        let status = Status::observation(1, publication, state);
        assert_eq!(Status::parse(&status.reply(1), 1), Some(status));
        assert_eq!((status.supported, status.requestable, status.effective), (0, 0, 0));
        for bit in 0..64 {
            let mask = 1u64 << bit;
            for forged in [
                Status { supported: mask, ..status },
                Status { requestable: mask, ..status },
                Status { effective: mask, ..status },
                Status {
                    supported: mask,
                    requestable: mask,
                    effective: mask,
                    ..status
                },
            ] {
                assert_eq!(Status::parse(&forged.reply(1), 1), None);
            }
        }
    }
}

#[test]
fn withdrawal_fences_even_if_the_same_binding_returns() {
    let mut slot = Slot::Empty;
    let mut ids = RequestIds::new();
    assert!(!slot.admit_mkdir(1, LIVE, Media::EligibleWritable, true));
    let old = slot.request(&mut ids, LIVE).unwrap();
    assert!(slot.approve(old, LIVE.broker, LIVE));
    slot.revoke();
    let fresh = slot.request(&mut ids, LIVE).unwrap();
    assert!(!slot.admit_mkdir(fresh, LIVE, Media::EligibleWritable, true));
    assert!(slot.approve(fresh, LIVE.broker, LIVE));
    assert!(!slot.admit_mkdir(old, LIVE, Media::EligibleWritable, true));
    assert!(slot.admit_mkdir(fresh, LIVE, Media::EligibleWritable, true));
}

#[test]
fn pending_is_bounded_and_cancelled_decisions_cannot_replay() {
    let mut ids = RequestIds::new();
    let mut slot = Slot::Empty;
    let old = slot.request(&mut ids, LIVE).unwrap();
    assert!(slot.request(&mut ids, LIVE).is_none());
    assert!(!slot.approve(old, OWNER, LIVE));
    slot.revoke();
    let fresh = slot.request(&mut ids, LIVE).unwrap();
    assert!(!slot.approve(old, LIVE.broker, LIVE));
    assert!(slot.approve(fresh, LIVE.broker, LIVE));
    assert!(!slot.approve(fresh, LIVE.broker, LIVE));
    assert!(!slot.admit_mkdir(old, LIVE, Media::EligibleWritable, true));
    slot.revoke();
    assert!(!slot.admit_mkdir(fresh, LIVE, Media::EligibleWritable, true));
}

#[test]
fn observing_after_retirement_cannot_restore_approval() {
    use super::access::{State, Status};
    let mut ids = RequestIds::new();
    let mut slot = Slot::Empty;
    let pending = slot.request(&mut ids, LIVE).unwrap();
    slot.revoke();
    for current in [
        Binding { session: (11, 13), ..LIVE },
        Binding { interactive_epoch: 33, ..LIVE },
        Binding { caller: Caller { address_space_generation: 11, ..LIVE.caller }, ..LIVE },
        LIVE,
    ] {
        let id = ids.allocate().unwrap();
        let observation = Status::observation(current.owner.mount_epoch, current.mount, State::Restricted);
        let status = Status::parse(&observation.reply(id), id).unwrap();
        assert_eq!((status.mode, status.effective, status.requestable), (2, 0, 0));
        assert!(!slot.approve(pending, current.broker, current));
        assert!(matches!(slot, Slot::Empty));
    }
}

#[test]
fn recheck_identity_at_decision_and_use() {
    let mut ids = RequestIds::new();
    for changed in [
        Binding {
            verified_app: 34,
            ..LIVE
        },
        Binding {
            interactive_epoch: 35,
            ..LIVE
        },
        Binding {
            provider: 36,
            ..LIVE
        },
        Binding {
            caller: Caller {
                pid: 20,
                ..LIVE.caller
            },
            ..LIVE
        },
        Binding {
            caller: Caller {
                incarnation: 21,
                ..LIVE.caller
            },
            ..LIVE
        },
        Binding {
            caller: Caller {
                address_space_generation: 22,
                ..LIVE.caller
            },
            ..LIVE
        },
        Binding { uid: 0, ..LIVE },
        Binding { gid: 0, ..LIVE },
        Binding {
            device_generation: 39,
            ..LIVE
        },
        Binding {
            session: (11, 23),
            ..LIVE
        },
        Binding {
            session: (24, 12),
            ..LIVE
        },
        Binding {
            owner: Service {
                mount_epoch: 25,
                ..OWNER
            },
            ..LIVE
        },
        Binding {
            broker: Service {
                owner_incarnation: 26,
                ..LIVE.broker
            },
            ..LIVE
        },
        Binding { mount: 27, ..LIVE },
        Binding {
            connection: 28,
            ..LIVE
        },
        Binding { lease: 29, ..LIVE },
        Binding { parent: 30, ..LIVE },
    ] {
        let mut slot = Slot::Empty;
        let id = slot.request(&mut ids, LIVE).unwrap();
        assert!(!slot.approve(id, LIVE.broker, changed));
        assert!(slot.approve(id, LIVE.broker, LIVE));
        assert!(!slot.admit_mkdir(id, changed, Media::EligibleWritable, true));
    }
}

#[test]
fn consent_cannot_override_media_or_parent_policy_and_loss_cannot_fake_drain() {
    let mut slot = Slot::Empty;
    let mut ids = RequestIds::new();
    let id = slot.request(&mut ids, LIVE).unwrap();
    assert!(!slot.admit_mkdir(id, LIVE, Media::EligibleWritable, true));
    assert!(slot.approve(id, LIVE.broker, LIVE));
    for media in [Media::Unknown, Media::Protected, Media::ReadOnly] {
        assert!(!slot.admit_mkdir(id, LIVE, media, true));
    }
    assert!(!slot.admit_mkdir(id, LIVE, Media::EligibleWritable, false));
    assert!(slot.admit_mkdir(id, LIVE, Media::EligibleWritable, true));
    slot.revoke();
    slot.settled(id + 1, LIVE, true, true);
    assert!(!slot.admit_mkdir(id, LIVE, Media::EligibleWritable, true));
    assert!(slot.request(&mut ids, LIVE).is_none());
    slot.settled(id, LIVE, true, true);
    assert!(slot.request(&mut ids, LIVE).is_some());
}

#[test]
fn missing_proof_and_replacement_cannot_discharge_old_work() {
    let mut ids = RequestIds::new();
    let mut slot = Slot::Empty;
    for missing in [
        Binding {
            verified_app: 0,
            ..LIVE
        },
        Binding {
            interactive_epoch: 0,
            ..LIVE
        },
        Binding {
            provider: 0,
            ..LIVE
        },
    ] {
        assert!(slot.request(&mut ids, missing).is_none());
    }
    let id = slot.request(&mut ids, LIVE).unwrap();
    assert!(slot.approve(id, LIVE.broker, LIVE));
    assert!(slot.admit_mkdir(id, LIVE, Media::EligibleWritable, true));
    slot.revoke();
    let replacement = Binding {
        connection: 37,
        ..LIVE
    };
    slot.settled(id, replacement, true, true);
    slot.settled(id, LIVE, false, true);
    slot.settled(id, LIVE, true, false);
    assert!(slot.request(&mut ids, replacement).is_none());
    slot.settled(id, LIVE, true, true);
    let fresh = slot.request(&mut ids, replacement).unwrap();
    assert!(!slot.approve(id, LIVE.broker, replacement));
    assert!(!slot.admit_mkdir(fresh, replacement, Media::EligibleWritable, true));
}
