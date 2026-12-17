use super::*;
use ::sunlight_ipc::gpu_3d::cube::{self, Layout};
use sunlight_virtio::{gpu::FrameJob, VirtioGpu};

struct Active {
    owner: u64,
    id: u64,
    base: PhysAddr,
    layout: Layout,
    job: FrameJob,
    #[cfg(feature = "gpu-comp-test")]
    observed: bool,
    #[cfg(feature = "gpu-comp-settlement")]
    trace: Trace,
}

static ACTIVE: spin::Mutex<Option<Active>> = spin::Mutex::new(None);

impl Active {
    unsafe fn check(&mut self, gpu: &mut VirtioGpu) -> Result<bool, u32> {
        #[cfg(feature = "gpu-comp-settlement")]
        let pending = self.job.outstanding();
        #[cfg(feature = "gpu-comp-settlement")]
        let check_begin = if pending && self.trace.timeline.is_some() {
            crate::arch::x86_64::interrupts::now_ns()
        } else {
            0
        };
        let result = unsafe { self.job.check(gpu) };
        #[cfg(feature = "gpu-comp-settlement")]
        if pending {
            self.trace.check(result, check_begin);
        }
        result
    }
}

#[cfg(feature = "gpu-comp-settlement")]
#[derive(Default)]
struct Trace {
    issued: u32,
    completed: u32,
    prepare_begin: u64,
    prepare_end: u64,
    timeline: Option<[CommandSample; 22]>,
}

#[cfg(feature = "gpu-comp-settlement")]
#[derive(Clone, Copy, Default)]
struct CommandSample {
    op: u32,
    used: u16,
    issue_cpu: usize,
    check_cpu: usize,
    submit: u64,
    last_pending: u64,
    observed: u64,
    checks: u32,
}

#[cfg(feature = "gpu-comp-settlement")]
impl Trace {
    fn issue(&mut self, job: &FrameJob, submit: u64) {
        if let Some(timeline) = self.timeline.as_mut() {
            let sample = &mut timeline[self.issued as usize];
            let (op, used) = job.pending_command().expect("new GPU command");
            *sample = CommandSample {
                op,
                used,
                issue_cpu: crate::sched::current_cpu_id(),
                submit,
                ..CommandSample::default()
            };
        }
        self.issued += 1;
    }

    fn check(&mut self, result: Result<bool, u32>, check_begin: u64) {
        if let Some(timeline) = self.timeline.as_mut() {
            let sample = &mut timeline[self.completed as usize];
            sample.checks += 1;
            if result == Ok(false) {
                sample.last_pending = check_begin;
            } else if result == Ok(true) {
                sample.observed = crate::arch::x86_64::interrupts::now_ns();
                sample.check_cpu = crate::sched::current_cpu_id();
            }
        }
        self.completed += u32::from(result == Ok(true));
    }
}

pub(super) fn display_device() -> spin::MutexGuard<'static, Option<VirtioGpu>> {
    let mut device = crate::GPU_DEVICE.lock();
    let mut slot = ACTIVE.lock();
    if let (Some(active), Some(gpu)) = (slot.as_mut(), device.as_mut()) {
        while active.job.outstanding() {
            match unsafe { active.check(gpu) } {
                Ok(true) => break,
                Ok(false) => core::hint::spin_loop(),
                Err(_) => {
                    #[cfg(feature = "gpu-comp-settlement")]
                    crate::serial_println!(
                        "[05I-DMA] quarantine vm={} id={} base={} pages={} source=display",
                        active.owner,
                        active.id,
                        active.base.as_u64(),
                        active.layout.pages
                    );
                    *device = None;
                    break;
                }
            }
        }
    }
    device
}

pub(super) fn step(frame: &mut SyscallFrame, owner: u64) -> u64 {
    let mut device = crate::GPU_DEVICE.lock();
    let mut slot = ACTIVE.lock();
    if frame.rdi == cube::RECOVER && slot.is_none() {
        return 1;
    }
    let Some(gpu) = device.as_mut() else {
        return gpu_err(frame, GPU_ERR_NO_DEVICE, 0);
    };
    if frame.rdi == cube::BEGIN {
        #[cfg(feature = "gpu-comp-settlement")]
        let prepare_begin = crate::arch::x86_64::interrupts::now_ns();
        if slot.is_some() || !gpu.virgl || !gpu.frame_settled() || frame.r9 == 0 {
            return gpu_err(frame, GPU_ERR_NO_DEVICE, 0);
        }
        let Some(layout) = Layout::unpack(frame.r8) else {
            return gpu_err(frame, GPU_ERR_BAD_ARGS, 0);
        };
        let mut matrix = [0u32; 16];
        if copy_from_user(frame.rsi, unsafe {
            core::slice::from_raw_parts_mut(matrix.as_mut_ptr().cast(), 64)
        })
        .is_err()
        {
            return gpu_err(frame, GPU_ERR_BAD_ARGS, 0);
        }
        let Some(base) = crate::PMM.lock().alloc_frames(layout.pages) else {
            return gpu_err(frame, GPU_ERR_NO_DEVICE, 0);
        };
        let address = crate::HHDM_REQ.response().expect("hhdm").offset + base.as_u64();
        unsafe { (address as *mut u8).write_bytes(0, layout.bytes) };
        let mut job = FrameJob::new(layout.width, layout.height, base.as_u64(), frame.r9);
        job.len = cube::encode_sized(&mut job.packet, &matrix, layout);
        *slot = Some(Active {
            owner,
            id: frame.r9,
            base,
            layout,
            job,
            #[cfg(feature = "gpu-comp-test")]
            observed: false,
            #[cfg(feature = "gpu-comp-settlement")]
            trace: Trace {
                prepare_begin,
                prepare_end: crate::arch::x86_64::interrupts::now_ns(),
                timeline: (frame.r9 == 1 || frame.r9 % 128 == 0)
                    .then(|| [CommandSample::default(); 22]),
                ..Trace::default()
            },
        });
        #[cfg(feature = "gpu-comp-settlement")]
        crate::serial_println!(
            "[05I-DMA] allocate vm={owner} id={} base={} pages={}",
            frame.r9,
            base.as_u64(),
            layout.pages
        );
    }
    let Some(active) = slot.as_mut() else {
        return gpu_err(frame, GPU_ERR_BAD_ARGS, 0);
    };
    let recovering = frame.rdi == cube::RECOVER;
    if recovering {
        if active.owner >= owner {
            return gpu_err(frame, GPU_ERR_BAD_ARGS, 0);
        }
    } else if (active.owner, active.id) != (owner, frame.r9) {
        return gpu_err(frame, GPU_ERR_BAD_ARGS, 0);
    }
    match unsafe { active.check(gpu) } {
        Err(code) => {
            #[cfg(feature = "gpu-comp-settlement")]
            crate::serial_println!(
                "[05I-DMA] quarantine vm={} id={} base={} pages={} code={code}",
                active.owner,
                active.id,
                active.base.as_u64(),
                active.layout.pages
            );
            *device = None;
            return gpu_err(frame, code as u64, 0);
        }
        Ok(false) => {
            #[cfg(feature = "gpu-comp-test")]
            if active.id == 1 && !active.observed {
                active.observed = true;
                crate::serial_println!(
                    "[05H] pending owner={} id={} ns={}",
                    active.owner,
                    active.id,
                    crate::arch::x86_64::interrupts::now_ns()
                );
            }
            return 2;
        }
        Ok(true) => {}
    }
    #[cfg(feature = "gpu-comp-settlement")]
    let submit = if active.trace.timeline.is_some() {
        crate::arch::x86_64::interrupts::now_ns()
    } else {
        0
    };
    let Some(mut result) = (unsafe { active.job.issue(gpu) }) else {
        #[cfg(feature = "gpu-comp-settlement")]
        active.trace.issue(&active.job, submit);
        #[cfg(feature = "gpu-comp-test")]
        if frame.rdi == cube::BEGIN && active.id == 1 {
            crate::serial_println!(
                "[05H] issued owner={} id={} ns={}",
                active.owner,
                active.id,
                crate::arch::x86_64::interrupts::now_ns()
            );
        }
        return 3;
    };
    #[cfg(feature = "gpu-comp-test")]
    if active.id == 1 || recovering {
        crate::serial_println!(
            "[05H] retired owner={} id={} recovery={} pages={} ns={}",
            active.owner,
            active.id,
            recovering,
            active.layout.pages,
            crate::arch::x86_64::interrupts::now_ns()
        );
    }
    let retired = slot.take().unwrap();
    let Active { base, layout, .. } = retired;
    drop(slot);
    drop(device);
    #[cfg(feature = "gpu-comp-settlement")]
    let delivery_begin = retired
        .trace
        .timeline
        .as_ref()
        .map(|_| crate::arch::x86_64::interrupts::now_ns());
    if result.is_ok() && !recovering && frame.rdx != 0 {
        let address = crate::HHDM_REQ.response().expect("hhdm").offset + base.as_u64();
        let pixels = unsafe { core::slice::from_raw_parts(address as *const u8, layout.bytes) };
        if frame.r10 != layout.bytes as u64 / 4 || copy_to_user(frame.rdx, pixels).is_err() {
            result = Err(GPU_ERR_BAD_ARGS as u32)
        }
    }
    #[cfg(feature = "gpu-comp-settlement")]
    let delivery_end = delivery_begin.map(|_| crate::arch::x86_64::interrupts::now_ns());
    let mut pmm = crate::PMM.lock();
    #[cfg(feature = "gpu-comp-settlement")]
    let free_before = pmm.free_page_count();
    for index in 0..layout.pages {
        pmm.free_frame(base + (index * 4096) as u64);
    }
    #[cfg(feature = "gpu-comp-settlement")]
    {
        assert_eq!(pmm.free_page_count(), free_before + layout.pages);
        assert_eq!(retired.trace.issued, retired.trace.completed);
        let retire_end = crate::arch::x86_64::interrupts::now_ns();
        drop(pmm);
        crate::serial_println!(
            "[05I-DMA] reclaim vm={} id={} base={} pages={} recovery={} issued={} completed={} result={result:?}",
            retired.owner, retired.id, base.as_u64(), layout.pages, recovering,
            retired.trace.issued, retired.trace.completed
        );
        if let Some(timeline) = retired.trace.timeline {
            crate::serial_println!(
                "[05I-STAGE] vm={} id={} prepare_begin={} prepare_end={} delivery_begin={} delivery_end={} retire_end={} copy={}",
                retired.owner, retired.id, retired.trace.prepare_begin, retired.trace.prepare_end,
                delivery_begin.unwrap(), delivery_end.unwrap(), retire_end, !recovering && frame.rdx != 0
            );
            for (ordinal, sample) in timeline
                .iter()
                .take(retired.trace.issued as usize)
                .enumerate()
            {
                crate::serial_println!(
                    "[05I-CMD] vm={} id={} ordinal={} op={:#x} used={} issue_cpu={} check_cpu={} submit={} last_pending={} observed={} checks={}",
                    retired.owner, retired.id, ordinal, sample.op, sample.used, sample.issue_cpu,
                    sample.check_cpu, sample.submit, sample.last_pending, sample.observed, sample.checks
                );
            }
        }
    }
    match result {
        Ok(()) => 1,
        Err(code) => gpu_err(frame, code as u64, 0),
    }
}
