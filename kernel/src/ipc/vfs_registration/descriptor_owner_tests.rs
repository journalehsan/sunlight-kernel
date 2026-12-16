//! Descriptor admission names the authenticated issuing task, for shared and
//! private tables alike. The kernel has already resolved the number against
//! that task's table; the VFS service separately decides which accepted owner
//! may serve the request. These pin that the issuing task is never replaced by
//! the table's owner and that an exiting issuer learns nothing.
use super::*;
use super::file::tests::scheduler as file_scheduler;
use crate::sched::Scheduler;
use crate::process::{Process, ProcessState};
use crate::ipc::vfs_registration::{process_identity, shared_descriptor_caller};

const ADDRESS_SPACE: u64 = 100;

/// Bind a fixture task to core 0 so the caller selectors read it.
fn current(sched: &Scheduler, idx: usize) {
    let _ = (sched, idx);
}

/// A native group owner: it owns the address space (and therefore its table).
fn group_owner(pid: usize) -> Process {
    let mut process = fixture(pid);
    process.owns_address_space = true;
    process
}

/// An opt-in native worker: it borrows the owner's address space and table.
fn worker(pid: usize, owner_pid: usize) -> Process {
    let mut process = fixture(pid);
    process.shared_owner = Some(owner_pid);
    process
}

fn fixture(pid: usize) -> Process {
    // Borrow the shape of a slot from the file-channel setup, then pin the
    // fields these rules read.
    let mut process = file_scheduler().processes[0].clone();
    process.pid = pid;
    process.state = ProcessState::Running;
    process.shared_owner = None;
    process.foreground.incarnation = pid as u64 * 10 + 1;
    process.address_space.generation = ADDRESS_SPACE;
    process
}

/// The host scheduler always reports slot 0 as the current task, so the
/// subject under test is placed first and its table owner after it.
fn subject_first(subject: Process, others: impl IntoIterator<Item = Process>) -> Scheduler {
    let mut sched = Scheduler::new();
    sched.processes.push(subject);
    sched.processes.extend(others);
    sched
}

#[test]
fn private_task_names_itself() {
    let sched = subject_first(group_owner(10), []);
    assert_eq!(sched.shared_process_index(0), 0);
    assert_eq!(shared_descriptor_caller(&sched), Some(process_identity(&sched.processes[0])));
}

#[test]
fn worker_of_a_shared_table_names_itself_not_the_table_owner() {
    let sched = subject_first(worker(11, 10), [group_owner(10)]);
    // The worker's descriptor table is the owner's table...
    assert_eq!(sched.shared_process_index(0), 1);
    // ...but the caller is the authenticated worker; the service alone may
    // relate it to the opener.
    let worker = process_identity(&sched.processes[0]);
    assert_ne!(worker, process_identity(&sched.processes[1]));
    assert_eq!(shared_descriptor_caller(&sched), Some(worker));
    assert_eq!(
        worker.address_space_generation,
        process_identity(&sched.processes[1]).address_space_generation
    );
}

#[test]
fn worker_without_a_live_matching_owner_resolves_to_itself() {
    let sched = subject_first(worker(21, 99), [group_owner(10)]);
    assert_eq!(sched.shared_process_index(0), 0);
    assert_eq!(shared_descriptor_caller(&sched), Some(process_identity(&sched.processes[0])));
    // The owner retires from its group role; the worker keeps only itself.
    let mut retired = group_owner(10);
    retired.owns_address_space = false;
    let sched = subject_first(worker(22, 10), [retired]);
    assert_eq!(sched.shared_process_index(0), 0);
    assert_eq!(shared_descriptor_caller(&sched), Some(process_identity(&sched.processes[0])));
}

#[test]
fn unrelated_private_tables_never_share_authority() {
    let mut a = group_owner(10);
    let mut b = group_owner(30);
    a.address_space.generation = ADDRESS_SPACE;
    b.address_space.generation = ADDRESS_SPACE + 1;
    let sa = subject_first(a, [b.clone()]);
    let sb = subject_first(b, []);
    let (ia, ib) = (shared_descriptor_caller(&sa).unwrap(), shared_descriptor_caller(&sb).unwrap());
    assert_ne!(ia, ib);
    assert!(!super::file::descriptor_owner_relation(ia, ib));
}

#[test]
fn exiting_issuer_learns_nothing() {
    let mut sched = subject_first(group_owner(10), []);
    assert!(shared_descriptor_caller(&sched).is_some());
    sched.processes[0].exiting = true;
    assert_eq!(shared_descriptor_caller(&sched), None);
}

#[test]
fn descriptor_owner_relation_names_shared_tables_only() {
    use super::file::descriptor_owner_relation;
    let mut sched = Scheduler::new();
    sched.processes.push(group_owner(10));
    sched.processes.push(worker(11, 10));
    let owner = process_identity(&sched.processes[0]);
    let sibling = process_identity(&sched.processes[1]);
    // A sibling worker shares the owner's address space and so its table.
    assert!(descriptor_owner_relation(owner, sibling));
    assert!(!descriptor_owner_relation(owner, owner));
    let mut independent = fixture(40);
    independent.address_space.generation = ADDRESS_SPACE + 1;
    assert!(!descriptor_owner_relation(owner, process_identity(&independent)));
}
