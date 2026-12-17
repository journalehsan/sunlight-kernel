//! Indexed draw with a tightly packed XRGB readback.
use super::{raw_syscall, SunlightSyscall};
pub const FRAME: u64 = 5;
pub const BEGIN: u64 = 6;
pub const ADVANCE: u64 = 7;
pub const RECOVER: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameStep {
    Complete,
    Pending,
    Submitted,
}

pub fn frame_step(
    selector: u64,
    id: u64,
    matrix: Option<&[u32; 16]>,
    dimensions: u64,
    output: Option<&mut [u32]>,
) -> Result<FrameStep, u32> {
    let capacity = output.as_ref().map_or(0, |data| data.len() as u64);
    let (status, reply) = unsafe {
        raw_syscall(
            SunlightSyscall::GpuGetInfo,
            selector,
            matrix.map_or(0, |data| data.as_ptr() as u64),
            output.map_or(0, |data| data.as_mut_ptr() as u64),
            dimensions,
            id,
            capacity,
            0,
        )
    };
    match status {
        1 => Ok(FrameStep::Complete),
        2 => Ok(FrameStep::Pending),
        3 => Ok(FrameStep::Submitted),
        _ => Err(reply.words[0] as u32),
    }
}
pub const SIDE: u32 = 320;
pub const BYTES: usize = (SIDE * SIDE * 4) as usize;

pub const MAX_AXIS: u32 = 2048;
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub bytes: usize,
    pub pages: usize,
}
impl Layout {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let stride = (width as usize).checked_mul(4)?;
        let bytes = stride.checked_mul(height as usize)?;
        if width == 0
            || height == 0
            || width > MAX_AXIS
            || height > MAX_AXIS
            || !(64..=MAX_BYTES).contains(&bytes)
        {
            return None;
        }
        Some(Self {
            width,
            height,
            stride,
            bytes,
            pages: bytes.div_ceil(4096),
        })
    }
    pub fn unpack(size: u64) -> Option<Self> {
        Self::new((size >> 32) as u32, size as u32)
    }
}
pub fn draw(matrix: &[u32; 16], pixels: &mut [u32]) -> Result<(), u32> {
    draw_sized(Layout::new(SIDE, SIDE).unwrap(), matrix, pixels)
}
pub fn draw_sized(layout: Layout, matrix: &[u32; 16], pixels: &mut [u32]) -> Result<(), u32> {
    if Layout::new(layout.width, layout.height) != Some(layout) || pixels.len() != layout.bytes / 4
    {
        return Err(1);
    }
    let (ok, msg) = unsafe {
        raw_syscall(
            SunlightSyscall::GpuGetInfo,
            FRAME,
            matrix.as_ptr() as u64,
            pixels.as_mut_ptr() as u64,
            crate::gpu_comp::size(layout.width, layout.height),
            0,
            0,
            0,
        )
    };
    if ok == 0 {
        Err(msg.words[0] as u32)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod resize_tests {
    use super::*;
    #[test]
    fn reject_invalid_or_unbackable_targets() {
        for (width, height) in [
            (0, 320),
            (320, 0),
            (3, 5),
            (2049, 1),
            (2048, 1025),
            (u32::MAX, u32::MAX),
        ] {
            assert!(Layout::new(width, height).is_none());
        }
        assert_eq!(Layout::new(2048, 1024).unwrap().bytes, MAX_BYTES);
    }
    #[test]
    fn odd_pitch_and_fractional_viewport() {
        let layout = Layout::new(513, 377).unwrap();
        assert_eq!(
            (layout.stride, layout.bytes, layout.pages),
            (2052, 773604, 189)
        );
        let mut packet = [0; 512];
        let length = encode_sized(&mut packet, &[0; 16], layout);
        let viewport = packet[..length]
            .windows(8)
            .find(|words| words[0] == 0x70004)
            .unwrap();
        assert_eq!(&viewport[2..4], &[256.5f32.to_bits(), 188.5f32.to_bits()]);
        assert_eq!(&viewport[2..5], &viewport[5..8]);
    }
}

const VS: &[u8] = b"VERT
DCL IN[0..1]
DCL CONST[0..3]
DCL OUT[0], POSITION
DCL OUT[1], GENERIC[0]
DP4 OUT[0].x, IN[0], CONST[0]
DP4 OUT[0].y, IN[0], CONST[1]
DP4 OUT[0].z, IN[0], CONST[2]
DP4 OUT[0].w, IN[0], CONST[3]
MOV OUT[1], IN[1]
END
\0";
const FS: &[u8] = b"FRAG
DCL IN[0], GENERIC[0], LINEAR
DCL OUT[0], COLOR
MOV OUT[0], IN[0]
END
\0";

pub fn encode(packet: &mut [u32; 512], matrix: &[u32; 16]) -> usize {
    encode_sized(packet, matrix, Layout::new(SIDE, SIDE).unwrap())
}
pub fn encode_sized(packet: &mut [u32; 512], matrix: &[u32; 16], layout: Layout) -> usize {
    let mut n = 2;
    let mut add = |words: &[u32]| {
        packet[n..n + words.len()].copy_from_slice(words);
        n += words.len();
    };
    // BGRA and Z32_FLOAT surfaces, clear depth to double 1.0.
    add(&[
        0x50801,
        1,
        4,
        1,
        0,
        0,
        0x50801,
        6,
        5,
        18,
        0,
        0,
        0x30005,
        1,
        6,
        1,
        0x80007,
        5,
        0.04f32.to_bits(),
        0.07f32.to_bits(),
        0.14f32.to_bits(),
        1f32.to_bits(),
        0,
        0x3ff00000,
        0,
    ]);
    // RGBA writes and depth enable/write/LESS.
    add(&[
        0xb0101,
        2,
        0,
        0,
        15 << 27,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0x10102,
        2,
        0x50301,
        7,
        7,
        0,
        0,
        0,
        0x10302,
        7,
    ]);
    let half_x = (layout.width as f32 * 0.5).to_bits();
    let half_y = (layout.height as f32 * 0.5).to_bits();
    add(&[
        0x70004, 0, half_x, half_y, 0x3f000000, half_x, half_y, 0x3f000000,
    ]);
    // Inline writes to vertex and index resources. Duplicate corners at color seams.
    add(&[(11 + 24 * 5) << 16 | 9, 6, 0, 2, 0, 0, 0, 0, 0, 480, 1, 1]);
    for (face, color) in [
        ([4, 5, 7, 6], 0xffffbf28),
        ([0, 2, 3, 1], 0xff6048ff),
        ([0, 4, 6, 2], 0xffb05cff),
        ([1, 3, 7, 5], 0xff70de39),
        ([0, 1, 5, 4], 0xff37baff),
        ([2, 6, 7, 3], 0xffff68ab),
    ] {
        for corner in face {
            let coord = |bit| {
                if corner & bit == 0 {
                    0xbf800000
                } else {
                    0x3f800000
                }
            };
            add(&[coord(1), coord(2), coord(4), 0x3f800000, color]);
        }
    }
    add(&[(11 + 36) << 16 | 9, 7, 0, 2, 0, 0, 0, 0, 0, 144, 1, 1]);
    for i in (0..24).step_by(4) {
        add(&[i, i + 1, i + 2, i, i + 2, i + 3]);
    }
    // float4 position and RGBA8_UNORM, stride 20, u32 indices.
    add(&[
        0x90501, 3, 0, 0, 0, 31, 16, 0, 0, 67, 0x10502, 3, 0x30006, 20, 0, 6, 0x3000b, 7, 4, 0,
    ]);
    for (stage, src) in [(0, VS), (1, FS)] {
        let len = src.len() as u32;
        add(&[
            ((5 + len.div_ceil(4)) << 16) | 0x401,
            4 + stage,
            stage,
            len,
            256,
            0,
        ]);
        for chunk in src.chunks(4) {
            let mut word = [0; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            add(&[u32::from_le_bytes(word)]);
        }
        add(&[0x2001f, 4 + stage, stage]);
    }
    add(&[0x12000c, 0, 0]);
    add(matrix);
    add(&[0xc0008, 0, 36, 4, 1, 1, 0, 0, 0, 0, 0, 23, 0]);
    packet[0] = (n as u32 - 2) * 4;
    packet[1] = 0;
    n
}
