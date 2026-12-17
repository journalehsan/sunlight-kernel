use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Context,
    Create,
    Back,
    Attach,
    Submit,
    Read,
    Detach,
    Unback,
    Unref,
    Destroy,
    Done,
}

pub struct FrameJob {
    pub packet: [u32; 512],
    pub len: usize,
    width: u32,
    height: u32,
    address: u64,
    fence: u64,
    step: Step,
    created: u32,
    attached: u32,
    backed: bool,
    pending: Option<(u16, usize)>,
    error: Option<u32>,
    checks: u32,
}

impl FrameJob {
    pub const fn new(width: u32, height: u32, address: u64, fence: u64) -> Self {
        Self {
            packet: [0; 512],
            len: 0,
            width,
            height,
            address,
            fence,
            step: Step::Context,
            created: 0,
            attached: 0,
            backed: false,
            pending: None,
            error: None,
            checks: 0,
        }
    }

    fn retire(&self) -> Step {
        if self.created == 0 {
            Step::Destroy
        } else if self.attached == self.created {
            Step::Detach
        } else if self.created == 1 && self.backed {
            Step::Unback
        } else {
            Step::Unref
        }
    }

    fn accept(&mut self, code: u32) -> Result<(), u32> {
        use Step::*;
        if code != VIRTIO_GPU_RESP_OK_NODATA {
            self.error.get_or_insert(code);
            self.step = match self.step {
                Context => Done,
                Detach | Unback | Unref | Destroy | Done => return Err(code),
                _ => self.retire(),
            };
            return Ok(());
        }
        self.step = match self.step {
            Context => Create,
            Create => {
                self.created += 1;
                if self.created == 1 {
                    Back
                } else {
                    Attach
                }
            }
            Back => {
                self.backed = true;
                Attach
            }
            Attach => {
                self.attached += 1;
                if self.attached == 4 {
                    Submit
                } else {
                    Create
                }
            }
            Submit => Read,
            Read => self.retire(),
            Detach => {
                self.attached -= 1;
                self.retire()
            }
            Unback => {
                self.backed = false;
                self.retire()
            }
            Unref => {
                self.created -= 1;
                self.retire()
            }
            Destroy => Done,
            Done => return Err(INVALID),
        };
        Ok(())
    }

    fn payload<'a>(&'a self, data: &'a mut [u32; 18]) -> (u32, u32, &'a [u32]) {
        use Step::*;
        let id = TARGET + self.created.saturating_sub(1);
        data[0] = id;
        match self.step {
            Context => {
                data[0] = 4;
                data[2] = u32::from_le_bytes(*b"cube");
                (CTX_CREATE, CONTEXT, data)
            }
            Create => {
                let (target, format, bind, width, height) = [
                    (2, 1, 2, self.width, self.height),
                    (2, 18, 1, self.width, self.height),
                    (0, 64, 16, 480, 1),
                    (0, 64, 32, 144, 1),
                ][self.created as usize];
                data[..8].copy_from_slice(&[
                    TARGET + self.created,
                    target,
                    format,
                    bind,
                    width,
                    height,
                    1,
                    1,
                ]);
                (RESOURCE_CREATE_3D, 0, &data[..12])
            }
            Back => {
                data[1..5].copy_from_slice(&[
                    1,
                    self.address as u32,
                    (self.address >> 32) as u32,
                    self.width * self.height * 4,
                ]);
                (VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING, 0, &data[..6])
            }
            Attach => (CTX_ATTACH_RESOURCE, CONTEXT, &data[..2]),
            Submit => (SUBMIT_3D, CONTEXT, &self.packet[..self.len]),
            Read => {
                data[..9].copy_from_slice(&[0, 0, 0, self.width, self.height, 1, 0, 0, TARGET]);
                (TRANSFER_FROM_HOST_3D, CONTEXT, &data[..12])
            }
            Detach => (CTX_DETACH_RESOURCE, CONTEXT, &data[..2]),
            Unback => (DETACH_BACKING, 0, &data[..2]),
            Unref => (UNREF, 0, &data[..2]),
            Destroy => (CTX_DESTROY, CONTEXT, &[]),
            Done => unreachable!(),
        }
    }

    pub fn outstanding(&self) -> bool {
        self.pending.is_some()
    }

    pub fn pending_command(&self) -> Option<(u32, u16)> {
        let (index, _) = self.pending?;
        Some((self.payload(&mut [0; 18]).0, index))
    }

    /// # Safety
    /// Hold the device lock; retain exclusive command storage and DMA backing
    /// until the matching used entry is validated. Poison on transport failure.
    pub unsafe fn check(&mut self, gpu: &mut VirtioGpu) -> Result<bool, u32> {
        let Some((index, offset)) = self.pending else {
            return Ok(true);
        };
        let queue = &mut gpu.controlq;
        let response = (gpu.cmd_virt + offset as u64) as *const u32;
        let used = (queue.used_virt + 4 + 8 * (index % queue.queue_size) as u64) as *const u32;
        if queue.last_used_idx != index {
            return Err(INVALID);
        }
        let Some(code) = VirtioGpu::try_complete(queue, response) else {
            self.checks += 1;
            if self.checks >= 10_000_000 {
                return Err(DRIVER_ERR_TIMEOUT);
            }
            return Ok(false);
        };
        if used.read_volatile() != 0
            || used.add(1).read_volatile() != 24
            || (queue.used_virt.wrapping_add(2) as *const u16).read_volatile()
                != index.wrapping_add(1)
            || (self.step == Step::Read
                && code == VIRTIO_GPU_RESP_OK_NODATA
                && (response.add(1).read_volatile() & 1 == 0
                    || response.add(2).cast::<u64>().read_volatile() != self.fence))
        {
            return Err(INVALID);
        }
        self.pending = None;
        self.accept(code)?;
        Ok(true)
    }

    /// # Safety
    /// Same exclusion and backing requirements as check. Only submit between commands.
    pub unsafe fn issue(&mut self, gpu: &mut VirtioGpu) -> Option<Result<(), u32>> {
        assert!(self.pending.is_none());
        if self.step == Step::Done {
            gpu.probe_pending = false;
            return Some(self.error.map_or(Ok(()), Err));
        }
        gpu.probe_pending = true;
        let mut data = [0; 18];
        let (op, ctx, words) = self.payload(&mut data);
        let offset = if op == SUBMIT_3D { 2304 } else { 256 };
        let command = gpu.cmd_virt as *mut VirtioGpuCtrlHdr;
        let mut header = VirtioGpuCtrlHdr::cmd(op);
        header.ctx_id = ctx;
        if op == TRANSFER_FROM_HOST_3D {
            header.flags = 1;
            header.fence_id = self.fence;
        }
        command.write(header);
        words
            .as_ptr()
            .copy_to_nonoverlapping(command.add(1).cast(), words.len());
        ((gpu.cmd_virt + offset) as *mut u8).write_bytes(0, 24);
        VirtioGpu::submit2(
            &mut gpu.controlq,
            QUEUE_CONTROLQ,
            gpu.cmd_phys,
            24 + words.len() as u32 * 4,
            gpu.cmd_phys + offset,
            24,
            gpu.notify_base,
            gpu.notify_multiplier,
        );
        self.pending = Some((gpu.controlq.last_used_idx, offset as usize));
        self.checks = 0;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setup_failure_rolls_back_only_confirmed_objects() {
        for fail in 0..=12 {
            let mut job = FrameJob::new(320, 320, 4096, 42);
            let mut commands = 0;
            while job.step != Step::Done {
                assert!(commands < 23);
                let mut payload = [0; 18];
                let (op, _, words) = job.payload(&mut payload);
                if matches!(op, UNREF | CTX_DETACH_RESOURCE) {
                    assert_eq!(words[0], TARGET + job.created - 1);
                }
                job.accept(if commands == fail && fail < 12 {
                    0x1200
                } else {
                    VIRTIO_GPU_RESP_OK_NODATA
                })
                .unwrap();
                commands += 1;
            }
            assert_eq!((job.created, job.attached, job.backed), (0, 0, false));
            assert_eq!(job.error.is_some(), fail < 12);
        }
    }

    #[test]
    fn failed_retirement_never_certifies_reuse() {
        let mut job = FrameJob::new(320, 320, 4096, 42);
        for _ in 0..12 {
            job.accept(VIRTIO_GPU_RESP_OK_NODATA).unwrap();
        }
        assert_eq!(job.step, Step::Detach);
        assert_eq!(job.accept(0x1200), Err(0x1200));
        assert!(job.backed);
        assert_eq!(job.created, 4);
    }
}
