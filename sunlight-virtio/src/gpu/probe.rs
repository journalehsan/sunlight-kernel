//! Shared control queue for Display probes and compositor frames.
mod job;
pub use job::FrameJob;
use super::*;

const CONTEXT: u32 = 1;
const TARGET: u32 = 4; // 1..3 belong to Display, cursor and TTY
const INVALID: u32 = 0xffff_0001;
const BACKING: u64 = 3072; // final KiB of the command page

const UNREF: u32 = 0x102;
const DETACH_BACKING: u32 = 0x107;
const GET_CAPSET_INFO: u32 = 0x108;
const GET_CAPSET: u32 = 0x109;
const OK_CAPSET_INFO: u32 = 0x1102;
const OK_CAPSET: u32 = 0x1103;
const CTX_CREATE: u32 = 0x200;
const CTX_DESTROY: u32 = 0x201;
const CTX_ATTACH_RESOURCE: u32 = 0x202;
const CTX_DETACH_RESOURCE: u32 = 0x203;
const RESOURCE_CREATE_3D: u32 = 0x204;
const TRANSFER_FROM_HOST_3D: u32 = 0x206;
const SUBMIT_3D: u32 = 0x207;

impl VirtioGpu {
    // All payloads are little-endian wire words on x86. Reserve at least 256 bytes
    // for the request, then the response, leaving the backing untouched.
    unsafe fn request(
        &mut self,
        op: u32,
        ctx: u32,
        words: &[u32],
        expected: u32,
        bytes: u32,
    ) -> Result<*const u32, u32> {
        let offset = if op == SUBMIT_3D { 2304 } else { 256 };
        if self.probe_timeout
            || words.len() > (offset - 24) / 4
            || bytes as usize > BACKING as usize - offset
        {
            return Err(INVALID);
        }
        let cmd = self.cmd_virt as *mut VirtioGpuCtrlHdr;
        let rsp = (self.cmd_virt + offset as u64) as *mut u32;
        let mut hdr = VirtioGpuCtrlHdr::cmd(op);
        hdr.ctx_id = ctx;
        if op == TRANSFER_FROM_HOST_3D {
            // TRANSFER_FROM_HOST_3D must complete before CPU reads
            hdr.flags = 1;
            hdr.fence_id = 1;
        }
        cmd.write(hdr);
        words
            .as_ptr()
            .copy_to_nonoverlapping(cmd.add(1).cast(), words.len());
        rsp.cast::<u8>().write_bytes(0, bytes as usize);
        let q = &self.controlq;
        let slot = q.last_used_idx % q.queue_size;
        let used = (q.used_virt + 4 + 8 * slot as u64) as *const u32;
        let code = self.ctrl2(
            self.cmd_phys,
            24 + words.len() as u32 * 4,
            self.cmd_phys + offset as u64,
            bytes,
            rsp,
        );
        if code == DRIVER_ERR_TIMEOUT {
            self.probe_timeout = true;
            return Err(code);
        }
        if code != expected {
            return Err(code);
        }
        if used.read_volatile() != 0 || used.add(1).read_volatile() != bytes {
            return Err(INVALID);
        }
        if op == TRANSFER_FROM_HOST_3D
            && (rsp.add(1).read_volatile() & 1 == 0
                || rsp.add(2).cast::<u64>().read_volatile() != 1)
        {
            return Err(INVALID);
        }
        Ok(rsp.add(6))
    }

    /// # Safety
    /// Both queues and all mapped DMA frames must remain live and exclusive.
    pub unsafe fn capset_info(&mut self, index: u32) -> Result<[u32; 3], u32> {
        if !self.virgl || index >= self.capsets {
            return Err(INVALID);
        }
        let p = self.request(GET_CAPSET_INFO, 0, &[index, 0], OK_CAPSET_INFO, 40)?;
        Ok([
            p.read_volatile(),
            p.add(1).read_volatile(),
            p.add(2).read_volatile(),
        ])
    }

    unsafe fn command(&mut self, op: u32, ctx: u32, data: &[u32]) -> Result<(), u32> {
        self.request(op, ctx, data, VIRTIO_GPU_RESP_OK_NODATA, 24)
            .map(|_| ())
    }

    /// # Safety
    /// Hold GPU_DEVICE throughout and supply only a built-in probe stream.
    /// On timeout the owner must retire the device before releasing the lock.
    pub unsafe fn probe_context(&mut self, index: u32, stream: &[u32]) -> Result<[u32; 3], u32> {
        if self.probe_pending
            || stream.len() < 2
            || stream.len() > 256
            || stream[0] as usize != (stream.len() - 2) * 4
            || stream[1] != 0
        {
            return Err(INVALID);
        }
        let [id, version, size] = self.capset_info(index)?;
        if id != 1 || version == 0 || !(4..=2792).contains(&size) {
            return Err(INVALID);
        }
        let caps = self.request(GET_CAPSET, 0, &[id, 1], OK_CAPSET, 24 + size)?;
        if caps.read_volatile() == 0 {
            return Err(INVALID);
        }
        self.probe_pending = true;
        let mut name = [0; 18];
        name[0] = 4;
        name[2] = u32::from_le_bytes(*b"sun3");
        self.command(CTX_CREATE, CONTEXT, &name)?;
        let mut created = false;
        let mut backed = false;
        let mut attached = false;
        let result = (|| {
            // PIPE_TEXTURE_2D, B8G8R8A8_UNORM, PIPE_BIND_RENDER_TARGET.
            self.command(
                RESOURCE_CREATE_3D,
                0,
                &[TARGET, 2, 1, 2, 16, 16, 1, 1, 0, 0, 0, 0],
            )?;
            created = true;
            let pixels = (self.cmd_virt + BACKING) as *mut u32;
            pixels.write_bytes(0, 256);
            let addr = self.cmd_phys + BACKING;
            self.command(
                VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING,
                0,
                &[TARGET, 1, addr as u32, (addr >> 32) as u32, 1024, 0],
            )?;
            backed = true;
            self.command(CTX_ATTACH_RESOURCE, CONTEXT, &[TARGET, 0])?;
            attached = true;
            self.command(SUBMIT_3D, CONTEXT, stream)?;
            self.command(
                TRANSFER_FROM_HOST_3D,
                CONTEXT,
                &[0, 0, 0, 16, 16, 1, 0, 0, TARGET, 0, 0, 0],
            )?;
            // Return a digest over every pixel plus two independent samples.
            let mut hash = 0x811c9dc5u32;
            for i in 0..256 {
                hash = (hash ^ pixels.add(i).read_volatile()).wrapping_mul(0x01000193);
            }
            Ok([
                hash,
                pixels.read_volatile(),
                pixels.add(5 * 16 + 5).read_volatile(),
            ])
        })();
        // Keep unwinding on a device error. Never reuse IDs after uncertain cleanup.
        let mut cleanup = Ok(());
        if attached {
            cleanup = self.command(CTX_DETACH_RESOURCE, CONTEXT, &[TARGET, 0]);
        }
        if backed {
            cleanup = cleanup.and(self.command(DETACH_BACKING, 0, &[TARGET, 0]));
        }
        if created {
            cleanup = cleanup.and(self.command(UNREF, 0, &[TARGET, 0]));
        }
        cleanup = cleanup.and(self.command(CTX_DESTROY, CONTEXT, &[]));
        cleanup?;
        self.probe_pending = false;
        result
    }
}

impl VirtioGpu {
    /// One frame under the same queue lock as the startup probe.
    /// # Safety
    /// Supply the built-in stream and exclusive contiguous DMA backing.
    /// Quarantine backing on uncertain settlement or timeout.
    pub unsafe fn indexed_frame(
        &mut self,
        stream: &[u32],
        width: u32,
        height: u32,
        addr: u64,
    ) -> Result<(), u32> {
        if !self.virgl || self.probe_pending {
            return Err(INVALID);
        }
        let bytes = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(INVALID)?;
        self.probe_pending = true;
        let mut name = [0; 18];
        name[0] = 4;
        name[2] = u32::from_le_bytes(*b"cube");
        self.command(CTX_CREATE, CONTEXT, &name)?;
        let mut created = 0;
        let mut attached = 0;
        let mut backed = false;
        let result = (|| {
            // Color, depth, vertex buffer and index buffer respectively.
            for (target, format, bind, w, h) in [
                (2, 1, 2, width, height),
                (2, 18, 1, width, height),
                (0, 64, 16, 480, 1),
                (0, 64, 32, 144, 1),
            ] {
                let id = TARGET + created;
                self.command(
                    RESOURCE_CREATE_3D,
                    0,
                    &[id, target, format, bind, w, h, 1, 1, 0, 0, 0, 0],
                )?;
                created += 1;
                if id == TARGET {
                    self.command(
                        VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING,
                        0,
                        &[id, 1, addr as u32, (addr >> 32) as u32, bytes, 0],
                    )?;
                    backed = true;
                }
                self.command(CTX_ATTACH_RESOURCE, CONTEXT, &[id, 0])?;
                attached += 1;
            }
            self.command(SUBMIT_3D, CONTEXT, stream)?;
            self.command(
                TRANSFER_FROM_HOST_3D,
                CONTEXT,
                &[0, 0, 0, width, height, 1, 0, 0, TARGET, 0, 0, 0],
            )
        })();
        let mut cleanup = Ok(());
        for i in (0..created).rev() {
            let id = TARGET + i;
            if i < attached {
                cleanup = cleanup.and(self.command(CTX_DETACH_RESOURCE, CONTEXT, &[id, 0]));
            }
            if i == 0 && backed {
                cleanup = cleanup.and(self.command(DETACH_BACKING, 0, &[id, 0]));
            }
            cleanup = cleanup.and(self.command(UNREF, 0, &[id, 0]));
        }
        cleanup.and(self.command(CTX_DESTROY, CONTEXT, &[]))?;
        self.probe_pending = false;
        result
    }
    pub fn frame_settled(&self) -> bool {
        !self.probe_pending && !self.probe_timeout
    }
}
