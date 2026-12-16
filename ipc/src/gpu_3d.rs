//! Trusted Display extensions to GpuGetInfo. No caller-supplied GPU commands.
use super::{raw_syscall, SunlightSyscall};

pub const FEATURES: u64 = 1;
pub const CAPSET: u64 = 2;
pub const PROBE: u64 = 3;

// SUBMIT_3D size and padding, then VirGL surface 1 over temporary resource 4,
// one color attachment and a red clear (PIPE_CLEAR_COLOR0).
pub const CLEAR: [u32; 21] = [
    76, 0, 0x00050801, 1, 4, 1, 0, 0, 0x00030005, 1, 0, 1, 0x00080007, 4, 0x3f800000, 0, 0,
    0x3f800000, 0, 0, 0,
];

fn query(op: u64, index: u32) -> Result<[u32; 3], u32> {
    let (ok, msg) =
        unsafe { raw_syscall(SunlightSyscall::GpuGetInfo, op, index as u64, 0, 0, 0, 0, 0) };
    if ok == 0 {
        return Err(msg.words[0] as u32);
    }
    Ok([
        msg.words[0] as u32,
        msg.words[1] as u32,
        msg.words[2] as u32,
    ])
}

pub fn features() -> Result<(bool, u32), u32> {
    query(FEATURES, 0).map(|[virgl, count, _]| (virgl != 0, count))
}
pub fn capset(index: u32) -> Result<[u32; 3], u32> {
    query(CAPSET, index)
}
pub const TRIANGLE: u64 = 4;
pub fn probe(index: u32, draw: bool) -> Result<[u32; 3], u32> {
    query(if draw { TRIANGLE } else { PROBE }, index)
}

// Fixed VirGL wire fixture. Position comes from vertex ID, avoiding any
// additional guest buffer, external shader input or client resource handles.
const VS: &[u8] = b"VERT
DCL SV[0], VERTEXID
DCL OUT[0], POSITION
DCL TEMP[0]
IMM[0] FLT32 {1.0, 2.0, 0.0, 1.0}
IMM[1] FLT32 {1.5, 1.5, 0.0, 0.0}
IMM[2] FLT32 {-0.75, -0.75, 0.0, 1.0}
U2F TEMP[0], SV[0].xxxx
SEQ TEMP[0], TEMP[0], IMM[0]
MAD OUT[0], TEMP[0], IMM[1], IMM[2]
END
\0";
const FS: &[u8] = b"FRAG
DCL OUT[0], COLOR
IMM[0] FLT32 {0.0, 1.0, 0.0, 1.0}
MOV OUT[0], IMM[0]
END
\0";

pub fn triangle() -> ([u32; 256], usize) {
    let mut packet = [0; 256];
    packet[..CLEAR.len()].copy_from_slice(&CLEAR);
    let mut n = CLEAR.len();
    let mut append = |words: &[u32]| {
        packet[n..n + words.len()].copy_from_slice(words);
        n += words.len();
    };
    // Opaque blend with RGBA writes, empty vertex layout, viewport.
    append(&[
        0x000b0101,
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
        0x00010102,
        2,
    ]);
    append(&[0x00010501, 3, 0x00010502, 3]);
    append(&[
        0x00070004, 0, 0x41000000, 0x41000000, 0x3f000000, 0x41000000, 0x41000000, 0x3f000000,
    ]);
    for (stage, src) in [(0, VS), (1, FS)] {
        let handle = 4 + stage;
        let len = src.len() as u32;
        append(&[
            ((5 + len.div_ceil(4)) << 16) | 0x401,
            handle,
            stage,
            len,
            256,
            0,
        ]);
        for chunk in src.chunks(4) {
            let mut word = [0; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            append(&[u32::from_le_bytes(word)]);
        }
        append(&[0x0002001f, handle, stage]);
    }
    // DRAW_VBO, three non-indexed vertices, PIPE_PRIM_TRIANGLES.
    append(&[0x000c0008, 0, 3, 4, 0, 1, 0, 0, 0, 0, 0, 2, 0]);
    packet[0] = (n as u32 - 2) * 4;
    (packet, n)
}

pub mod cube;
