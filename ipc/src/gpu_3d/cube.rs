//! Fixed indexed draw. Only the four rows of the transform vary.
use super::{raw_syscall, SunlightSyscall};
pub const FRAME: u64 = 5;
pub const SIDE: u32 = 320;
pub const BYTES: usize = (SIDE * SIDE * 4) as usize;

pub fn draw(matrix: &[u32; 16], pixels: &mut [u32]) -> Result<(), u32> {
    if pixels.len() != BYTES / 4 {
        return Err(1);
    }
    let (ok, msg) = unsafe {
        raw_syscall(
            SunlightSyscall::GpuGetInfo,
            FRAME,
            matrix.as_ptr() as u64,
            pixels.as_mut_ptr() as u64,
            0,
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
    const HALF: u32 = ((SIDE / 2) as f32).to_bits();
    add(&[0x70004, 0, HALF, HALF, 0x3f000000, HALF, HALF, 0x3f000000]);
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
