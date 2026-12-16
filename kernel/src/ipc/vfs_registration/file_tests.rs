use super::*;
use crate::sched::{AddressSpace, Foreground, Process};

#[test]
fn parked_mutation_keeps_exact_result_across_sibling_close() {
    for (operation, op, count) in [
        (FileOperation::Write { token: 119, append: false, payload: b"abc" }, api::WRITE, 3),
        (FileOperation::Sync { token: 119 }, api::SYNC, 0),
    ] {
        let (mut runtime, mut sched, identity) = setup();
        let registration = identity.registration;
        let sibling = Caller { pid: 24, incarnation: 25, ..identity.caller };
        runtime.publish_file(identity, operation, None, &mut sched).unwrap();
        let mut frame = [0; api::FRAME_BYTES];
        let id = runtime.next_file(registration, &mut frame).unwrap().unwrap();
        let request = api::Request::decode(&frame).unwrap();
        assert_eq!((request.caller, request.op, request.token), (identity.caller, op, 119));
        let unrelated = Caller { address_space_generation: 77, ..sibling };
        assert_eq!(runtime.parked_owner(unrelated, 119), None);
        assert_eq!(runtime.parked_owner(sibling, 120), None);
        let owner = runtime.parked_owner(sibling, 119).unwrap();
        assert_eq!(owner, identity.caller);
        runtime.publish_file_close(registration, owner, 119, sched.global_tick).unwrap();
        assert_eq!(runtime.next_file(registration, &mut frame), Ok(None));
        assert_eq!(runtime.parked_owner(sibling, 119), Some(owner));
        assert!(runtime.take_file(owner, op).is_none());
        let reply = reply_frame(identity, id, op, 0, count, &[]);
        runtime.reply_file(registration, &reply, &mut sched).unwrap();
        let close_id = runtime.next_file(registration, &mut frame).unwrap().unwrap();
        assert_ne!(id, close_id);
        let close = api::Request::decode(&frame).unwrap();
        assert_eq!((close.caller, close.op, close.token), (owner, api::CLOSE, 119));
        let ack = reply_frame(identity, close_id, api::CLOSE, 0, 0, &[]);
        runtime.reply_file(registration, &ack, &mut sched).unwrap();
        let result = runtime.take_file(owner, op).unwrap();
        assert_eq!((result.errno, result.result0), (0, count));
        assert!(runtime.take_file(owner, op).is_none());
        for stale in [ack, reply] {
            assert_eq!(runtime.reply_file(registration, &stale, &mut sched), Err(Error::Identity));
        }
        assert!(runtime.file_publications.iter().all(Option::is_none));
    }
}

#[test]
fn parked_write_and_sync_outlive_opener_retirement() {
    for (operation, op, count) in [
        (FileOperation::Write { token: 119, append: false, payload: b"abc" }, api::WRITE, 3),
        (FileOperation::Sync { token: 119 }, api::SYNC, 0),
    ] {
        let (mut runtime, mut sched, identity) = setup();
        let reg = identity.registration;
        let opener = Caller { pid: 24, incarnation: 25, ..identity.caller };
        runtime.publish_file(identity, operation, None, &mut sched).unwrap();
        let mut frame = [0; api::FRAME_BYTES];
        let id = runtime.next_file(reg, &mut frame).unwrap().unwrap();
        runtime.retire_process(opener);
        assert_eq!(runtime.parked_owner(opener, 119), Some(identity.caller));
        let reply = reply_frame(identity, id, op, 0, count, &[]);
        runtime.reply_file(reg, &reply, &mut sched).unwrap();
        let result = runtime.take_file(identity.caller, op).unwrap();
        assert_eq!((result.errno, result.result0), (0, count));
        assert!(runtime.take_file(identity.caller, op).is_none());
    }
}

#[test]
fn final_exit_waits_for_accepted_sync_before_retiring_files() {
    let (mut runtime, mut sched, identity) = setup();
    let reg = identity.registration;
    insert_acked_caller(&mut runtime, identity.caller);
    runtime.publish_file(identity, FileOperation::Sync { token: 119 }, None, &mut sched).unwrap();
    let mut frame = [0; api::FRAME_BYTES];
    let id = runtime.next_file(reg, &mut frame).unwrap().unwrap();
    runtime.retire_process(identity.caller);
    assert_eq!(runtime.next_control(reg), Ok(None));
    let reply = reply_frame(identity, id, api::SYNC, 0, 0, &[]);
    runtime.reply_file(reg, &reply, &mut sched).unwrap();
    assert!(runtime.file_publications.iter().all(Option::is_none));
    assert!(matches!(runtime.next_control(reg),
        Ok(Some(Frame::FileOwnerRetired { caller, .. })) if caller == identity.caller));
}

#[test]
fn undelivered_close_survives_issuer_exit_once() {
    let (mut runtime, mut sched, identity) = setup();
    let registration = identity.registration;
    runtime.publish_file_close(registration, identity.caller, 119, 0).unwrap();
    sched.processes[0].exiting = true;
    runtime.retire_process(identity.caller);
    runtime.retire_process(identity.caller);
    let mut frame = [0; api::FRAME_BYTES];
    let id = runtime.next_file(registration, &mut frame).unwrap().unwrap();
    let close = api::Request::decode(&frame).unwrap();
    assert_eq!((close.caller, close.op, close.token), (identity.caller, api::CLOSE, 119));
    assert_eq!(runtime.next_file(registration, &mut frame), Ok(None));
    let ack = reply_frame(identity, id, api::CLOSE, 0, 0, &[]);
    runtime.reply_file(registration, &ack, &mut sched).unwrap();
    assert_eq!(runtime.reply_file(registration, &ack, &mut sched), Err(Error::Identity));
    assert!(runtime.file_publications.iter().all(Option::is_none));
}

fn reserve_backing(runtime: &mut Runtime, sched: &mut Scheduler, identity: AdmissionIdentity) -> u64 {
    reserve_range(runtime, sched, identity, 4096)
}

fn reserve_range(runtime: &mut Runtime, sched: &mut Scheduler, identity: AdmissionIdentity, length: u64) -> u64 {
    if sched.processes.len() == 1 {
        let mut service = sched.processes[0].clone();
        service.pid = identity.registration.owner.pid as usize;
        service.foreground.incarnation = identity.registration.owner.incarnation;
        service.address_space.generation = identity.registration.owner.address_space_generation;
        service.trusted_vfs_service = true;
        sched.processes.push(service);
    }
    sched.processes[0].state = ProcessState::Running;
    runtime.publish_file(identity, FileOperation::AcquireBacking {
        token: 18, offset: 0, length,
    }, None, sched).unwrap();
    let slot = runtime.caller_publication(identity.caller).unwrap();
    runtime.file_publications[slot].as_ref().unwrap().id
}

fn pull_backing(runtime: &mut Runtime, identity: AdmissionIdentity, id: u64, op: u64) {
    let mut bytes = [0; api::FRAME_BYTES];
    assert_eq!(runtime.next_file(identity.registration, &mut bytes), Ok(Some(id)));
    let request = api::Request::decode(&bytes).unwrap();
    assert_eq!((request.registration, request.caller, request.request_id, request.op),
        (identity.registration, identity.caller, id, op));
}

#[test]
fn physical_retirement_cannot_cross_validation_to_retain() {
    let (mut runtime, mut sched, identity) = setup();
    let id = reserve_backing(&mut runtime, &mut sched, identity);
    pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
    let sched = alloc::rc::Rc::new(spin::Mutex::new(sched));
    let retirement = sched.clone();
    crate::backing_test_vm::BEFORE_RETAIN.set(Some(Box::new(move || {
        assert!(retirement.try_lock().is_none());
        assert_eq!(crate::backing_test_vm::count(), 0);
    })));
    let reply = reply_frame(identity, id, api::ACQUIRE_BACKING, 0, id, &[]);
    runtime.reply_file(identity.registration, &reply, &mut sched.lock()).unwrap();
    assert!(crate::backing_test_vm::BEFORE_RETAIN.take().is_none());
    assert_eq!(crate::backing_test_vm::count(), 1);
    let mut guard = sched.lock();
    let service = process_identity(&guard.processes[1]);
    guard.processes[1].exiting = true;
    runtime.retire_process(service);
    assert_eq!(crate::backing_test_vm::count(), 0);
    assert!(runtime.file_publications.iter().flatten().any(|p| p.owns_backing(identity.registration)));
}

#[test]
fn physical_completion_owns_exact_batch_until_release() {
    for case in ["normal", "stale-vm", "retiring", "withdrawn", "unmapped", "unaligned",
        "wrong-owner-last", "alias", "short"] {
        let (mut runtime, mut sched, identity) = setup();
        let id = reserve_range(&mut runtime, &mut sched, identity, 18664);
        pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
        let mut pages = vec![0x1000u64, 0x2000, 0x3000, 0x4000, 0x5000];
        match case {
            "stale-vm" => sched.processes[1].address_space.generation += 1,
            "retiring" => sched.processes[1].exiting = true,
            "withdrawn" => runtime.retire_registration(identity.registration),
            "unmapped" => pages[4] = 0xf000,
            "unaligned" => pages[4] += 1,
            "wrong-owner-last" => pages[4] = 0xe000,
            "alias" => pages[4] = pages[0],
            "short" => { pages.pop(); }
            _ => {}
        }
        let bytes: Vec<u8> = pages.iter().flat_map(|page| page.to_le_bytes()).collect();
        let reply = reply_frame(identity, id, api::ACQUIRE_BACKING, 0, id, &bytes);
        runtime.reply_file(identity.registration, &reply, &mut sched).unwrap();
        assert_eq!(runtime.reply_file(identity.registration, &reply, &mut sched), Err(Error::Identity));
        let completion = runtime.take_file(identity.caller, api::ACQUIRE_BACKING).unwrap();
        assert_eq!(completion.errno == 0, case == "normal", "{case}");
        if case == "normal" {
            assert_eq!(crate::backing_test_vm::count(), 5);
            runtime.release_backing(identity.registration, identity.caller, id).unwrap();
        }
        assert_eq!(crate::backing_test_vm::count(), 0, "{case}");
        pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
        assert_eq!(runtime.file_publications.iter().flatten().count(), 1);
        let ack = reply_frame(identity, id, api::RELEASE_BACKING, 0, 0, &[]);
        runtime.reply_file(identity.registration, &ack, &mut sched).unwrap();
        assert!(runtime.file_publications.iter().all(Option::is_none));
    }
}

#[test]
fn backing_capacity_rejects_before_dispatch() {
    let (mut runtime, mut sched, identity) = setup();
    for _ in 0..api::BACKING_CAPACITY {
        let id = reserve_backing(&mut runtime, &mut sched, identity);
        pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
        runtime.retire_file_publications(identity.caller);
    }
    sched.processes[0].state = ProcessState::Running;
    assert_eq!(runtime.publish_file(identity, FileOperation::AcquireBacking {
        token: 18, offset: 0, length: 1,
    }, None, &mut sched), Err(Error::Capacity));
    assert_eq!(runtime.pullable_file(identity.registration), None);
}

#[test]
fn backing_normal_release_requires_exact_dispatched_ack_and_retries() {
    let (mut runtime, mut sched, identity) = setup();
    let id = reserve_backing(&mut runtime, &mut sched, identity);
    let acquired = reply_frame(identity, id, api::ACQUIRE_BACKING, 0, id, &[]);
    assert_eq!(runtime.reply_file(identity.registration, &acquired, &mut sched), Err(Error::Identity));
    pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
    runtime.reply_file(identity.registration, &acquired, &mut sched).unwrap();
    assert_eq!(runtime.reply_file(identity.registration, &acquired, &mut sched), Err(Error::Identity));
    assert_eq!(runtime.take_file(identity.caller, api::ACQUIRE_BACKING).unwrap().result0, id);
    runtime.release_backing(identity.registration, identity.caller, id).unwrap();
    let ack = reply_frame(identity, id, api::RELEASE_BACKING, 0, 0, &[]);
    assert_eq!(runtime.reply_file(identity.registration, &ack, &mut sched), Err(Error::Identity));
    pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
    let refusal = reply_frame(identity, id, api::RELEASE_BACKING, 5, 0, &[]);
    assert_eq!(runtime.reply_file(identity.registration, &refusal, &mut sched), Err(Error::Protocol));
    pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
    runtime.expire_files(TIMEOUT_TICKS);
    pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
    let mut other = identity;
    other.caller.incarnation += 1;
    let wrong = reply_frame(other, id, api::RELEASE_BACKING, 0, 0, &[]);
    assert_eq!(runtime.reply_file(identity.registration, &wrong, &mut sched), Err(Error::Identity));
    runtime.reply_file(identity.registration, &ack, &mut sched).unwrap();
    assert_eq!(runtime.reply_file(identity.registration, &ack, &mut sched), Err(Error::Identity));
    assert!(runtime.file_publications.iter().all(Option::is_none));
}

#[test]
fn backing_cancel_before_and_after_dispatch() {
    for dispatched in [false, true] {
        let (mut runtime, mut sched, identity) = setup();
        let id = reserve_backing(&mut runtime, &mut sched, identity);
        if dispatched {
            pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
        }
        runtime.cancel_backing(identity.registration, identity.caller, id).unwrap();
        assert_eq!(runtime.pullable_file(identity.registration), None);
        let acquired = reply_frame(identity, id, api::ACQUIRE_BACKING, 0, id, &[]);
        if dispatched {
            runtime.reply_file(identity.registration, &acquired, &mut sched).unwrap();
            pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
        } else {
            assert_eq!(runtime.reply_file(identity.registration, &acquired, &mut sched), Err(Error::Identity));
            assert!(runtime.file_publications.iter().all(Option::is_none));
        }
    }
}

#[test]
fn backing_late_completion_after_caller_retirement_or_timeout() {
    for timeout in [false, true] {
        let (mut runtime, mut sched, identity) = setup();
        let id = reserve_backing(&mut runtime, &mut sched, identity);
        pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
        if timeout {
            sched.global_tick = TIMEOUT_TICKS;
            runtime.expire_files(sched.global_tick);
        } else {
            runtime.retire_process(identity.caller);
            sched.processes.clear();
        }
        let acquired = reply_frame(identity, id, api::ACQUIRE_BACKING, 0, id, &[]);
        runtime.reply_file(identity.registration, &acquired, &mut sched).unwrap();
        pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
        let ack = reply_frame(identity, id, api::RELEASE_BACKING, 0, 0, &[]);
        runtime.reply_file(identity.registration, &ack, &mut sched).unwrap();
        if timeout {
            assert_eq!(runtime.take_file(identity.caller, api::ACQUIRE_BACKING).unwrap().errno, 5);
        }
        assert!(runtime.file_publications.iter().all(Option::is_none));
    }
}

#[test]
fn backing_copy_failure_preserves_retry_and_never_replays_delivered_acquire() {
    let (mut runtime, mut sched, identity) = setup();
    let id = reserve_backing(&mut runtime, &mut sched, identity);
    let mut packet = [0; api::FRAME_BYTES];
    assert_eq!(runtime.next_file(identity.registration, &mut packet), Ok(Some(id)));
    runtime.backing_copy_failed(&packet);
    pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
    let acquired = reply_frame(identity, id, api::ACQUIRE_BACKING, 0, id, &[]);
    runtime.reply_file(identity.registration, &acquired, &mut sched).unwrap();
    runtime.backing_copy_failed(&packet);
    assert_eq!(runtime.pullable_file(identity.registration), None);
    runtime.retire_process(identity.caller);
    assert_eq!(runtime.next_file(identity.registration, &mut packet), Ok(Some(id)));
    runtime.backing_copy_failed(&packet);
    pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
    let ack = reply_frame(identity, id, api::RELEASE_BACKING, 0, 0, &[]);
    runtime.reply_file(identity.registration, &ack, &mut sched).unwrap();
    assert!(runtime.file_publications.iter().all(Option::is_none));
}

#[test]
fn mapped_backing_survives_caller_and_registration_retirement_until_vm_settlement() {
    let (mut runtime, mut sched, identity) = setup();
    let id = reserve_backing(&mut runtime, &mut sched, identity);
    pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
    let acquired = reply_frame(identity, id, api::ACQUIRE_BACKING, 0, id, &[]);
    runtime.reply_file(identity.registration, &acquired, &mut sched).unwrap();
    assert_eq!(runtime.take_file(identity.caller, api::ACQUIRE_BACKING).unwrap().result0, id);
    assert_eq!(runtime.transfer_to_vm(identity, id, |_| None), None);
    let mut stale = identity;
    stale.caller.address_space_generation += 1;
    assert_eq!(runtime.transfer_to_vm(stale, id, |_| panic!("stale VM granted a view")), None);
    assert_eq!(runtime.transfer_to_vm(identity, id, |_| {
        crate::backing_test_vm::LIVE_VIEW.set(Some(id));
        Some(0x8000)
    }), Some(0x8000));
    assert_eq!(runtime.release_backing(identity.registration, identity.caller, id), Err(Error::Identity));
    runtime.retire_process(identity.caller);
    runtime.retire_registration(identity.registration);
    let replacement = runtime.register(identity.registration.owner).unwrap();
    runtime.expire_files(TIMEOUT_TICKS);
    assert_eq!(runtime.pullable_file(identity.registration), None);
    assert_eq!(crate::backing_test_vm::count(), 1);
    crate::backing_test_vm::LIVE_VIEW.set(None);
    assert_eq!(runtime.pullable_file(replacement), None);
    pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
    assert_eq!(crate::backing_test_vm::count(), 0);
    let ack = reply_frame(identity, id, api::RELEASE_BACKING, 0, 0, &[]);
    assert_eq!(runtime.reply_file(replacement, &ack, &mut sched), Err(Error::Identity));
    runtime.reply_file(identity.registration, &ack, &mut sched).unwrap();
    assert!(runtime.file_publications.iter().all(Option::is_none));
}

#[test]
fn backing_registration_retirement_preserves_unresolved_release() {
    let (mut runtime, mut sched, identity) = setup();
    let id = reserve_backing(&mut runtime, &mut sched, identity);
    pull_backing(&mut runtime, identity, id, api::ACQUIRE_BACKING);
    let acquired = reply_frame(identity, id, api::ACQUIRE_BACKING, 0, id, &[]);
    runtime.reply_file(identity.registration, &acquired, &mut sched).unwrap();
    runtime.retire_process(identity.caller);
    pull_backing(&mut runtime, identity, id, api::RELEASE_BACKING);
    runtime.retire_registration(identity.registration);
    runtime.expire_files(TIMEOUT_TICKS);
    let replacement = runtime.register(identity.registration.owner).unwrap();
    assert_eq!(runtime.pullable_file(replacement), None);
    assert_eq!(runtime.file_publications.iter().flatten().count(), 1);
    let ack = reply_frame(identity, id, api::RELEASE_BACKING, 0, 0, &[]);
    assert_eq!(runtime.reply_file(replacement, &ack, &mut sched), Err(Error::Identity));
    assert_eq!(runtime.file_publications.iter().flatten().count(), 1);
    runtime.reply_file(identity.registration, &ack, &mut sched).unwrap();
    assert!(runtime.file_publications.iter().all(Option::is_none));
}

pub(in crate::ipc::vfs_registration) fn scheduler() -> Scheduler {
    setup().1
}

fn setup() -> (Runtime, Scheduler, AdmissionIdentity) {
    let mut runtime = Runtime::new();
    let registration = runtime
        .register(EndpointOwner {
            endpoint: 0,
            pid: 3,
            incarnation: 4,
            address_space_generation: 5,
        })
        .unwrap();
    let identity = AdmissionIdentity {
        caller: Caller {
            pid: 10,
            incarnation: 11,
            address_space_generation: 12,
        },
        uid: 1000,
        gid: 100,
        groups: [],
        registration,
    };
    let sched = Scheduler {
        pending_children: crate::process::pending_state::Pending::new(),
        global_tick: 0,
        processes: alloc::vec![Process {
            pid: 10,
            owns_address_space: true,
            trusted_vfs_service: false,
            trusted_auth_broker: false,
            vfs_root_metadata: false,
            vfs_shared_cwd_join: None,
            vfs_shared_cwd_join_allowed: false,
            vfs_boot_root: false,
            vfs_root_rebased: false,
            vfs_downloads_cwd: false,
            shared_owner: None,
            vfs_stat_routed: false,
            vfs_file_routed: true,
            cwd: alloc::string::String::from("/"),
            exiting: false,
            uid: 1000,
            gid: 100,
            foreground: Foreground {
                incarnation: 11,
                ..Default::default()
            },
            address_space: AddressSpace { generation: 12 },
            state: ProcessState::Running,
            pending_call: None,
            ipc_reply_target: None,
            service_lookup_restrictions: None,
            ipc_endpoint: None,
        }],
    };
    (runtime, sched, identity)
}

fn insert_acked_caller(runtime: &mut Runtime, caller: Caller) {
    let registration = runtime.registry.active().unwrap();
    let remote = runtime
        .remote
        .iter_mut()
        .flatten()
        .find(|remote| remote.registration == registration)
        .unwrap();
    remote.callers[0] = Some(CallerDelivery {
        caller,
        id: 1,
        retired: false,
        delivered: false,
        metadata_acked: true,
        file_retired: false,
        file_delivered: false,
        file_transfer_pending: false,
    });
    remote.last_caller_id = 1;
}

fn reply_frame(
    identity: AdmissionIdentity,
    request_id: u64,
    op: u64,
    errno: u64,
    result0: u64,
    payload: &[u8],
) -> [u8; api::FRAME_BYTES] {
    let page = 4096u64.to_le_bytes();
    let payload = if op == api::ACQUIRE_BACKING && errno == 0 && payload.is_empty() {
        &page[..]
    } else { payload };
    api::Reply {
        registration: identity.registration,
        caller: identity.caller,
        request_id,
        op,
        errno,
        result0,
        result1: 0,
        length: payload.len(),
        payload,
    }
    .encode()
    .unwrap()
}

#[test]
fn publishing_parks_the_caller_and_the_exact_reply_resumes_it_once() {
    let (mut runtime, mut sched, identity) = setup();
    runtime
        .publish_file(
            identity,
            FileOperation::Read {
                token: 7,
                length: 8,
            },
            None,
            &mut sched,
        )
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::BlockedOnIpc);
    // One in-flight request per caller, selected by the caller identity.
    assert_eq!(
        runtime.publish_file(
            identity,
            FileOperation::Read {
                token: 7,
                length: 8
            },
            None,
            &mut sched
        ),
        Err(Error::Busy)
    );
    // Pull is idempotent until the exact reply is accepted.
    let mut frame = [0u8; api::FRAME_BYTES];
    let id = runtime
        .next_file(identity.registration, &mut frame)
        .unwrap()
        .unwrap();
    let request = api::Request::decode(&frame).unwrap();
    assert_eq!(request.op, api::READ);
    assert_eq!(request.token, 7);
    assert_eq!(request.arg1, 8);
    assert_eq!(
        runtime
            .next_file(identity.registration, &mut frame)
            .unwrap(),
        Some(id)
    );
    // A foreign epoch cannot pull another owner's work.
    let mut foreign = identity.registration;
    foreign.epoch += 1;
    assert_eq!(runtime.next_file(foreign, &mut frame), Err(Error::Identity));
    // A reply that does not name the exact caller is refused, not delivered.
    let mut wrong = api::Reply {
        registration: identity.registration,
        caller: identity.caller,
        request_id: id,
        op: api::READ,
        errno: 0,
        result0: 3,
        result1: 0,
        length: 3,
        payload: b"abc",
    };
    wrong.caller.incarnation += 1;
    assert_eq!(
        runtime.reply_file(identity.registration, &wrong.encode().unwrap(), &mut sched),
        Err(Error::Identity)
    );
    assert_eq!(sched.processes[0].state, ProcessState::BlockedOnIpc);
    // The exact reply wakes the parked caller and owns the payload once.
    let bytes = reply_frame(identity, id, api::READ, 0, 3, b"abc");
    runtime
        .reply_file(identity.registration, &bytes, &mut sched)
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::Ready);
    let completion = runtime.take_file(identity.caller, api::READ).unwrap();
    assert_eq!((completion.errno, completion.result0), (0, 3));
    assert_eq!(completion.payload.as_slice(), b"abc");
    assert!(runtime.take_file(identity.caller, api::READ).is_none());
    assert_eq!(
        runtime
            .next_file(identity.registration, &mut frame)
            .unwrap(),
        None
    );
}

#[test]
fn writev_owns_one_write_until_partial_or_error_reply_is_consumed() {
    for (errno, written) in [(0, 3), (12, 0), (28, 0)] {
        let (mut runtime, mut sched, identity) = setup();
        let operation = FileOperation::Writev {
            fd: 3, token: 7, append: true, payload: b"abcde",
        };
        runtime.publish_file(identity, operation, None, &mut sched).unwrap();
        let mut bytes = [0; api::FRAME_BYTES];
        let id = runtime.next_file(identity.registration, &mut bytes).unwrap().unwrap();
        let request = api::Request::decode(&bytes).unwrap();
        assert_eq!((request.op, request.token, request.arg0), (api::WRITE, 7, api::WRITE_APPEND));
        assert_eq!(request.payload, b"abcde");
        let reply = reply_frame(identity, id, api::WRITE, errno, written, &[]);
        runtime.reply_file(identity.registration, &reply, &mut sched).unwrap();
        let result = runtime.take_file(identity.caller, api::WRITE).unwrap();
        assert_eq!((result.errno, result.result0), (errno, written));
        assert!(runtime.caller_publication(identity.caller).is_none());
        assert!(runtime.take_file(identity.caller, api::WRITE).is_none());
        assert_eq!(runtime.next_file(identity.registration, &mut bytes), Ok(None));
    }
}

#[test]
fn reply_before_cpu_handoff_allows_the_next_file_publication() {
    let (mut runtime, mut sched, identity) = setup();
    let operation = || FileOperation::Read { token: 7, length: 1 };
    runtime.publish_file(identity, operation(), None, &mut sched).unwrap();
    let mut frame = [0; api::FRAME_BYTES];
    let id = runtime.next_file(identity.registration, &mut frame).unwrap().unwrap();
    let reply = reply_frame(identity, id, api::READ, 0, 1, b"x");
    runtime.reply_file(identity.registration, &reply, &mut sched).unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::Ready);
    assert_eq!(runtime.take_file(identity.caller, api::READ).unwrap().payload, b"x");

    // The host CPU still owns slot zero. A queued task in another slot
    // must remain ineligible, even with otherwise valid caller credentials.
    let mut queued_identity = identity;
    queued_identity.caller.pid += 1;
    sched.processes.push(Process {
        pid: queued_identity.caller.pid as usize,
        state: ProcessState::Ready,
        ..setup().1.processes.pop().unwrap()
    });
    assert_eq!(
        runtime.publish_file(queued_identity, operation(), None, &mut sched),
        Err(Error::Busy)
    );
    runtime.publish_file(identity, operation(), None, &mut sched).unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::BlockedOnIpc);
}

#[test]
fn expiry_is_terminal_and_wakes_without_retransmission() {
    let (mut runtime, mut sched, identity) = setup();
    runtime
        .publish_file(identity, FileOperation::Stat { token: 5 }, None, &mut sched)
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::BlockedOnIpc);
    sched.global_tick = TIMEOUT_TICKS;
    runtime.expire_files(sched.global_tick);
    runtime.wake_file_callers(&mut sched);
    assert_eq!(sched.processes[0].state, ProcessState::Ready);
    let completion = runtime.take_file(identity.caller, api::STAT).unwrap();
    assert_eq!(completion.errno, 5);
    assert!(completion.payload.is_empty());
    let mut frame = [0u8; api::FRAME_BYTES];
    assert_eq!(
        runtime
            .next_file(identity.registration, &mut frame)
            .unwrap(),
        None
    );
    // No request remains to correlate, so a late reply is refused outright.
    let bytes = reply_frame(identity, 1, api::STAT, 0, 0, &[0u8; api::STAT_BYTES]);
    assert_eq!(
        runtime.reply_file(identity.registration, &bytes, &mut sched),
        Err(Error::Identity)
    );
}

#[test]
fn retirement_clears_caller_and_registration_publications() {
    let (mut runtime, mut sched, identity) = setup();
    let mut frame = [0u8; api::FRAME_BYTES];
    runtime
        .publish_file(
            identity,
            FileOperation::Close { token: 9 },
            None,
            &mut sched,
        )
        .unwrap();
    runtime.retire_file_publications(identity.caller);
    assert_eq!(
        runtime
            .next_file(identity.registration, &mut frame)
            .unwrap(),
        None
    );
    // The caller is still parked; retirement of the publication does not wake.
    sched.processes[0].state = ProcessState::Running;
    runtime
        .publish_file(
            identity,
            FileOperation::Close { token: 9 },
            None,
            &mut sched,
        )
        .unwrap();
    runtime.retire_file_registration(identity.registration);
    assert_eq!(
        runtime
            .next_file(identity.registration, &mut frame)
            .unwrap(),
        None
    );
}

#[test]
fn open_requires_a_retained_receipt_and_carries_exact_correlation() {
    let (mut runtime, mut sched, identity) = setup();
    assert_eq!(
        runtime.publish_file(
            identity,
            FileOperation::Open {
                anchor: 0,
                path: "data",
                access: api::ACCESS_READ,
                mode: 0,
            },
            None,
            &mut sched
        ),
        Err(Error::NotReady)
    );
    let receipt = Receipt::from_parts(
        identity.registration,
        Scope {
            caller: identity.caller,
            namespace_id: 21,
            namespace_generation: 22,
        },
        31,
        32,
    )
    .unwrap();
    runtime
        .publish_file(
            identity,
            FileOperation::Open {
                anchor: 0,
                path: "data",
                access: api::ACCESS_READ,
                mode: 0,
            },
            Some(receipt),
            &mut sched,
        )
        .unwrap();
    let mut frame = [0u8; api::FRAME_BYTES];
    let id = runtime
        .next_file(identity.registration, &mut frame)
        .unwrap()
        .unwrap();
    let request = api::Request::decode(&frame).unwrap();
    assert_eq!(request.op, api::OPEN);
    assert_eq!(request.payload, b"data");
    assert_eq!(request.arg0, api::ACCESS_READ);
    assert_eq!(request.namespace_id, 21);
    assert_eq!(request.namespace_generation, 22);
    assert_eq!(request.receipt_id, 31);
    assert_eq!(request.receipt_generation, 32);
    assert_eq!((request.uid, request.gid), (identity.uid, identity.gid));
    // The reply operation must match the authenticated request.
    let bytes = reply_frame(identity, id, api::CLOSE, 0, 0, &[]);
    assert_eq!(
        runtime.reply_file(identity.registration, &bytes, &mut sched),
        Err(Error::Identity)
    );
}

fn complete_open(runtime: &mut Runtime, sched: &mut Scheduler, identity: AdmissionIdentity) -> u64 {
    let receipt = Receipt::from_parts(
        identity.registration,
        Scope {
            caller: identity.caller,
            namespace_id: 21,
            namespace_generation: 22,
        },
        31,
        32,
    )
    .unwrap();
    sched.processes[0].state = ProcessState::Running;
    runtime
        .publish_file(
            identity,
            FileOperation::Open {
                anchor: 0,
                path: "data",
                access: api::ACCESS_READ,
                mode: 0,
            },
            Some(receipt),
            sched,
        )
        .unwrap();
    let mut bytes = [0; api::FRAME_BYTES];
    let id = runtime
        .next_file(identity.registration, &mut bytes)
        .unwrap()
        .unwrap();
    runtime
        .reply_file(
            identity.registration,
            &reply_frame(identity, id, api::OPEN, 0, id, &[]),
            sched,
        )
        .unwrap();
    id
}

#[test]
fn successful_install_consumes_open_and_retired_epoch_cannot_install() {
    let (mut runtime, mut sched, identity) = setup();
    let id = complete_open(&mut runtime, &mut sched, identity);
    let authority = Some((identity.caller, identity.registration.epoch));
    assert_eq!(runtime.check_descriptor(identity, authority), Ok(()));
    let wrong_image = Caller {
        address_space_generation: identity.caller.address_space_generation + 1,
        ..identity.caller
    };
    assert_eq!(
        runtime.check_descriptor(identity, Some((wrong_image, identity.registration.epoch))),
        Err(Error::NotReady)
    );
    let slot = runtime.caller_publication(identity.caller).unwrap();
    let installed = runtime
        .finish_open(slot, |token, epoch| {
            assert_eq!((token, epoch), (id, identity.registration.epoch));
            Ok(3)
        })
        .unwrap();
    assert_eq!((installed.errno, installed.result0), (0, 3));
    assert!(runtime.file_publications.iter().all(Option::is_none));

    complete_open(&mut runtime, &mut sched, identity);
    let slot = runtime.caller_publication(identity.caller).unwrap();
    runtime.retire_registration(identity.registration);
    let new = runtime.register(identity.registration.owner).unwrap();
    assert_ne!(new.epoch, identity.registration.epoch);
    assert_eq!(
        runtime.check_descriptor(identity, authority),
        Err(Error::NotReady)
    );
    assert_eq!(
        runtime.check_descriptor(
            AdmissionIdentity {
                registration: new,
                ..identity
            },
            authority
        ),
        Err(Error::NotReady)
    );
    assert_eq!(
        runtime
            .finish_open(slot, |_, _| panic!("retired OPEN installed"))
            .unwrap()
            .errno,
        5
    );
    assert!(runtime.file_publications.iter().all(Option::is_none));
}

#[test]
fn failed_install_retries_exact_close_until_ack_without_slot_growth() {
    let (mut runtime, mut sched, identity) = setup();
    for _ in 0..100 {
        let id = complete_open(&mut runtime, &mut sched, identity);
        let slot = runtime.caller_publication(identity.caller).unwrap();
        assert_eq!(runtime.finish_open(slot, |_, _| Err(24)).unwrap().errno, 24);
        assert!(runtime.caller_publication(identity.caller).is_none());
        let mut bytes = [0; api::FRAME_BYTES];
        assert_eq!(
            runtime.next_file(identity.registration, &mut bytes),
            Ok(Some(id))
        );
        let close = api::Request::decode(&bytes).unwrap();
        assert_eq!(
            (close.registration, close.caller, close.op, close.token),
            (identity.registration, identity.caller, api::CLOSE, id)
        );
        let refused = reply_frame(identity, id, api::CLOSE, 5, 0, &[]);
        assert_eq!(
            runtime.reply_file(identity.registration, &refused, &mut sched),
            Err(Error::Protocol)
        );
        sched.global_tick += TIMEOUT_TICKS;
        runtime.expire_files(sched.global_tick);
        let mut retry = [0; api::FRAME_BYTES];
        assert_eq!(
            runtime.next_file(identity.registration, &mut retry),
            Ok(Some(id))
        );
        assert_eq!(retry, bytes);
        let absent = reply_frame(identity, id, api::CLOSE, 9, 0, &[]);
        runtime
            .reply_file(identity.registration, &absent, &mut sched)
            .unwrap();
        assert!(runtime.file_publications.iter().all(Option::is_none));
        assert_eq!(
            runtime.reply_file(identity.registration, &absent, &mut sched),
            Err(Error::Identity)
        );
    }
}

#[test]
fn caller_retirement_preserves_uninstalled_open_cleanup_until_epoch_withdrawal() {
    let (mut runtime, mut sched, identity) = setup();
    let id = complete_open(&mut runtime, &mut sched, identity);
    runtime.retire_process(identity.caller);
    let mut bytes = [0; api::FRAME_BYTES];
    assert_eq!(
        runtime.next_file(identity.registration, &mut bytes),
        Ok(Some(id))
    );
    let close = api::Request::decode(&bytes).unwrap();
    assert_eq!(
        (close.caller, close.op, close.token),
        (identity.caller, api::CLOSE, id)
    );
    runtime.retire_registration(identity.registration);
    let new = runtime.register(identity.registration.owner).unwrap();
    assert_eq!(runtime.next_file(new, &mut bytes), Ok(None));
    assert!(runtime.file_publications.iter().all(Option::is_none));
}

#[test]
fn file_owner_barrier_waits_for_transfer_publication_and_reply() {
    let (mut runtime, mut sched, identity) = setup();
    insert_acked_caller(&mut runtime, identity.caller);
    runtime.expect_file_transfer(identity.caller);
    runtime.retire_process(identity.caller);
    // The retirement event exists, but the publication gap keeps it closed.
    assert_eq!(runtime.next_control(identity.registration), Ok(None));

    let new = Caller {
        address_space_generation: identity.caller.address_space_generation + 1,
        ..identity.caller
    };
    runtime
        .publish_file_transfer(
            identity.registration,
            identity.caller,
            new,
            7,
            sched.global_tick,
        )
        .unwrap();
    runtime.finish_file_transfer(identity.caller);
    // The transfer is published but not yet replied.
    assert_eq!(runtime.next_control(identity.registration), Ok(None));

    let mut frame = [0u8; api::FRAME_BYTES];
    let id = runtime
        .next_file(identity.registration, &mut frame)
        .unwrap()
        .unwrap();
    let request = api::Request::decode(&frame).unwrap();
    assert_eq!(request.op, api::TRANSFER);
    assert_eq!(request.caller, identity.caller);
    assert_eq!(api::decode_caller(request.payload), Ok(new));

    let reply = reply_frame(identity, id, api::TRANSFER, 0, 7, &[]);
    runtime
        .reply_file(identity.registration, &reply, &mut sched)
        .unwrap();
    assert!(matches!(
        runtime.next_control(identity.registration),
        Ok(Some(Frame::FileOwnerRetired { caller, .. })) if caller == identity.caller
    ));
}

#[test]
fn transfer_timeout_releases_the_barrier_without_retransmission() {
    let (mut runtime, mut sched, identity) = setup();
    insert_acked_caller(&mut runtime, identity.caller);
    runtime.expect_file_transfer(identity.caller);
    runtime.retire_process(identity.caller);
    let new = Caller {
        address_space_generation: identity.caller.address_space_generation + 1,
        ..identity.caller
    };
    runtime
        .publish_file_transfer(
            identity.registration,
            identity.caller,
            new,
            7,
            sched.global_tick,
        )
        .unwrap();
    runtime.finish_file_transfer(identity.caller);
    sched.global_tick = TIMEOUT_TICKS;
    runtime.expire_files(sched.global_tick);
    let mut frame = [0u8; api::FRAME_BYTES];
    assert_eq!(
        runtime
            .next_file(identity.registration, &mut frame)
            .unwrap(),
        None
    );
    assert!(matches!(
        runtime.next_control(identity.registration),
        Ok(Some(Frame::FileOwnerRetired { .. }))
    ));
}

#[test]
fn transfer_rejects_an_unrelated_owner_relation() {
    let (mut runtime, sched, identity) = setup();
    let unrelated = Caller {
        pid: identity.caller.pid + 1,
        incarnation: identity.caller.incarnation + 1,
        address_space_generation: identity.caller.address_space_generation + 1,
    };
    assert_eq!(
        runtime.publish_file_transfer(
            identity.registration,
            identity.caller,
            unrelated,
            7,
            sched.global_tick,
        ),
        Err(Error::Identity)
    );
}

#[test]
fn fire_and_forget_close_does_not_park_and_does_not_block_a_later_op() {
    let (mut runtime, mut sched, identity) = setup();
    // The final kernel reference is already gone, so the caller stays runnable:
    // a close that parked would resume and re-execute close(2) on a dead fd.
    runtime
        .publish_file_close(identity.registration, identity.caller, 9, sched.global_tick)
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::Running);
    let mut frame = [0u8; api::FRAME_BYTES];
    let close_id = runtime
        .next_file(identity.registration, &mut frame)
        .unwrap()
        .unwrap();
    let request = api::Request::decode(&frame).unwrap();
    assert_eq!(request.op, api::CLOSE);
    assert_eq!(request.token, 9);
    // The pending close names the caller but does not own it, so a later
    // operation from the same caller is admitted rather than refused Busy.
    runtime
        .publish_file(
            identity,
            FileOperation::Read {
                token: 7,
                length: 8,
            },
            None,
            &mut sched,
        )
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::BlockedOnIpc);
    // The close reply frees its slot with no caller to take the result.
    let bytes = reply_frame(identity, close_id, api::CLOSE, 0, 0, &[]);
    runtime
        .reply_file(identity.registration, &bytes, &mut sched)
        .unwrap();
    assert!(runtime.take_file(identity.caller, api::CLOSE).is_none());
    // Only the read publication now remains pullable.
    let read_id = runtime
        .next_file(identity.registration, &mut frame)
        .unwrap()
        .unwrap();
    assert_eq!(api::Request::decode(&frame).unwrap().op, api::READ);
    let bytes = reply_frame(identity, read_id, api::READ, 0, 2, b"hi");
    runtime
        .reply_file(identity.registration, &bytes, &mut sched)
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::Ready);
    let completion = runtime.take_file(identity.caller, api::READ).unwrap();
    assert_eq!(completion.payload.as_slice(), b"hi");
}

#[test]
fn close_reply_does_not_wake_a_caller_parked_on_another_op() {
    let (mut runtime, mut sched, identity) = setup();
    // Publish the close first so it carries the lower request id and is the
    // next frame the service pulls; then park the caller on a read.
    runtime
        .publish_file_close(identity.registration, identity.caller, 9, sched.global_tick)
        .unwrap();
    runtime
        .publish_file(
            identity,
            FileOperation::Read {
                token: 7,
                length: 8,
            },
            None,
            &mut sched,
        )
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::BlockedOnIpc);
    let mut frame = [0u8; api::FRAME_BYTES];
    let close_id = runtime
        .next_file(identity.registration, &mut frame)
        .unwrap()
        .unwrap();
    assert_eq!(api::Request::decode(&frame).unwrap().op, api::CLOSE);
    // A fire-and-forget close owns no continuation: replying it must not wake
    // the caller that is parked on the still-outstanding read.
    let bytes = reply_frame(identity, close_id, api::CLOSE, 0, 0, &[]);
    runtime
        .reply_file(identity.registration, &bytes, &mut sched)
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::BlockedOnIpc);
    // The read's own reply is the one that resumes it.
    let read_id = runtime
        .next_file(identity.registration, &mut frame)
        .unwrap()
        .unwrap();
    let bytes = reply_frame(identity, read_id, api::READ, 0, 3, b"abc");
    runtime
        .reply_file(identity.registration, &bytes, &mut sched)
        .unwrap();
    assert_eq!(sched.processes[0].state, ProcessState::Ready);
    assert_eq!(
        runtime
            .take_file(identity.caller, api::READ)
            .unwrap()
            .payload
            .as_slice(),
        b"abc"
    );
}

#[test]
fn close_timeout_frees_the_slot_without_a_caller_wake() {
    let (mut runtime, mut sched, identity) = setup();
    runtime
        .publish_file_close(identity.registration, identity.caller, 9, sched.global_tick)
        .unwrap();
    sched.global_tick = TIMEOUT_TICKS;
    runtime.expire_files(sched.global_tick);
    runtime.wake_file_callers(&mut sched);
    // No owner parked, so nothing to wake and nothing to take.
    assert_eq!(sched.processes[0].state, ProcessState::Running);
    assert!(runtime.take_file(identity.caller, api::CLOSE).is_none());
    let mut frame = [0u8; api::FRAME_BYTES];
    assert_eq!(
        runtime
            .next_file(identity.registration, &mut frame)
            .unwrap(),
        None
    );
    // A late reply finds no correlation and is refused, never retransmitted.
    let bytes = reply_frame(identity, 1, api::CLOSE, 0, 0, &[]);
    assert_eq!(
        runtime.reply_file(identity.registration, &bytes, &mut sched),
        Err(Error::Identity)
    );
}

#[test]
fn cancelled_mapping_read_rejects_late_reply_and_preserves_exact_close() {
    let (mut runtime, mut sched, identity) = setup();
    let caller = identity.caller;
    let epoch = identity.registration.epoch;
    let token = 7;
    runtime.publish_file_close(identity.registration, caller, token, 0).unwrap();
    runtime.publish_file(identity, FileOperation::Pread {
        token, offset: 4096, length: 16,
    }, None, &mut sched).unwrap();
    let read_slot = runtime.caller_publication(caller).unwrap();
    let request_id = runtime.file_publications[read_slot].as_ref().unwrap().id;

    runtime.cancel_mapping_read(caller, epoch + 1, token);
    runtime.cancel_mapping_read(caller, epoch, token + 1);
    assert_eq!(runtime.caller_publication(caller), Some(read_slot));

    runtime.retire_file_registration(identity.registration);
    // Epoch withdrawal independently discharges copied Close. The terminal
    // PREAD publication remains until the mapping replay rejects its epoch.
    assert_eq!(runtime.caller_publication(caller), Some(read_slot));
    runtime.cancel_mapping_read(caller, epoch, token);
    assert!(runtime.caller_publication(caller).is_none());
    let late = reply_frame(identity, request_id, api::PREAD, 0, 4, b"late");
    assert!(runtime.reply_file(identity.registration, &late, &mut sched).is_err());

    sched.processes[0].state = ProcessState::Running;
    runtime.publish_file_close(identity.registration, caller, token, 0).unwrap();
    runtime.publish_file(identity, FileOperation::Pread {
        token, offset: 0, length: 16,
    }, None, &mut sched).unwrap();
    runtime.cancel_mapping_read(caller, epoch, token);
    let mut frame = [0; api::FRAME_BYTES];
    assert!(runtime.next_file(identity.registration, &mut frame).unwrap().is_some());
    let close = api::Request::decode(&frame).unwrap();
    assert_eq!((close.op, close.token), (api::CLOSE, token));
}

#[test]
fn protected_open_uses_exact_install_compensation_and_reserves_normal_close() {
    let (mut runtime, mut sched, identity) = setup();
    sched.processes[0].service_lookup_restrictions =
        Some(sunlight_ipc::ServiceCapability::HostKeyAdmin.bit());
    let receipt = Receipt::from_parts(
        identity.registration,
        Scope {
            caller: identity.caller,
            namespace_id: 21,
            namespace_generation: 22,
        },
        31,
        32,
    )
    .unwrap();
    let mut frame = [0; api::FRAME_BYTES];
    for (token, install) in [(10, Err(24)), (11, Ok(4))] {
        sched.processes[0].state = ProcessState::Running;
        runtime
            .publish_file(
                identity,
                FileOperation::Open {
                    anchor: 0,
                    path: "/etc/sunlight/.fixture.tmp.synthetic",
                    access: api::OPEN_PRIVATE
                        | api::OPEN_CREATE
                        | api::OPEN_EXCLUSIVE
                        | api::ACCESS_WRITE,
                    mode: 0o600,
                },
                Some(receipt),
                &mut sched,
            )
            .unwrap();
        let id = runtime
            .next_file(identity.registration, &mut frame)
            .unwrap()
            .unwrap();
        let reply = reply_frame(identity, id, api::OPEN, 0, token, &[]);
        runtime
            .reply_file(identity.registration, &reply, &mut sched)
            .unwrap();
        let slot = runtime.caller_publication(identity.caller).unwrap();
        let completion = runtime
            .finish_open(slot, |opened, epoch| {
                assert_eq!((opened, epoch), (token, identity.registration.epoch));
                install
            })
            .unwrap();
        assert_eq!(completion.errno, install.err().unwrap_or(0));
        if install.is_ok() {
            runtime.expire_files(TIMEOUT_TICKS * 2);
            assert_eq!(
                runtime
                    .next_file(identity.registration, &mut frame)
                    .unwrap(),
                None
            );
            runtime
                .publish_file_close(identity.registration, identity.caller, token, 0)
                .unwrap();
        }
        assert_eq!(
            runtime
                .next_file(identity.registration, &mut frame)
                .unwrap(),
            Some(id)
        );
        let close = api::Request::decode(&frame).unwrap();
        assert_eq!(
            (close.op, close.token, close.caller),
            (api::CLOSE, token, identity.caller)
        );
        let reply = reply_frame(identity, id, api::CLOSE, 0, 0, &[]);
        runtime
            .reply_file(identity.registration, &reply, &mut sched)
            .unwrap();
        assert!(runtime.file_publications.iter().all(Option::is_none));
    }
}

#[test]
fn protected_publication_acknowledgement_rechecks_capability_and_incarnation() {
    let (mut runtime, mut sched, identity) = setup();
    let cap = sunlight_ipc::ServiceCapability::HostKeyAdmin.bit();
    let mut frame = [0; api::FRAME_BYTES];
    enum Change {
        None,
        Capability,
        Incarnation,
        Deadline,
    }
    for change in [Change::None, Change::Capability, Change::Incarnation, Change::Deadline] {
        sched.processes[0].state = ProcessState::Running;
        sched.processes[0].service_lookup_restrictions = Some(cap);
        sched.processes[0].foreground.incarnation = identity.caller.incarnation;
        runtime
            .publish_file(
                identity,
                FileOperation::PublishPrivate {
                    token: 10,
                    paths: "/etc/sunlight/.fixture.tmp.synthetic\0/etc/sunlight/fixture",
                    replace: true,
                },
                None,
                &mut sched,
            )
            .unwrap();
        let id = runtime
            .next_file(identity.registration, &mut frame)
            .unwrap()
            .unwrap();
        assert_eq!(
            runtime
                .next_file(identity.registration, &mut frame)
                .unwrap(),
            None
        );
        let reply = reply_frame(identity, id, api::PUBLISH_PRIVATE, 0, 0, &[]);
        match change {
            Change::None => {}
            Change::Capability => sched.processes[0].service_lookup_restrictions = None,
            Change::Incarnation => sched.processes[0].foreground.incarnation += 1,
            Change::Deadline => sched.global_tick += TIMEOUT_TICKS,
        }
        let accepted = matches!(change, Change::None);
        assert_eq!(
            runtime.reply_file(identity.registration, &reply, &mut sched),
            if accepted { Ok(()) } else { Err(Error::Identity) },
        );
        let completion = runtime
            .take_file(identity.caller, api::PUBLISH_PRIVATE)
            .unwrap();
        assert_eq!(completion.errno == 0, accepted);
    }
}
