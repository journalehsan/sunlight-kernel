//! Sequential classic RIFF AVI. Packet storage is borrowed until the next operation.
use crate::{
    generation::Generation,
    source::{BufferedSource, InputStats, MediaSource, SourceError},
    timing::{MediaDuration, TimeBase, Timestamp},
    video::{MAX_HEIGHT, MAX_INPUT_BYTES, MAX_PIXELS, MAX_WIDTH},
};
use alloc::vec::Vec;

const STREAMS: usize = 16;
const HEADER_CHUNKS: usize = 4096;
const HEADER_BYTES: u64 = 1024 * 1024;
type Tag = [u8; 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AviError {
    Source(SourceError),
    Truncated,
    Malformed,
    Unsupported,
    Extended,
    Limit,
    NoVideo,
    UnsupportedCodec,
    InvalidTimeBase,
    Dimensions,
    InvalidStream,
    PacketLimit,
    Allocation,
}
use AviError::*;
impl From<SourceError> for AviError {
    fn from(error: SourceError) -> Self {
        Source(error)
    }
}
type Result<T> = core::result::Result<T, AviError>;

#[derive(Debug, Clone, Copy)]
pub struct Stream {
    pub kind: Tag,
    pub handler: Tag,
    pub start: u32,
    pub length: u32,
    pub base: TimeBase,
}
#[derive(Debug, Clone, Copy)]
pub struct Metadata {
    pub container: Tag,
    pub codec: Tag,
    pub selected: usize,
    pub width: usize,
    pub height: usize,
    pub base: TimeBase,
    pub declared_frames: u32,
    pub declared_duration: MediaDuration,
    pub audio: bool,
    pub seekable: bool,
}
impl Metadata {
    pub fn frame_rate(&self) -> (u32, u32) {
        (self.base.denominator(), self.base.numerator())
    }
}

#[derive(Debug)]
pub struct Packet<'a> {
    pub offset: u64,
    pub index: u64,
    pub pts: Timestamp,
    pub bytes: &'a [u8],
    pub generation: &'a Generation,
    pub dimensions: (usize, usize),
}

enum Input<S> {
    Direct(S),
    Buffered(BufferedSource<S>),
}
struct Reader<S> {
    input: Input<S>,
    generation: Generation,
    pos: u64,
    budget: usize,
}
#[derive(Clone, Copy)]
struct Chunk {
    id: Tag,
    end: u64,
    next: u64,
    size: u32,
}
fn add(pos: u64, delta: u64) -> Result<u64> {
    pos.checked_add(delta).ok_or(Malformed)
}
fn word(bytes: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(offset..offset.checked_add(4).ok_or(Malformed)?)
            .ok_or(Malformed)?
            .try_into()
            .map_err(|_| Malformed)?,
    ))
}
impl<S: MediaSource> Reader<S> {
    fn check(&self) -> Result<()> {
        if self.generation.is_cancelled() {
            Err(Source(SourceError::Cancelled))
        } else {
            Ok(())
        }
    }
    fn read(&mut self, mut out: &mut [u8]) -> Result<()> {
        while !out.is_empty() {
            self.check()?;
            let count = match &mut self.input {
                Input::Direct(source) => source.read(out)?,
                Input::Buffered(source) => source.read(&self.generation, out)?,
            };
            self.check()?;
            if count == 0 {
                return Err(Truncated);
            }
            self.pos = add(self.pos, count as u64)?;
            out = out
                .get_mut(count..)
                .ok_or(Source(SourceError::InvalidRead))?;
        }
        Ok(())
    }
    fn take<const N: usize>(&mut self, end: u64) -> Result<[u8; N]> {
        if add(self.pos, N as u64)? > end {
            return Err(Malformed);
        }
        let mut bytes = [0; N];
        self.read(&mut bytes)?;
        Ok(bytes)
    }
    fn seek(&mut self, to: u64) -> Result<()> {
        self.check()?;
        match &mut self.input {
            Input::Direct(source) => source.seek_absolute(to)?,
            Input::Buffered(source) => source.seek_absolute(&self.generation, to)?,
        }
        self.pos = to;
        self.check()
    }
    fn skip(&mut self, to: u64) -> Result<()> {
        let distance = to.checked_sub(self.pos).ok_or(Malformed)?;
        if distance > 256 {
            return self.seek(to);
        }
        let mut scratch = [0; 256];
        self.read(&mut scratch[..distance as usize])
    }
    fn chunk(&mut self, parent: u64) -> Result<Chunk> {
        let header = self.take::<8>(parent)?;
        let id = header[..4].try_into().map_err(|_| Malformed)?;
        let size = word(&header, 4)?;
        let end = add(self.pos, size.into())?;
        let next = add(end, (size & 1).into())?;
        if next > parent {
            return Err(Malformed);
        }
        if matches!(&id, b"RIFF" | b"AVIX" | b"indx" | b"dmlh" | b"odml")
            || (&id[..2] == b"ix" && id[2..].iter().all(u8::is_ascii_digit))
        {
            return Err(Extended);
        }
        Ok(Chunk {
            id,
            size,
            end,
            next,
        })
    }
    fn header(&mut self, parent: u64) -> Result<Chunk> {
        self.budget = self.budget.checked_sub(1).ok_or(Limit)?;
        self.chunk(parent)
    }
    fn list(&mut self, chunk: Chunk) -> Result<Tag> {
        let form = self.take(chunk.end)?;
        if matches!(&form, b"odml" | b"AVIX") {
            return Err(Extended);
        }
        Ok(form)
    }
    fn stream(&mut self, end: u64, dimensions: (usize, usize)) -> Result<Stream> {
        let mut header = None;
        let mut format = false;
        while self.pos < end {
            let chunk = self.header(end)?;
            match &chunk.id {
                b"strh" => {
                    if header.is_some() {
                        return Err(Malformed);
                    }
                    let data = self.take::<56>(chunk.end)?;
                    let kind: Tag = data[..4].try_into().map_err(|_| Malformed)?;
                    if !matches!(&kind, b"vids" | b"auds") {
                        return Err(Unsupported);
                    }
                    if &kind == b"vids" && (word(&data, 44)? != 0 || word(&data, 8)? & 1 != 0) {
                        return Err(Unsupported);
                    }
                    header = Some(Stream {
                        kind,
                        handler: data[4..8].try_into().map_err(|_| Malformed)?,
                        start: word(&data, 28)?,
                        length: word(&data, 32)?,
                        base: TimeBase::new(word(&data, 20)?, word(&data, 24)?)
                            .map_err(|_| InvalidTimeBase)?,
                    });
                }
                b"strf" => {
                    if format {
                        return Err(Malformed);
                    }
                    format = true;
                    let stream = header.ok_or(Malformed)?;
                    if &stream.kind == b"vids" {
                        let data = self.take::<40>(chunk.end)?;
                        if !(40..=chunk.size).contains(&word(&data, 0)?) || data[12..14] != [1, 0] {
                            return Err(Malformed);
                        }
                        if &stream.handler == b"MJPG" {
                            if &data[16..20] != b"MJPG" || data[14..16] != [24, 0] {
                                return Err(UnsupportedCodec);
                            }
                            if (word(&data, 4)? as usize, word(&data, 8)? as usize) != dimensions {
                                return Err(Dimensions);
                            }
                        }
                    } else {
                        self.take::<16>(chunk.end)?;
                    }
                }
                b"LIST" | b"strd" => return Err(Unsupported),
                _ => {}
            }
            self.skip(chunk.next)?;
        }
        if !format {
            return Err(Malformed);
        }
        header.ok_or(Malformed)
    }
    fn headers(&mut self, end: u64) -> Result<(Metadata, Vec<Stream>)> {
        let mut main = None;
        let mut streams = Vec::new();
        streams.try_reserve_exact(STREAMS).map_err(|_| Allocation)?;
        while self.pos < end {
            let chunk = self.header(end)?;
            match &chunk.id {
                b"avih" => {
                    if main.is_some() {
                        return Err(Malformed);
                    }
                    let data = self.take::<56>(chunk.end)?;
                    if word(&data, 12)? & 0x20 != 0 {
                        return Err(Unsupported);
                    }
                    let count = word(&data, 24)? as usize;
                    if count > STREAMS {
                        return Err(Limit);
                    }
                    let width = word(&data, 32)? as usize;
                    let height = word(&data, 36)? as usize;
                    main = Some((count, width, height, word(&data, 16)?));
                }
                b"LIST" => {
                    if &self.list(chunk)? != b"strl" {
                        return Err(Unsupported);
                    }
                    let (_, width, height, _) = main.ok_or(Malformed)?;
                    if streams.len() == STREAMS {
                        return Err(Limit);
                    }
                    streams.push(self.stream(chunk.end, (width, height))?);
                }
                _ => {}
            }
            self.skip(chunk.next)?;
        }
        let (count, width, height, declared_frames) = main.ok_or(Malformed)?;
        if count != streams.len() {
            return Err(Malformed);
        }
        let selected = streams
            .iter()
            .position(|stream| &stream.kind == b"vids" && &stream.handler == b"MJPG")
            .ok_or_else(|| {
                if streams.iter().any(|stream| &stream.kind == b"vids") {
                    UnsupportedCodec
                } else {
                    NoVideo
                }
            })?;
        if width == 0
            || height == 0
            || width > MAX_WIDTH
            || height > MAX_HEIGHT
            || width.checked_mul(height).ok_or(Dimensions)? > MAX_PIXELS
        {
            return Err(Dimensions);
        }
        let stream = streams[selected];
        Ok((
            Metadata {
                container: *b"AVI ",
                codec: stream.handler,
                selected,
                width,
                height,
                base: stream.base,
                declared_frames,
                declared_duration: MediaDuration::new(stream.length.into(), stream.base),
                audio: streams.iter().any(|stream| &stream.kind == b"auds"),
                seekable: true,
            },
            streams,
        ))
    }
}

pub struct AviDemuxer<S> {
    reader: Reader<S>,
    metadata: Metadata,
    streams: Vec<Stream>,
    start: u64,
    end: u64,
    record: Option<u64>,
    index: u64,
    buffer: Vec<u8>,
    failure: Option<AviError>,
    pending: Option<Chunk>,
}
impl<S: MediaSource> AviDemuxer<S> {
    pub fn open(source: S, generation: &Generation) -> Result<Self> {
        Self::parse(Input::Direct(source), generation)
    }
    pub fn buffered(source: BufferedSource<S>, generation: &Generation) -> Result<Self> {
        Self::parse(Input::Buffered(source), generation)
    }
    fn parse(input: Input<S>, generation: &Generation) -> Result<Self> {
        let mut reader = Reader {
            input,
            generation: generation.clone(),
            pos: 0,
            budget: HEADER_CHUNKS,
        };
        reader.check()?;
        let (length, position, seekable) = match &reader.input {
            Input::Direct(source) => (source.length(), source.position(), source.is_seekable()),
            Input::Buffered(source) => (source.length(), source.position(), source.is_seekable()),
        };
        if !seekable || position != 0 {
            return Err(Unsupported);
        }
        let length = length.ok_or(Unsupported)?;
        if length < 12 {
            return Err(Truncated);
        }
        let root = reader.take::<12>(length)?;
        if &root[..4] != b"RIFF" {
            return Err(Malformed);
        }
        if &root[8..] == b"AVIX" {
            return Err(Extended);
        }
        if &root[8..] != b"AVI " {
            return Err(Unsupported);
        }
        let end = add(8, word(&root, 4)?.into())?;
        if end > length {
            return Err(Truncated);
        }
        if end < 12 {
            return Err(Malformed);
        }
        if end != length {
            return Err(Extended);
        }
        let mut headers = None;
        let mut movie = None;
        while reader.pos < end {
            let chunk = reader.header(end)?;
            if movie.is_none() && reader.pos > HEADER_BYTES {
                return Err(Limit);
            }
            match &chunk.id {
                b"LIST" => match &reader.list(chunk)? {
                    b"hdrl" => {
                        if headers.is_some() {
                            return Err(Malformed);
                        }
                        if chunk.end > HEADER_BYTES {
                            return Err(Limit);
                        }
                        headers = Some(reader.headers(chunk.end)?);
                    }
                    b"movi" => {
                        if headers.is_none() {
                            return Err(Malformed);
                        }
                        if movie.is_some() {
                            return Err(Extended);
                        }
                        movie = Some((reader.pos, chunk.end));
                    }
                    b"INFO" => {}
                    _ => return Err(Unsupported),
                },
                b"idx1" if movie.is_none() || chunk.size % 16 != 0 => return Err(Malformed),
                _ => {}
            }
            reader.skip(chunk.next)?;
        }
        let (metadata, streams) = headers.ok_or(Malformed)?;
        let (start, end) = movie.ok_or(Malformed)?;
        reader.seek(start)?;
        Ok(Self {
            reader,
            metadata,
            streams,
            start,
            end,
            record: None,
            index: 0,
            buffer: Vec::new(),
            failure: None,
            pending: None,
        })
    }
    pub fn metadata(&self) -> Metadata {
        self.metadata
    }
    pub fn streams(&self) -> &[Stream] {
        &self.streams
    }
    pub fn observed(&self) -> u64 {
        self.index
    }
    pub fn input_stats(&self) -> Option<InputStats> {
        match &self.reader.input {
            Input::Buffered(source) => Some(source.stats()),
            _ => None,
        }
    }
    pub fn rewind(&mut self, generation: &Generation) -> Result<()> {
        self.reader.generation = generation.clone();
        self.failure = Some(Malformed);
        self.reader.seek(self.start)?;
        self.index = 0;
        self.record = None;
        self.pending = None;
        self.failure = None;
        Ok(())
    }
    fn locate(&mut self) -> Result<Option<Chunk>> {
        loop {
            self.reader.check()?;
            if self.record == Some(self.reader.pos) {
                self.record = None
            }
            if self.reader.pos == self.end {
                return Ok(None);
            }
            let chunk = self.reader.chunk(self.record.unwrap_or(self.end))?;
            let id = chunk.id;
            if &id == b"LIST" {
                if self.record.is_some() {
                    return Err(Limit);
                }
                if &self.reader.list(chunk)? != b"rec " {
                    return Err(Unsupported);
                }
                self.record = Some(chunk.end);
                continue;
            }
            let suffix = &id[2..];
            let numeric = id[..2].iter().all(u8::is_ascii_digit);
            if numeric || matches!(suffix, b"dc" | b"db" | b"wb" | b"pc") {
                if !numeric {
                    return Err(InvalidStream);
                }
                let stream = usize::from(id[0] - b'0') * 10 + usize::from(id[1] - b'0');
                let kind = self.streams.get(stream).ok_or(InvalidStream)?.kind;
                match (&kind, suffix) {
                    (b"auds", b"wb") => {}
                    (b"vids", b"dc" | b"db") => {
                        if stream == self.metadata.selected {
                            if chunk.size == 0 {
                                return Err(Unsupported);
                            }
                            if chunk.size as usize > MAX_INPUT_BYTES {
                                return Err(PacketLimit);
                            }
                            return Ok(Some(chunk));
                        }
                    }
                    (b"vids", b"pc") => return Err(Unsupported),
                    _ => return Err(InvalidStream),
                }
            }
            self.reader.skip(chunk.next)?;
        }
    }
    /// Locate the next selected chunk without consuming its payload.
    pub fn peek_size(&mut self) -> Result<Option<usize>> {
        self.reader.check()?;
        if let Some(error) = self.failure {
            return Err(error);
        }
        if self.pending.is_none() {
            self.pending = self
                .locate()
                .inspect_err(|error| self.failure = Some(*error))?;
        }
        Ok(self.pending.map(|chunk| chunk.size as usize))
    }
    pub fn next_packet(&mut self) -> Result<Option<Packet<'_>>> {
        let Some(size) = self.peek_size()? else {
            return Ok(None);
        };
        let chunk = self.pending.take().ok_or(Malformed)?;
        let offset = self.reader.pos;
        let index = self.index;
        let ticks = add(self.streams[self.metadata.selected].start.into(), index)?;
        let pts = Timestamp::new(i64::try_from(ticks).map_err(|_| Limit)?, self.metadata.base);
        self.buffer.clear();
        self.buffer.try_reserve_exact(size).map_err(|_| {
            self.failure = Some(Allocation);
            Allocation
        })?;
        self.buffer.resize(size, 0);
        self.reader
            .read(&mut self.buffer)
            .and_then(|_| self.reader.skip(chunk.next))
            .and_then(|_| self.reader.check())
            .inspect_err(|error| self.failure = Some(*error))?;
        self.index = add(index, 1)?;
        Ok(Some(Packet {
            offset,
            index,
            pts,
            bytes: &self.buffer,
            generation: &self.reader.generation,
            dimensions: (self.metadata.width, self.metadata.height),
        }))
    }
}
