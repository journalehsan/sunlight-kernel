//! Codec-private decoder selection and Ogg Vorbis/WAV implementations.

use alloc::vec::Vec;

use crate::{
    error::{MediaError, MediaErrorKind},
    types::{AudioStreamInfo, MediaTime, PcmFormat},
};

pub const MAX_COMPRESSED_BYTES: usize = 8 * 1024 * 1024;

pub struct DecodeChunk {
    pub frames: usize,
    pub end_of_stream: bool,
}

pub trait AudioDecoder {
    fn stream_info(&self) -> AudioStreamInfo;
    fn decode(&mut self, output: &mut [i16]) -> Result<DecodeChunk, MediaError>;
    fn seek(&mut self, position: MediaTime) -> Result<MediaTime, MediaError>;
}

#[derive(Clone, Copy)]
struct WavLayout {
    data_offset: usize,
    data_len: usize,
    info: AudioStreamInfo,
}

#[cfg(target_os = "none")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WavDiagnostics {
    pub data_offset: usize,
    pub data_bytes: usize,
    pub total_frames: u64,
}

/// Random access source shared by the slice and native streaming WAV decoders.
/// Reads are bounded by the caller's buffer, independent of media duration.
pub trait WavSource {
    fn len(&self) -> usize;
    fn read_at(&mut self, offset: usize, output: &mut [u8]) -> Result<(), MediaError>;
}

impl WavSource for &[u8] {
    fn len(&self) -> usize {
        <[u8]>::len(self)
    }
    fn read_at(&mut self, offset: usize, output: &mut [u8]) -> Result<(), MediaError> {
        let end = offset
            .checked_add(output.len())
            .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 32))?;
        let bytes = self
            .get(offset..end)
            .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 32))?;
        output.copy_from_slice(bytes);
        Ok(())
    }
}

pub type WavPcmDecoder<'a> = WavDecoder<&'a [u8]>;

pub struct WavDecoder<S: WavSource> {
    source: S,
    layout: WavLayout,
    frame_position: u64,
}

impl<S: WavSource> WavDecoder<S> {
    pub fn open(mut source: S) -> Result<Self, MediaError> {
        let layout = probe_wav_reader(&mut source)?;
        Ok(Self {
            source,
            layout,
            frame_position: 0,
        })
    }
    #[cfg(target_os = "none")]
    pub(crate) fn diagnostics(&self) -> WavDiagnostics {
        WavDiagnostics {
            data_offset: self.layout.data_offset,
            data_bytes: self.layout.data_len,
            total_frames: (self.layout.data_len / (self.layout.info.channels as usize * 2)) as u64,
        }
    }
}

impl<S: WavSource> AudioDecoder for WavDecoder<S> {
    fn stream_info(&self) -> AudioStreamInfo {
        self.layout.info
    }
    fn decode(&mut self, output: &mut [i16]) -> Result<DecodeChunk, MediaError> {
        let channels = self.layout.info.channels as usize;
        if output.len() < channels {
            return Err(MediaError::new(MediaErrorKind::Decode, 2));
        }
        let remaining = self.layout.data_len / (channels * 2) - self.frame_position as usize;
        let frames = remaining.min(output.len() / channels);
        let mut scratch = [0u8; 4096];
        let start = self.layout.data_offset + self.frame_position as usize * channels * 2;
        for (index, samples) in output[..frames * channels].chunks_mut(2048).enumerate() {
            let bytes = &mut scratch[..samples.len() * 2];
            self.source.read_at(start + index * 4096, bytes)?;
            for (sample, bytes) in samples.iter_mut().zip(bytes.chunks_exact(2)) {
                *sample = i16::from_le_bytes([bytes[0], bytes[1]]);
            }
        }
        self.frame_position += frames as u64;
        Ok(DecodeChunk {
            frames,
            end_of_stream: self.frame_position as usize >= self.layout.data_len / (channels * 2),
        })
    }
    fn seek(&mut self, position: MediaTime) -> Result<MediaTime, MediaError> {
        let target = position
            .frames_at(self.layout.info.sample_rate_hz)
            .min((self.layout.data_len / (self.layout.info.channels as usize * 2)) as u64);
        self.frame_position = target;
        Ok(MediaTime::from_frames(
            target,
            self.layout.info.sample_rate_hz,
        ))
    }
}

#[cfg(target_os = "none")]
pub(crate) struct NativeWavSource {
    fd: sunlight_libc::Fd,
    size: usize,
    read_count: u64,
    read_max_ms: u64,
}

#[cfg(target_os = "none")]
impl WavDecoder<NativeWavSource> {
    pub(crate) fn native_read_trace(&self) -> (u64, u64) {
        (self.source.read_count, self.source.read_max_ms)
    }
}

#[cfg(target_os = "none")]
impl NativeWavSource {
    pub(crate) fn open(path: &[u8]) -> Result<Self, MediaError> {
        let fd =
            sunlight_libc::open(path).map_err(|_| MediaError::new(MediaErrorKind::FileOpen, 3))?;
        let size = match sunlight_libc::lseek(fd, 0, sunlight_libc::SEEK_END) {
            Ok(n) if n <= u32::MAX as u64 + 8 => n as usize,
            _ => {
                let _ = sunlight_libc::close(fd);
                return Err(MediaError::new(MediaErrorKind::FileRead, 1));
            }
        };
        Ok(Self {
            fd,
            size,
            read_count: 0,
            read_max_ms: 0,
        })
    }
}

#[cfg(target_os = "none")]
impl WavSource for NativeWavSource {
    fn len(&self) -> usize {
        self.size
    }
    fn read_at(&mut self, offset: usize, output: &mut [u8]) -> Result<(), MediaError> {
        if offset
            .checked_add(output.len())
            .is_none_or(|end| end > self.size)
        {
            return Err(MediaError::new(MediaErrorKind::FileRead, 4));
        }
        let started = if crate::player::NATIVE_AUDIO_TRACE {
            sunlight_ipc::monotonic_millis()
        } else {
            0
        };
        sunlight_libc::lseek(self.fd, offset as i64, sunlight_libc::SEEK_SET)
            .map_err(|_| MediaError::new(MediaErrorKind::FileRead, 2))?;
        let mut position = 0;
        while position < output.len() {
            let count = sunlight_libc::read(self.fd, &mut output[position..])
                .map_err(|_| MediaError::new(MediaErrorKind::FileRead, 3))?;
            if count == 0 {
                return Err(MediaError::new(MediaErrorKind::FileRead, 4));
            }
            position += count;
        }
        if crate::player::NATIVE_AUDIO_TRACE {
            self.read_count += 1;
            self.read_max_ms = self
                .read_max_ms
                .max(sunlight_ipc::monotonic_millis().saturating_sub(started));
        }
        Ok(())
    }
}

#[cfg(target_os = "none")]
impl Drop for NativeWavSource {
    fn drop(&mut self) {
        let _ = sunlight_libc::close(self.fd);
    }
}

pub fn probe(source: &[u8]) -> Result<AudioStreamInfo, MediaError> {
    if source.get(..4) == Some(b"RIFF") {
        return Ok(probe_wav(source)?.info);
    }
    if source.get(..4) == Some(b"OggS") {
        let decoder = VorbisDecoder::open(source)?;
        return Ok(decoder.stream_info());
    }
    if crate::mp3::is_mp3(source) {
        return Ok(crate::mp3::Mp3Decoder::open(source)?.stream_info());
    }
    Err(MediaError::new(MediaErrorKind::UnsupportedContainer, 10))
}

pub enum ProbeDecoder<'a> {
    Mp3(crate::mp3::Mp3Decoder<'a>),
    Vorbis(VorbisDecoder<'a>),
    Wav(WavPcmDecoder<'a>),
}

impl<'a> ProbeDecoder<'a> {
    pub fn open(source: &'a [u8]) -> Result<Self, MediaError> {
        if source.get(..4) == Some(b"RIFF") {
            return Ok(Self::Wav(WavPcmDecoder::open(source)?));
        }
        if crate::mp3::is_mp3(source) {
            return Ok(Self::Mp3(crate::mp3::Mp3Decoder::open(source)?));
        }
        Ok(Self::Vorbis(VorbisDecoder::open(source)?))
    }

    #[cfg(target_os = "none")]
    pub(crate) fn wav_diagnostics(&self) -> Option<WavDiagnostics> {
        match self {
            Self::Mp3(_) => None,
            Self::Wav(decoder) => {
                let frame_bytes = decoder.layout.info.channels as usize * 2;
                Some(WavDiagnostics {
                    data_offset: decoder.layout.data_offset,
                    data_bytes: decoder.layout.data_len,
                    total_frames: (decoder.layout.data_len / frame_bytes) as u64,
                })
            }
            Self::Vorbis(_) => None,
        }
    }
}

impl AudioDecoder for ProbeDecoder<'_> {
    fn stream_info(&self) -> AudioStreamInfo {
        match self {
            Self::Mp3(decoder) => decoder.stream_info(),
            Self::Vorbis(decoder) => decoder.stream_info(),
            Self::Wav(decoder) => decoder.stream_info(),
        }
    }

    fn decode(&mut self, output: &mut [i16]) -> Result<DecodeChunk, MediaError> {
        match self {
            Self::Mp3(decoder) => decoder.decode(output),
            Self::Vorbis(decoder) => decoder.decode(output),
            Self::Wav(decoder) => decoder.decode(output),
        }
    }

    fn seek(&mut self, position: MediaTime) -> Result<MediaTime, MediaError> {
        match self {
            Self::Mp3(decoder) => decoder.seek(position),
            Self::Vorbis(decoder) => decoder.seek(position),
            Self::Wav(decoder) => decoder.seek(position),
        }
    }
}

fn probe_wav(mut source: &[u8]) -> Result<WavLayout, MediaError> {
    probe_wav_reader(&mut source)
}

fn probe_wav_reader(source: &mut impl WavSource) -> Result<WavLayout, MediaError> {
    if source.len() < 12 {
        return Err(MediaError::new(MediaErrorKind::MalformedMedia, 10));
    }
    let mut root = [0u8; 12];
    source.read_at(0, &mut root)?;
    if &root[..4] != b"RIFF" || &root[8..12] != b"WAVE" {
        return Err(MediaError::new(MediaErrorKind::UnsupportedContainer, 11));
    }
    let riff_size = u32::from_le_bytes(root[4..8].try_into().unwrap()) as usize;
    let riff_end = 8usize
        .checked_add(riff_size)
        .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 12))?;
    if riff_end > source.len() || riff_end < 12 {
        return Err(MediaError::new(MediaErrorKind::MalformedMedia, 13));
    }
    let mut cursor = 12usize;
    let mut format = None;
    let mut data = None;
    while cursor < riff_end {
        let header_end = cursor
            .checked_add(8)
            .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 14))?;
        if header_end > riff_end {
            return Err(MediaError::new(MediaErrorKind::MalformedMedia, 15));
        }
        let mut header = [0u8; 8];
        source.read_at(cursor, &mut header)?;
        let len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let payload_end = header_end
            .checked_add(len)
            .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 16))?;
        let padded_end = payload_end
            .checked_add(len & 1)
            .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 17))?;
        if payload_end > riff_end || padded_end > riff_end {
            return Err(MediaError::new(MediaErrorKind::MalformedMedia, 18));
        }
        match &header[..4] {
            b"fmt " => {
                let mut format_bytes = [0u8; 40];
                let payload = &mut format_bytes[..len.min(40)];
                source.read_at(header_end, payload)?;
                if payload.len() < 16 || format.is_some() {
                    return Err(MediaError::new(MediaErrorKind::MalformedMedia, 19));
                }
                let encoding = u16::from_le_bytes(payload[0..2].try_into().unwrap());
                let channels = u16::from_le_bytes(payload[2..4].try_into().unwrap());
                let rate = u32::from_le_bytes(payload[4..8].try_into().unwrap());
                let byte_rate = u32::from_le_bytes(payload[8..12].try_into().unwrap());
                let block_align = u16::from_le_bytes(payload[12..14].try_into().unwrap());
                let bits = u16::from_le_bytes(payload[14..16].try_into().unwrap());
                let extensible_pcm = if encoding == 0xfffe {
                    const PCM_SUBFORMAT_GUID: &[u8; 16] =
                        b"\x01\x00\x00\x00\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71";
                    if payload.len() < 40 {
                        return Err(MediaError::new(MediaErrorKind::MalformedMedia, 19));
                    }
                    let extension_len =
                        u16::from_le_bytes(payload[16..18].try_into().unwrap()) as usize;
                    if extension_len < 22 || extension_len > len - 18 {
                        return Err(MediaError::new(MediaErrorKind::MalformedMedia, 19));
                    }
                    let mask = u32::from_le_bytes(payload[20..24].try_into().unwrap());
                    // Only unspecified, front-center mono, or front L/R stereo.
                    (mask == 0 || (channels == 1 && mask == 4) || (channels == 2 && mask == 3))
                        && u16::from_le_bytes(payload[18..20].try_into().unwrap()) == bits
                        && payload.get(24..40) == Some(PCM_SUBFORMAT_GUID)
                } else {
                    false
                };
                if (encoding != 1 && !extensible_pcm)
                    || !matches!(channels, 1 | 2)
                    || rate == 0
                    || bits != 16
                {
                    return Err(MediaError::new(MediaErrorKind::UnsupportedSampleFormat, 20));
                }
                let expected_block_align = channels
                    .checked_mul(bits / 8)
                    .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 21))?;
                let expected_byte_rate = rate
                    .checked_mul(expected_block_align as u32)
                    .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 21))?;
                if block_align != expected_block_align || byte_rate != expected_byte_rate {
                    return Err(MediaError::new(MediaErrorKind::MalformedMedia, 21));
                }
                format = Some((channels as u8, rate, block_align as usize));
            }
            b"data" => {
                if data.is_some() {
                    return Err(MediaError::new(MediaErrorKind::MalformedMedia, 23));
                }
                data = Some((header_end, len));
            }
            _ => {}
        }
        cursor = padded_end;
    }
    let (channels, rate, frame_bytes) =
        format.ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 22))?;
    let (data_offset, data_len) =
        data.ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 23))?;
    if data_len == 0 || data_len % frame_bytes != 0 {
        return Err(MediaError::new(MediaErrorKind::MalformedMedia, 24));
    }
    let frames = (data_len / frame_bytes) as u64;
    Ok(WavLayout {
        data_offset,
        data_len,
        info: AudioStreamInfo {
            sample_rate_hz: rate,
            channels,
            sample_format: PcmFormat::Signed16LeInterleaved,
            duration: Some(MediaTime::from_frames(frames, rate)),
            seekable: true,
        },
    })
}

pub struct VorbisDecoder<'a> {
    source: &'a [u8],
    reader: lewton::inside_ogg::OggStreamReader<'a>,
    info: AudioStreamInfo,
    pending: Vec<i16>,
    pending_offset: usize,
    frame_position: u64,
}

impl<'a> VorbisDecoder<'a> {
    pub fn open(source: &'a [u8]) -> Result<Self, MediaError> {
        validate_ogg_vorbis(source)?;
        let frames = single_ogg_stream_frames(source)?;
        let reader = lewton::inside_ogg::OggStreamReader::new(source)
            .map_err(|_| MediaError::new(MediaErrorKind::MalformedMedia, 1))?;
        let rate = reader.ident_hdr.audio_sample_rate;
        let channels = reader.ident_hdr.audio_channels;
        let duration = Some(MediaTime::from_frames(frames, rate));
        let info = AudioStreamInfo {
            sample_rate_hz: rate,
            channels,
            sample_format: PcmFormat::Signed16LeInterleaved,
            duration,
            seekable: duration.is_some(),
        };
        Ok(Self {
            source,
            reader,
            info,
            pending: Vec::new(),
            pending_offset: 0,
            frame_position: 0,
        })
    }

    fn reset(&mut self) -> Result<(), MediaError> {
        self.reader = lewton::inside_ogg::OggStreamReader::new(self.source)
            .map_err(|_| MediaError::new(MediaErrorKind::Seek, 1))?;
        self.pending.clear();
        self.pending_offset = 0;
        self.frame_position = 0;
        Ok(())
    }
}

impl AudioDecoder for VorbisDecoder<'_> {
    fn stream_info(&self) -> AudioStreamInfo {
        self.info
    }

    fn decode(&mut self, output: &mut [i16]) -> Result<DecodeChunk, MediaError> {
        let channels = self.info.channels as usize;
        if channels == 0 || output.len() < channels {
            return Err(MediaError::new(MediaErrorKind::Decode, 2));
        }
        let capacity = output.len() - output.len() % channels;
        let mut written = 0usize;
        let mut eos = false;
        while written < capacity {
            if self.pending_offset < self.pending.len() {
                let count = (capacity - written).min(self.pending.len() - self.pending_offset);
                output[written..written + count].copy_from_slice(
                    &self.pending[self.pending_offset..self.pending_offset + count],
                );
                self.pending_offset += count;
                written += count;
                continue;
            }
            self.pending.clear();
            self.pending_offset = 0;
            match self
                .reader
                .read_dec_packet_itl()
                .map_err(|_| MediaError::new(MediaErrorKind::Decode, 3))?
            {
                Some(packet) => self.pending = packet,
                None => {
                    eos = true;
                    break;
                }
            }
        }
        let frames = written / channels;
        self.frame_position = self.frame_position.saturating_add(frames as u64);
        Ok(DecodeChunk {
            frames,
            end_of_stream: eos,
        })
    }

    fn seek(&mut self, position: MediaTime) -> Result<MediaTime, MediaError> {
        let bounded = self
            .info
            .duration
            .map(|duration| position.min(duration))
            .unwrap_or(position);
        let target = bounded.frames_at(self.info.sample_rate_hz);
        self.reset()?;
        let channels = self.info.channels as usize;
        let mut scratch = [0i16; 4096];
        while self.frame_position < target {
            let remaining = (target - self.frame_position) as usize;
            let samples = remaining
                .saturating_mul(channels)
                .min(scratch.len() - scratch.len() % channels);
            let decoded = self.decode(&mut scratch[..samples])?;
            if decoded.frames == 0 || decoded.end_of_stream {
                break;
            }
        }
        Ok(MediaTime::from_frames(
            self.frame_position,
            self.info.sample_rate_hz,
        ))
    }
}

fn validate_ogg_vorbis(source: &[u8]) -> Result<(), MediaError> {
    if source.len() < 35 || source.get(..4) != Some(b"OggS") {
        return Err(MediaError::new(MediaErrorKind::UnsupportedContainer, 1));
    }
    let segments = source[26] as usize;
    let header_end = 27usize
        .checked_add(segments)
        .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 4))?;
    if header_end > source.len() {
        return Err(MediaError::new(MediaErrorKind::MalformedMedia, 5));
    }
    let first_packet = source[27..header_end]
        .iter()
        .try_fold(0usize, |sum, value| sum.checked_add(*value as usize))
        .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 6))?;
    let packet_end = header_end
        .checked_add(first_packet)
        .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 7))?;
    let packet = source
        .get(header_end..packet_end)
        .ok_or_else(|| MediaError::new(MediaErrorKind::MalformedMedia, 8))?;
    if packet.get(..7) != Some(b"\x01vorbis") {
        return Err(MediaError::new(MediaErrorKind::UnsupportedCodec, 1));
    }
    Ok(())
}

// The player has one immutable channel/rate contract per source. Lewton can
// follow chained logical streams, but their format and granule clock can
// change. Reject chained/multiplexed input before any PCM reaches the sink.
fn single_ogg_stream_frames(source: &[u8]) -> Result<u64, MediaError> {
    let malformed = || MediaError::new(MediaErrorKind::MalformedMedia, 9);
    let mut offset = 0usize;
    let mut serial = None;
    let mut sequence = 0u32;
    while offset < source.len() {
        let header_end = offset.checked_add(27).ok_or_else(malformed)?;
        let header = source.get(offset..header_end).ok_or_else(malformed)?;
        if &header[..4] != b"OggS" || header[4] != 0 || header[5] & !7 != 0 {
            return Err(malformed());
        }
        let page_serial = u32::from_le_bytes(header[14..18].try_into().unwrap());
        if serial.is_some_and(|serial| serial != page_serial) || (offset != 0 && header[5] & 2 != 0)
        {
            return Err(MediaError::new(MediaErrorKind::UnsupportedContainer, 2));
        }
        if (offset == 0 && header[5] & 3 != 2)
            || u32::from_le_bytes(header[18..22].try_into().unwrap()) != sequence
        {
            return Err(malformed());
        }
        serial = Some(page_serial);
        sequence = sequence.wrapping_add(1);
        let segments = header[26] as usize;
        let table_end = header_end.checked_add(segments).ok_or_else(malformed)?;
        let body = source.get(header_end..table_end).ok_or_else(malformed)?;
        let body_len = body
            .iter()
            .try_fold(0usize, |sum, value| sum.checked_add(*value as usize))
            .ok_or_else(malformed)?;
        let page_end = table_end.checked_add(body_len).ok_or_else(malformed)?;
        if page_end > source.len() {
            return Err(malformed());
        }
        if header[5] & 4 != 0 {
            if page_end != source.len() {
                return Err(MediaError::new(MediaErrorKind::UnsupportedContainer, 2));
            }
            let frames = u64::from_le_bytes(header[6..14].try_into().unwrap());
            if frames == u64::MAX {
                return Err(malformed());
            }
            return Ok(frames);
        }
        offset = page_end;
    }
    Err(malformed())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_wav_decodes_and_seeks_without_reading_the_whole_source() {
        use alloc::rc::Rc;
        use core::cell::Cell;
        struct SparseWav {
            header: [u8; 44],
            size: usize,
            largest: Rc<Cell<usize>>,
            reads: Rc<Cell<usize>>,
        }
        impl WavSource for SparseWav {
            fn len(&self) -> usize {
                self.size
            }
            fn read_at(&mut self, offset: usize, dst: &mut [u8]) -> Result<(), MediaError> {
                assert!(offset + dst.len() <= self.size);
                self.largest.set(self.largest.get().max(dst.len()));
                self.reads.set(self.reads.get() + dst.len());
                for (i, b) in dst.iter_mut().enumerate() {
                    *b = if offset + i < 44 {
                        self.header[offset + i]
                    } else {
                        if (offset + i - 44) % 2 == 0 {
                            42
                        } else {
                            0
                        }
                    };
                }
                Ok(())
            }
        }
        let data = 180u32 * 48000 * 4;
        let mut h = [0u8; 44];
        h[..4].copy_from_slice(b"RIFF");
        h[4..8].copy_from_slice(&(data + 36).to_le_bytes());
        h[8..16].copy_from_slice(b"WAVEfmt ");
        h[16..20].copy_from_slice(&16u32.to_le_bytes());
        h[20..22].copy_from_slice(&1u16.to_le_bytes());
        h[22..24].copy_from_slice(&2u16.to_le_bytes());
        h[24..28].copy_from_slice(&48000u32.to_le_bytes());
        h[28..32].copy_from_slice(&192000u32.to_le_bytes());
        h[32..34].copy_from_slice(&4u16.to_le_bytes());
        h[34..36].copy_from_slice(&16u16.to_le_bytes());
        h[36..40].copy_from_slice(b"data");
        h[40..44].copy_from_slice(&data.to_le_bytes());
        let largest = Rc::new(Cell::new(0));
        let reads = Rc::new(Cell::new(0));
        let mut decoder = WavDecoder::open(SparseWav {
            header: h,
            size: data as usize + 44,
            largest: largest.clone(),
            reads: reads.clone(),
        })
        .unwrap();
        assert_eq!(decoder.stream_info().duration.unwrap().as_millis(), 180000);
        assert!(reads.get() < 100);
        let mut output = [0i16; 2048];
        assert_eq!(decoder.decode(&mut output).unwrap().frames, 1024);
        assert!(output.iter().all(|s| *s == 42));
        decoder.seek(MediaTime::from_millis(179990)).unwrap();
        let end = decoder.decode(&mut output).unwrap();
        assert_eq!(end.frames, 480);
        assert!(end.end_of_stream);
        assert_eq!(largest.get(), 4096);
        assert!(reads.get() < 8192);
    }

    static TEST_OGG: &[u8] = include_bytes!("../../assets/sounds/melody-mina-test-48k-stereo.ogg");
    static TEST_WAV: &[u8] =
        include_bytes!("../../assets/sounds/melody-mina-sample-48k-stereo.wav");

    fn wav_with_format(format: &[u8], pcm: &[u8]) -> Vec<u8> {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        wav.extend_from_slice(&(format.len() as u32).to_le_bytes());
        wav.extend_from_slice(format);
        if format.len() & 1 != 0 {
            wav.push(0);
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        wav.extend_from_slice(pcm);
        if pcm.len() & 1 != 0 {
            wav.push(0);
        }
        let riff_size = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&riff_size.to_le_bytes());
        wav
    }

    fn pcm_format(rate: u32) -> [u8; 16] {
        let mut format = [0u8; 16];
        format[0..2].copy_from_slice(&1u16.to_le_bytes());
        format[2..4].copy_from_slice(&2u16.to_le_bytes());
        format[4..8].copy_from_slice(&rate.to_le_bytes());
        format[8..12].copy_from_slice(&rate.saturating_mul(4).to_le_bytes());
        format[12..14].copy_from_slice(&4u16.to_le_bytes());
        format[14..16].copy_from_slice(&16u16.to_le_bytes());
        format
    }

    #[test]
    fn rejects_non_ogg_and_non_vorbis_without_panicking() {
        let error = match VorbisDecoder::open(b"not ogg") {
            Ok(_) => panic!("non-Ogg input was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.kind, MediaErrorKind::UnsupportedContainer);
        let mut ogg = [0u8; 35];
        ogg[..4].copy_from_slice(b"OggS");
        ogg[26] = 1;
        ogg[27] = 7;
        ogg[28..35].copy_from_slice(b"\x01theora");
        let error = match VorbisDecoder::open(&ogg) {
            Ok(_) => panic!("non-Vorbis Ogg input was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.kind, MediaErrorKind::UnsupportedCodec);
    }

    #[test]
    fn decodes_known_48k_stereo_fixture_to_eof() {
        let mut decoder = VorbisDecoder::open(TEST_OGG).unwrap();
        let info = decoder.stream_info();
        assert_eq!(info.sample_rate_hz, 48_000);
        assert_eq!(info.channels, 2);
        assert_eq!(info.duration.unwrap().as_millis(), 2_000);
        let mut pcm = [0i16; 2048];
        let mut frames = 0usize;
        loop {
            let chunk = decoder.decode(&mut pcm).unwrap();
            frames += chunk.frames;
            if chunk.end_of_stream {
                break;
            }
        }
        assert_eq!(frames, 96_000);
    }

    #[test]
    fn seek_rebuilds_decoder_and_clamps_to_duration() {
        let mut decoder = VorbisDecoder::open(TEST_OGG).unwrap();
        let actual = decoder.seek(MediaTime::from_millis(1_500)).unwrap();
        assert_eq!(actual.as_millis(), 1_500);
        let end = decoder.seek(MediaTime::from_millis(9_000)).unwrap();
        assert_eq!(end.as_millis(), 2_000);
    }

    #[test]
    fn decodes_generated_wav_fixture() {
        let mut decoder = WavPcmDecoder::open(TEST_WAV).unwrap();
        let info = decoder.stream_info();
        assert_eq!(info.sample_rate_hz, 48_000);
        assert_eq!(info.channels, 2);
        assert_eq!(info.duration.unwrap().as_millis(), 6_000);
        let mut pcm = [0i16; 2048];
        let mut frames = 0usize;
        loop {
            let chunk = decoder.decode(&mut pcm).unwrap();
            frames += chunk.frames;
            if chunk.end_of_stream {
                break;
            }
        }
        assert_eq!(frames, 288_000);
    }

    #[test]
    fn stereo_pcm_is_little_endian_and_remains_frame_interleaved() {
        let pcm = [
            0x34, 0x12, 0xcc, 0xed, // L0=0x1234, R0=-0x1234
            0xff, 0x7f, 0x00, 0x80, // L1=i16::MAX, R1=i16::MIN
        ];
        let wav = wav_with_format(&pcm_format(48_000), &pcm);
        let mut decoder = WavPcmDecoder::open(&wav).unwrap();
        let mut samples = [0i16; 4];
        let decoded = decoder.decode(&mut samples).unwrap();
        assert_eq!(decoded.frames, 2);
        assert!(decoded.end_of_stream);
        assert_eq!(samples, [0x1234, -0x1234, i16::MAX, i16::MIN]);
    }

    #[test]
    fn three_second_seek_uses_frame_aligned_byte_offset() {
        let layout = probe_wav(TEST_WAV).unwrap();
        let mut decoder = WavPcmDecoder::open(TEST_WAV).unwrap();
        let actual = decoder.seek(MediaTime::from_millis(3_000)).unwrap();
        assert_eq!(actual.frames_at(48_000), 144_000);
        let byte_offset = layout.data_offset + 144_000 * 4;
        let expected_left =
            i16::from_le_bytes(TEST_WAV[byte_offset..byte_offset + 2].try_into().unwrap());
        let expected_right = i16::from_le_bytes(
            TEST_WAV[byte_offset + 2..byte_offset + 4]
                .try_into()
                .unwrap(),
        );
        let mut samples = [0i16; 2];
        assert_eq!(decoder.decode(&mut samples).unwrap().frames, 1);
        assert_eq!(samples, [expected_left, expected_right]);
    }

    #[test]
    fn wav_parser_skips_unknown_odd_padded_chunks() {
        let mut wav = TEST_WAV.to_vec();
        let insert = 12;
        let mut chunk = b"JUNK".to_vec();
        chunk.extend_from_slice(&3u32.to_le_bytes());
        chunk.extend_from_slice(b"abc");
        chunk.push(0);
        wav.splice(insert..insert, chunk);
        let riff_size = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&riff_size.to_le_bytes());
        assert!(WavPcmDecoder::open(&wav).is_ok());
    }

    #[test]
    fn wav_parser_rejects_truncation_and_unsupported_formats() {
        assert!(WavPcmDecoder::open(&TEST_WAV[..20]).is_err());
        let mut wav = TEST_WAV.to_vec();
        let fmt = wav.windows(4).position(|window| window == b"fmt ").unwrap() + 8;
        wav[fmt..fmt + 2].copy_from_slice(&3u16.to_le_bytes());
        let error = match WavPcmDecoder::open(&wav) {
            Ok(_) => panic!("unsupported PCM encoding was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.kind, MediaErrorKind::UnsupportedSampleFormat);
    }

    #[test]
    fn accepts_extensible_wav_only_when_subformat_is_pcm() {
        let mut format = [0u8; 40];
        format[..16].copy_from_slice(&pcm_format(48_000));
        format[0..2].copy_from_slice(&0xfffeu16.to_le_bytes());
        format[16..18].copy_from_slice(&22u16.to_le_bytes());
        format[18..20].copy_from_slice(&16u16.to_le_bytes());
        format[20..24].copy_from_slice(&3u32.to_le_bytes());
        format[24..40]
            .copy_from_slice(b"\x01\x00\x00\x00\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71");
        let pcm = [1, 0, 2, 0];
        assert!(WavPcmDecoder::open(&wav_with_format(&format, &pcm)).is_ok());

        format[16..18].copy_from_slice(&23u16.to_le_bytes());
        assert_eq!(
            probe(&wav_with_format(&format, &pcm)).unwrap_err().kind,
            MediaErrorKind::MalformedMedia
        );
        format[16..18].copy_from_slice(&22u16.to_le_bytes());
        format[20..24].copy_from_slice(&0x30u32.to_le_bytes());
        assert_eq!(
            probe(&wav_with_format(&format, &pcm)).unwrap_err().kind,
            MediaErrorKind::UnsupportedSampleFormat
        );
        format[20..24].copy_from_slice(&3u32.to_le_bytes());

        format[24] = 3;
        let error = match WavPcmDecoder::open(&wav_with_format(&format, &pcm)) {
            Ok(_) => panic!("non-PCM extensible WAV was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.kind, MediaErrorKind::UnsupportedSampleFormat);
    }

    #[test]
    fn rejects_inconsistent_pcm_byte_rate() {
        let mut format = pcm_format(48_000);
        format[8..12].copy_from_slice(&176_400u32.to_le_bytes());
        let error = match WavPcmDecoder::open(&wav_with_format(&format, &[0; 4])) {
            Ok(_) => panic!("inconsistent byte rate was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.kind, MediaErrorKind::MalformedMedia);
    }

    #[test]
    fn container_detection_uses_bytes_and_rejects_unsupported_codecs() {
        assert!(matches!(
            ProbeDecoder::open(TEST_WAV),
            Ok(ProbeDecoder::Wav(_))
        ));
        assert!(matches!(
            ProbeDecoder::open(TEST_OGG),
            Ok(ProbeDecoder::Vorbis(_))
        ));
        for bytes in [b"ID3".as_slice(), b"fLaC", b"RIFF\0\0\0\0AVI "] {
            assert!(ProbeDecoder::open(bytes).is_err());
        }
        let mut opus = TEST_OGG.to_vec();
        let packet = 27 + opus[26] as usize;
        opus[packet..packet + 8].copy_from_slice(b"OpusHead");
        assert_eq!(
            probe(&opus).unwrap_err().kind,
            MediaErrorKind::UnsupportedCodec
        );
    }

    #[test]
    fn rejects_chained_and_truncated_ogg_before_playback() {
        let mut chained = TEST_OGG.to_vec();
        chained.extend_from_slice(TEST_OGG);
        assert_eq!(
            probe(&chained).unwrap_err().kind,
            MediaErrorKind::UnsupportedContainer
        );
        assert_eq!(
            probe(&TEST_OGG[..TEST_OGG.len() - 1]).unwrap_err().kind,
            MediaErrorKind::MalformedMedia
        );
        // A complete header page alone is not a complete local audio file.
        let first_page_end = 27
            + TEST_OGG[26] as usize
            + TEST_OGG[27..27 + TEST_OGG[26] as usize]
                .iter()
                .map(|v| *v as usize)
                .sum::<usize>();
        assert!(single_ogg_stream_frames(&TEST_OGG[..first_page_end]).is_err());
    }

    #[test]
    fn rejects_multiplexed_or_out_of_sequence_ogg_pages() {
        let second = 27
            + TEST_OGG[26] as usize
            + TEST_OGG[27..27 + TEST_OGG[26] as usize]
                .iter()
                .map(|v| *v as usize)
                .sum::<usize>();
        let mut bytes = TEST_OGG.to_vec();
        bytes[second + 14] ^= 1;
        assert_eq!(
            single_ogg_stream_frames(&bytes).unwrap_err().kind,
            MediaErrorKind::UnsupportedContainer
        );
        let mut bytes = TEST_OGG.to_vec();
        bytes[second + 18] ^= 1;
        assert_eq!(
            single_ogg_stream_frames(&bytes).unwrap_err().kind,
            MediaErrorKind::MalformedMedia
        );
    }

    #[test]
    fn rejects_ambiguous_wav_chunks_and_short_decode_buffers() {
        let mut wav = wav_with_format(&pcm_format(48_000), &[1, 0, 2, 0]);
        let mut decoder = WavPcmDecoder::open(&wav).unwrap();
        assert_eq!(
            decoder.decode(&mut [0i16; 1]).err().unwrap().kind,
            MediaErrorKind::Decode
        );
        wav.extend_from_slice(b"data\x04\0\0\0\x03\0\x04\0");
        let len = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&len.to_le_bytes());
        assert_eq!(
            probe(&wav).unwrap_err().kind,
            MediaErrorKind::MalformedMedia
        );
        let mut wav = wav_with_format(&pcm_format(48_000), &[0; 4]);
        let fmt = wav[12..36].to_vec();
        wav.extend_from_slice(&fmt);
        let len = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&len.to_le_bytes());
        assert_eq!(
            probe(&wav).unwrap_err().kind,
            MediaErrorKind::MalformedMedia
        );
    }

    #[test]
    fn rejects_wav_encodings_that_cannot_be_read_as_s16_pcm() {
        for encoding in [2u16, 3, 6, 7, 0x55] {
            let mut format = pcm_format(48_000);
            format[..2].copy_from_slice(&encoding.to_le_bytes());
            assert_eq!(
                probe(&wav_with_format(&format, &[0; 4])).unwrap_err().kind,
                MediaErrorKind::UnsupportedSampleFormat
            );
        }
        for bits in [8u16, 24, 32] {
            let mut format = pcm_format(48_000);
            format[14..16].copy_from_slice(&bits.to_le_bytes());
            assert_eq!(
                probe(&wav_with_format(&format, &[0; 4])).unwrap_err().kind,
                MediaErrorKind::UnsupportedSampleFormat
            );
        }
    }

    #[test]
    fn mono_pcm_preserves_samples_and_counts_frames() {
        let mut format = pcm_format(48_000);
        format[2..4].copy_from_slice(&1u16.to_le_bytes());
        format[8..12].copy_from_slice(&96_000u32.to_le_bytes());
        format[12..14].copy_from_slice(&2u16.to_le_bytes());
        let wav = wav_with_format(&format, &[0x00, 0x80, 0xff, 0x7f]);
        let mut decoder = WavPcmDecoder::open(&wav).unwrap();
        let mut samples = [0; 2];
        let chunk = decoder.decode(&mut samples).unwrap();
        assert_eq!(chunk.frames, 2);
        assert!(chunk.end_of_stream);
        assert_eq!(samples, [i16::MIN, i16::MAX]);
    }

    #[test]
    fn full_bundled_song_decodes_to_the_declared_frame_count() {
        let bytes = include_bytes!("../../assets/sounds/catch-the-sunlight-48k.ogg");
        assert!(bytes.len() <= MAX_COMPRESSED_BYTES);
        let mut decoder = ProbeDecoder::open(bytes).unwrap();
        assert_eq!(decoder.stream_info().sample_rate_hz, 48_000);
        assert_eq!(decoder.stream_info().channels, 2);
        let mut samples = [0; 2048];
        let mut frames = 0;
        loop {
            let chunk = decoder.decode(&mut samples).unwrap();
            frames += chunk.frames;
            if chunk.end_of_stream {
                break;
            }
            assert!(chunk.frames > 0);
        }
        assert_eq!(frames, 9_345_828);
    }

    #[test]
    fn long_44100_stereo_wav_is_valid_but_exceeds_loader_limit() {
        let mut bytes = wav_with_format(&pcm_format(44_100), &[]);
        let data_len = 8_586_460u32 * 4;
        bytes[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
        bytes[40..44].copy_from_slice(&data_len.to_le_bytes());
        bytes.resize(44 + data_len as usize, 0);
        let info = probe(&bytes).unwrap();
        assert_eq!(info.sample_rate_hz, 44_100);
        assert_eq!(info.channels, 2);
        assert_eq!(info.sample_format, PcmFormat::Signed16LeInterleaved);
        assert_eq!(info.duration.unwrap().as_millis(), 194_704);
        assert!(bytes.len() > MAX_COMPRESSED_BYTES);
    }
}
