//! Bounded, single-scan baseline JPEG output for packet consumers.

use core::ops::Range;
use zune_core::{bytestream::ZReaderTrait, colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

pub const MAX_INPUT_BYTES: usize = 1024 * 1024;
pub const MAX_WIDTH: usize = 640;
pub const MAX_HEIGHT: usize = 360;
pub const MAX_PIXELS: usize = 640 * 360;
pub const MAX_STRIDE: usize = MAX_WIDTH * 4;
pub const MAX_OUTPUT_BYTES: usize = MAX_PIXELS * 4;

/// Upper bound on transient decoder allocations for one frame: component
/// vectors, MCU coefficient stripes, upsampling rows, Huffman tables and
/// metadata segments that zune-jpeg copies. The supported path is checked
/// against this bound before the decoder is constructed.
pub const MAX_HEAP_SCRATCH_BYTES: usize = 128 * 1024;

/// Decoder struct, component vector, tables and allocator overhead.
const DECODER_FIXED_OVERHEAD: usize = 4 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JpegFrameError {
    InputLimit,
    InvalidHeader,
    Truncated,
    Unsupported,
    MissingTables,
    InvalidDimensions,
    OutputLimit,
    ScratchLimit,
    Overflow,
    OutputTooSmall,
    Decode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BgraLayout {
    width: usize,
    height: usize,
    stride: usize,
    bytes: usize,
}

impl BgraLayout {
    pub fn checked(width: usize, height: usize) -> Result<Self, JpegFrameError> {
        if width == 0 || height == 0 {
            return Err(JpegFrameError::InvalidDimensions);
        }
        let pixels = width.checked_mul(height).ok_or(JpegFrameError::Overflow)?;
        let stride = width.checked_mul(4).ok_or(JpegFrameError::Overflow)?;
        let bytes = stride.checked_mul(height).ok_or(JpegFrameError::Overflow)?;
        if width > MAX_WIDTH || height > MAX_HEIGHT {
            return Err(JpegFrameError::InvalidDimensions);
        }
        if pixels > MAX_PIXELS || stride > MAX_STRIDE || bytes > MAX_OUTPUT_BYTES {
            return Err(JpegFrameError::OutputLimit);
        }
        Ok(Self {
            width,
            height,
            stride,
            bytes,
        })
    }

    pub const fn width(self) -> usize {
        self.width
    }
    pub const fn height(self) -> usize {
        self.height
    }
    pub const fn stride(self) -> usize {
        self.stride
    }
    pub const fn bytes(self) -> usize {
        self.bytes
    }
}

/// Borrows one packet. Inspection validates its envelope without allocating.
pub struct JpegFrame<'a> {
    entropy_input: &'a [u8],
    layout: BgraLayout,
    components: usize,
}

impl<'a> JpegFrame<'a> {
    pub fn inspect(bytes: &'a [u8]) -> Result<Self, JpegFrameError> {
        use JpegFrameError::*;
        if bytes.len() > MAX_INPUT_BYTES {
            return Err(InputLimit);
        }
        let mut rest = bytes.strip_prefix(&[0xff, 0xd8]).ok_or(InvalidHeader)?;
        let mut frame = None;
        let mut tables = [0u8; 2];
        let mut quantization = 0u8;
        let mut metadata = 0usize;
        loop {
            let marker = take_marker(&mut rest)?;
            let [high, low, ..] = rest else {
                return Err(Truncated);
            };
            let length = usize::from(u16::from_be_bytes([*high, *low]));
            if length < 2 {
                return Err(InvalidHeader);
            }
            let segment = rest.get(2..length).ok_or(Truncated)?;
            rest = &rest[length..];
            match marker {
                0xc0 => {
                    if frame.is_some() {
                        return Err(InvalidHeader);
                    }
                    let [precision, h_hi, h_lo, w_hi, w_lo, count, descriptors @ ..] = segment
                    else {
                        return Err(InvalidHeader);
                    };
                    let layout = BgraLayout::checked(
                        u16::from_be_bytes([*w_hi, *w_lo]).into(),
                        u16::from_be_bytes([*h_hi, *h_lo]).into(),
                    )?;
                    let count = usize::from(*count);
                    if *precision != 8 || !matches!(count, 1 | 3) {
                        return Err(Unsupported);
                    }
                    if descriptors.len() != 3 * count {
                        return Err(InvalidHeader);
                    }
                    let mut required_quant = 0;
                    for (index, desc) in descriptors.chunks_exact(3).enumerate() {
                        if desc[2] > 3
                            || descriptors[..index * 3]
                                .chunks_exact(3)
                                .any(|prev| prev[0] == desc[0])
                        {
                            return Err(InvalidHeader);
                        }
                        if (index == 0 && count == 3 && !matches!(desc[1], 0x11 | 0x21 | 0x22))
                            || ((index != 0 || count == 1) && desc[1] != 0x11)
                        {
                            return Err(Unsupported);
                        }
                        if count == 3 && desc[0] != (index + 1) as u8 {
                            return Err(Unsupported);
                        }
                        required_quant |= 1 << desc[2];
                    }
                    frame = Some((layout, descriptors, required_quant));
                }
                0xc4 => inspect_huffman(segment, &mut tables)?,
                0xdb => {
                    if segment.is_empty() || segment.len() % 65 != 0 {
                        return Err(Unsupported);
                    }
                    for table in segment.chunks_exact(65) {
                        if table[0] > 3 || table[1..].contains(&0) {
                            return Err(Unsupported);
                        }
                        quantization |= 1 << table[0];
                    }
                }
                0xda => {
                    let (layout, descriptors, required_quant) = frame.ok_or(InvalidHeader)?;
                    let components = descriptors.len() / 3;
                    if segment.len() != 4 + 2 * components
                        || usize::from(segment[0]) != components
                        || segment[1 + 2 * components..] != [0, 63, 0]
                    {
                        return Err(Unsupported);
                    }
                    if quantization & required_quant != required_quant {
                        return Err(MissingTables);
                    }
                    for (descriptor, selector) in descriptors
                        .chunks_exact(3)
                        .zip(segment[1..].chunks_exact(2))
                    {
                        let dc = selector[1] >> 4;
                        let ac = selector[1] & 15;
                        if selector[0] != descriptor[0] || dc > 3 || ac > 3 {
                            return Err(Unsupported);
                        }
                        if tables[0] & (1 << dc) == 0 || tables[1] & (1 << ac) == 0 {
                            return Err(MissingTables);
                        }
                    }
                    let scan_bytes = inspect_scan(rest)?;
                    let scratch = scratch_bound(layout, descriptors, metadata).ok_or(Overflow)?;
                    if scratch > MAX_HEAP_SCRATCH_BYTES {
                        return Err(ScratchLimit);
                    }
                    let entropy_end = bytes.len() - rest.len() + scan_bytes;
                    return Ok(Self {
                        entropy_input: &bytes[..entropy_end],
                        layout,
                        components,
                    });
                }
                0xe0 | 0xe3..=0xec | 0xef | 0xfe => {}
                0xe1 if !segment.starts_with(b"Exif\0\0") => {}
                0xe1 => metadata = metadata.checked_add(segment.len()).ok_or(Overflow)?,
                0xe2 if !segment.starts_with(b"ICC_PROFILE\0") => {}
                0xe2 => metadata = metadata.checked_add(segment.len()).ok_or(Overflow)?,
                _ => return Err(Unsupported),
            }
        }
    }

    pub const fn layout(&self) -> BgraLayout {
        self.layout
    }

    /// Writes top-down, tightly packed BGRA8 with alpha 255. Any suffix of
    /// `output` is untouched. Bytes in the image region are unspecified on error.
    pub fn decode_into(&self, output: &mut [u8]) -> Result<(), JpegFrameError> {
        use JpegFrameError::*;
        let output = output
            .get_mut(..self.layout.bytes())
            .ok_or(OutputTooSmall)?;
        let mut decoder = JpegDecoder::new_with_options(
            EntropyInput(self.entropy_input),
            DecoderOptions::default()
                .set_max_width(MAX_WIDTH)
                .set_max_height(MAX_HEIGHT)
                .set_strict_mode(true)
                .set_use_unsafe(false)
                .jpeg_set_out_colorspace(ColorSpace::BGRA),
        );
        decoder.decode_headers().map_err(|_| Decode)?;
        let info = decoder.info().ok_or(Decode)?;
        let luma = self.components == 1;
        let pixels = self.layout.bytes() / 4;
        let expected = if luma { pixels } else { self.layout.bytes() };
        if usize::from(info.width) != self.layout.width()
            || usize::from(info.height) != self.layout.height()
            || usize::from(info.components) != self.components
            || decoder.output_buffer_size() != Some(expected)
            || decoder.get_output_colorspace()
                != Some(if luma {
                    ColorSpace::Luma
                } else {
                    ColorSpace::BGRA
                })
        {
            return Err(Decode);
        }
        decoder
            .decode_into(&mut output[..expected])
            .map_err(|_| Decode)?;
        if luma {
            for index in (0..pixels).rev() {
                let value = output[index];
                output[index * 4..][..4].copy_from_slice(&[value, value, value, 255]);
            }
        }
        Ok(())
    }
}

/// Mirrors the transient allocations zune-jpeg 0.4.21 makes for the
/// supported baseline path: `raw_coeff`, `row`, `row_up`,
/// `first_row_upsample_dest`, `upsample_dest` and `upsampler_scratch_space`.
fn scratch_bound(layout: BgraLayout, descriptors: &[u8], metadata: usize) -> Option<usize> {
    let mut h_max = 1usize;
    let mut v_max = 1usize;
    for descriptor in descriptors.chunks_exact(3) {
        h_max = h_max.max(usize::from(descriptor[1] >> 4));
        v_max = v_max.max(usize::from(descriptor[1] & 0x0f));
    }
    let mcu_width = h_max.checked_mul(8)?;
    let mcu_x = layout.width().checked_add(mcu_width - 1)? / mcu_width;
    let interleaved = h_max != 1 || v_max != 1;
    let mut total = DECODER_FIXED_OVERHEAD.checked_add(metadata)?;
    for descriptor in descriptors.chunks_exact(3) {
        let horizontal = usize::from(descriptor[1] >> 4);
        let vertical = usize::from(descriptor[1] & 0x0f);
        let stride = horizontal.checked_mul(mcu_x)?.checked_mul(8)?;
        // raw_coeff: stride * vertical * 8 i16 values.
        let coeffs = stride.checked_mul(vertical)?.checked_mul(8)?;
        total = total.checked_add(coeffs.checked_mul(2)?)?;
        if interleaved {
            let ratio = (h_max / horizontal).checked_mul(v_max / vertical)?;
            let row = stride.checked_mul(vertical)?.checked_mul(2)?;
            total = total.checked_add(row.checked_mul(2)?)?;
            let first = vertical.checked_mul(stride)?.checked_mul(ratio)?;
            total = total.checked_add(first.checked_mul(2)?)?;
            let dest = stride.checked_mul(ratio)?.checked_mul(8)?;
            total = total.checked_add(dest.checked_mul(2)?)?;
        }
    }
    if interleaved {
        let first_stride = usize::from(descriptors[1] >> 4)
            .checked_mul(mcu_x)?
            .checked_mul(8)?;
        total = total.checked_add(first_stride.checked_mul(2)?)?;
    }
    Some(total)
}

fn take_marker(rest: &mut &[u8]) -> Result<u8, JpegFrameError> {
    let mut cursor = rest
        .strip_prefix(&[0xff])
        .ok_or(JpegFrameError::InvalidHeader)?;
    while let Some(after) = cursor.strip_prefix(&[0xff]) {
        cursor = after;
    }
    let (&marker, after) = cursor.split_first().ok_or(JpegFrameError::Truncated)?;
    *rest = after;
    Ok(marker)
}

fn inspect_scan(mut scan: &[u8]) -> Result<usize, JpegFrameError> {
    use JpegFrameError::*;
    let length = scan.len();
    let mut has_data = false;
    while let Some((&byte, after)) = scan.split_first() {
        if byte != 0xff {
            has_data = true;
            scan = after;
            continue;
        }
        let marker_start = length - scan.len();
        match take_marker(&mut scan)? {
            0 if after.first() == Some(&0) => has_data = true,
            0xd9 if has_data && scan.is_empty() => return Ok(marker_start),
            0xd9 => return Err(InvalidHeader),
            _ => return Err(Unsupported),
        }
    }
    Err(Truncated)
}

/// Feed zune's lookahead stuffed one bits after the verified scan boundary.
/// Its ordinary EOI/EOF path supplies zeros, which can form valid Huffman
/// codes and extend a short scan with fabricated blocks. JPEG Huffman trees
/// have no all-ones code. This guard needs no packet copy or extra allocation.
struct EntropyInput<'a>(&'a [u8]);

impl ZReaderTrait for EntropyInput<'_> {
    fn get_byte(&self, index: usize) -> Option<&u8> {
        self.0.get(index).or_else(|| {
            (index < self.get_len()).then(|| {
                if (index - self.0.len()) & 1 == 0 {
                    &255
                } else {
                    &0
                }
            })
        })
    }

    fn get_slice(&self, range: Range<usize>) -> Option<&[u8]> {
        self.0.get(range)
    }

    fn get_len(&self) -> usize {
        self.0.len() + 32
    }
}

fn inspect_huffman(mut segment: &[u8], tables: &mut [u8; 2]) -> Result<(), JpegFrameError> {
    use JpegFrameError::*;
    if segment.is_empty() {
        return Err(InvalidHeader);
    }
    while !segment.is_empty() {
        let [tag, counts @ ..] = segment else {
            return Err(InvalidHeader);
        };
        let (counts, values) = counts.split_at_checked(16).ok_or(InvalidHeader)?;
        let count = counts.iter().map(|&size| usize::from(size)).sum::<usize>();
        let (values, rest) = values.split_at_checked(count).ok_or(InvalidHeader)?;
        let class = usize::from(tag >> 4);
        let id = tag & 15;
        if class > 1 || id > 3 || !(1..=256).contains(&count) {
            return Err(InvalidHeader);
        }
        if values.iter().any(|&value| {
            if class == 0 {
                value > 11
            } else {
                (value & 15) > 10 || ((value & 15) == 0 && !matches!(value, 0 | 0xf0))
            }
        }) {
            return Err(InvalidHeader);
        }
        tables[class] |= 1 << id;
        segment = rest;
    }
    Ok(())
}
