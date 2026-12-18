use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use sunlight_libc::Errno;
use sunlight_media::buffer::{packed_bytes, BufferError, BufferPool};
use sunlight_media::generation::PlaybackGenerations;
use sunlight_media::source::{
    BufferedSource, MediaSource, MemorySource, SourceError, DEFAULT_INPUT_BUFFER_BYTES,
};
use sunlight_media::timing::{MediaDuration, Rounding, TimeBase, TimeError, Timestamp, Timestamps};

struct Synthetic {
    length: Option<u64>,
    position: u64,
    read_size: usize,
    seekable: bool,
    read_error: bool,
    seek_error: bool,
    live: Option<Rc<Cell<usize>>>,
}

impl Synthetic {
    fn new(length: Option<u64>) -> Self {
        Self {
            length,
            position: 0,
            read_size: usize::MAX,
            seekable: true,
            read_error: false,
            seek_error: false,
            live: None,
        }
    }

    fn track(mut self, count: &Rc<Cell<usize>>) -> Self {
        count.set(count.get() + 1);
        self.live = Some(count.clone());
        self
    }
}

impl Drop for Synthetic {
    fn drop(&mut self) {
        if let Some(count) = &self.live {
            count.set(count.get() - 1);
        }
    }
}

fn byte_at(offset: u64) -> u8 {
    ((offset ^ (offset >> 16) ^ (offset >> 32)) % 251) as u8
}

impl MediaSource for Synthetic {
    fn length(&self) -> Option<u64> {
        self.length
    }

    fn position(&self) -> u64 {
        self.position
    }

    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn read(&mut self, output: &mut [u8]) -> Result<usize, SourceError> {
        if self.read_error {
            return Err(SourceError::Io(Errno::Failed));
        }
        let remaining = self
            .length
            .unwrap_or(u64::MAX)
            .saturating_sub(self.position);
        let count = remaining.min(output.len().min(self.read_size) as u64) as usize;
        for (index, byte) in output[..count].iter_mut().enumerate() {
            *byte = byte_at(self.position + index as u64);
        }
        self.position += count as u64;
        Ok(count)
    }

    fn seek_absolute(&mut self, position: u64) -> Result<(), SourceError> {
        if self.seek_error {
            return Err(SourceError::Io(Errno::Inval));
        }
        self.position = position;
        Ok(())
    }
}

#[test]
fn memory_reads_cover_empty_exact_and_partial_windows() {
    let mut session = PlaybackGenerations::new();
    let generation = session.begin();
    for length in [0, 3, 8, 16, 19] {
        let bytes: Vec<u8> = (0..length).collect();
        let mut source = BufferedSource::with_capacity(MemorySource::new(&bytes), 8).unwrap();
        let mut got = Vec::new();
        let mut output = [0; 3];
        assert_eq!(source.length(), Some(u64::from(length)));
        assert_eq!(source.read(&generation, &mut []).unwrap(), 0);
        assert_eq!(source.stats().source_reads, 0);
        loop {
            let count = source.read(&generation, &mut output).unwrap();
            if count == 0 {
                break;
            }
            got.extend_from_slice(&output[..count]);
        }
        assert_eq!(got, bytes);
        assert_eq!(source.position(), bytes.len() as u64);
        assert_eq!(source.stats().refills, (bytes.len().div_ceil(8) + 1) as u64);
        assert_eq!(source.stats().peak_buffered_bytes, 8.min(bytes.len()));
        assert_eq!(source.read(&generation, &mut output).unwrap(), 0);
    }
}

#[test]
fn short_reads_and_seek_invalidate_prefetch_even_after_eof() {
    let mut session = PlaybackGenerations::new();
    let generation = session.begin();
    let mut raw = Synthetic::new(Some(19));
    raw.read_size = 5;
    let mut source = BufferedSource::with_capacity(raw, 8).unwrap();
    let mut small = [0; 3];
    assert_eq!(source.read(&generation, &mut small).unwrap(), 3);
    assert_eq!(source.read(&generation, &mut small).unwrap(), 2);
    assert_eq!(source.position(), 5);
    assert_eq!(source.stats().source_reads, 1);
    source.seek_relative(&generation, 5).unwrap();
    assert_eq!(source.read(&generation, &mut small).unwrap(), 3);
    assert_eq!(small, [10, 11, 12]);
    source.seek_relative(&generation, -12).unwrap();
    assert_eq!(source.read(&generation, &mut small).unwrap(), 3);
    assert_eq!(small, [1, 2, 3]);
    source.seek_absolute(&generation, 20).unwrap();
    assert_eq!(source.read(&generation, &mut small).unwrap(), 0);
    source.seek_absolute(&generation, 18).unwrap();
    let mut large = [0; 12];
    assert_eq!(source.read(&generation, &mut large).unwrap(), 1);
    assert_eq!(large[0], 18);
    assert_eq!(source.read(&generation, &mut large).unwrap(), 0);
    assert_eq!(source.stats().source_seeks, 4);
    assert_eq!(source.stats().max_source_request, 8);
}

#[test]
fn unknown_length_seek_errors_and_offset_overflow_are_explicit() {
    let mut session = PlaybackGenerations::new();
    let generation = session.begin();
    let mut stream = Synthetic::new(None);
    stream.seekable = false;
    let mut stream = BufferedSource::new(stream).unwrap();
    assert!(!stream.is_seekable());
    assert_eq!(stream.length(), None);
    assert_eq!(
        stream.seek_relative(&generation, -1),
        Err(SourceError::NotSeekable)
    );
    assert_eq!(
        stream.seek_absolute(&generation, 0),
        Err(SourceError::NotSeekable)
    );
    assert_eq!(stream.read(&generation, &mut [0; 1]), Ok(1));
    let mut raw = Synthetic::new(None);
    raw.seek_error = true;
    raw.read_error = true;
    let mut broken = BufferedSource::new(raw).unwrap();
    assert_eq!(
        broken.seek_absolute(&generation, 15),
        Err(SourceError::Io(Errno::Inval))
    );
    assert_eq!(
        broken.read(&generation, &mut [0; 1]),
        Err(SourceError::Io(Errno::Failed))
    );
    assert_eq!(
        broken.read(&generation, &mut [0; 4096]),
        Err(SourceError::Io(Errno::Failed))
    );
    assert_eq!(broken.position(), 0);
    let mut source = BufferedSource::new(Synthetic::new(None)).unwrap();
    assert_eq!(
        source.seek_relative(&generation, i64::MIN),
        Err(SourceError::InvalidOffset)
    );
    source.seek_absolute(&generation, u64::MAX - 1).unwrap();
    assert_eq!(
        source.seek_relative(&generation, 2),
        Err(SourceError::Overflow)
    );
    assert_eq!(source.read(&generation, &mut [0; 2]), Ok(1));
    assert_eq!(source.position(), u64::MAX);
    assert_eq!(
        source.read(&generation, &mut [0; 1]),
        Err(SourceError::Overflow)
    );
}

#[test]
fn synthetic_allocation_is_constant_up_to_and_above_4gib() {
    let mut session = PlaybackGenerations::new();
    let generation = session.begin();
    let live = Rc::new(Cell::new(0));
    for length in [1 << 20, 16 << 20, 256 << 20, (1 << 32) + (1 << 20)] {
        let mut source = BufferedSource::new(Synthetic::new(Some(length)).track(&live)).unwrap();
        let mut bytes = [0; 128];
        for position in [0, length - 8192, length - 12_288] {
            if position != 0 {
                source.seek_absolute(&generation, position).unwrap();
            }
            for block in 0..64 {
                assert_eq!(source.read(&generation, &mut bytes).unwrap(), bytes.len());
                for (index, actual) in bytes.iter().enumerate() {
                    assert_eq!(*actual, byte_at(position + block * 128 + index as u64));
                }
            }
        }
        let stats = source.stats();
        assert_eq!(stats.owned_buffer_bytes, DEFAULT_INPUT_BUFFER_BYTES);
        assert_eq!(stats.peak_buffered_bytes, DEFAULT_INPUT_BUFFER_BYTES);
        assert_eq!(stats.max_source_request, DEFAULT_INPUT_BUFFER_BYTES);
        assert_eq!(
            (stats.source_reads, stats.source_seeks, stats.refills),
            (6, 2, 6)
        );
        drop(source);
        assert_eq!(live.get(), 0);
        println!("{length} {stats:?} live_sources={}", live.get());
    }
}

struct PausedRead {
    started: mpsc::Sender<()>,
    resume: mpsc::Receiver<()>,
    cursor: MemorySource<'static>,
}

impl MediaSource for PausedRead {
    fn length(&self) -> Option<u64> {
        self.cursor.length()
    }
    fn position(&self) -> u64 {
        self.cursor.position()
    }
    fn read(&mut self, output: &mut [u8]) -> Result<usize, SourceError> {
        self.started.send(()).unwrap();
        self.resume.recv().unwrap();
        self.cursor.read(output)
    }
}

#[test]
fn cancellation_during_read_and_late_worker_result() {
    for output_size in [3, 16] {
        let mut session = PlaybackGenerations::new();
        let old = session.begin();
        let token = old.clone();
        let (started, in_read) = mpsc::channel();
        let (resume, resumed) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut source = BufferedSource::with_capacity(
                PausedRead {
                    started,
                    resume: resumed,
                    cursor: MemorySource::new(b"123456789"),
                },
                8,
            )
            .unwrap();
            let result = source.read(&token, &mut [0; 16][..output_size]);
            assert_eq!(result, Err(SourceError::Cancelled));
            assert_eq!(source.position(), if output_size == 3 { 0 } else { 8 });
            assert_eq!(
                source.read(&token, &mut [0; 1]),
                Err(SourceError::Cancelled)
            );
            assert_eq!(source.stats().source_reads, 1);
            42
        });
        in_read
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let current = session.begin();
        assert!(!current.is_same(&old));
        resume.send(()).unwrap();
        let result = worker.join().unwrap();
        assert_eq!(
            session.publish(&old, result, |_| panic!("stale result published")),
            Err(42)
        );
        assert_eq!(session.publish(&current, 43, |item| item), Ok(43));
    }
}

#[test]
fn two_slots_bound_live_payloads_across_owner_and_worker_lifetimes() {
    let pool = BufferPool::new(4096).unwrap();
    let mut session = PlaybackGenerations::new();
    let token = session.begin();
    assert_eq!(pool.byte_capacity(), 8192);
    assert_eq!(packed_bytes(640, 360, 4), Ok(921_600));
    assert_eq!(packed_bytes(usize::MAX, 2, 1), Err(BufferError::Overflow));
    assert_eq!(packed_bytes(1, 0, 4), Err(BufferError::InvalidSize));
    assert_eq!(
        pool.acquire(&token, 4097).unwrap_err(),
        BufferError::Capacity
    );
    let producer = thread::spawn(move || {
        let mut first = pool.acquire(&token, 4096).unwrap();
        first.bytes_mut()[7] = 77;
        let second = pool.acquire(&token, 4096).unwrap();
        assert_eq!(first.bytes().len() + second.bytes().len(), 8192);
        assert_eq!(
            pool.acquire(&token, 1).unwrap_err(),
            BufferError::Backpressure
        );
        (pool, first, second)
    });
    let (pool, first, second) = producer.join().unwrap();
    let mut other_session = PlaybackGenerations::new();
    let other_token = other_session.begin();
    assert!(!first.generation().is_same(&other_token));
    let first = first.publish(&mut other_session, drop).unwrap_err();
    assert_eq!(
        first
            .publish(&mut session, |lease| lease.bytes()[7])
            .unwrap(),
        77
    );
    assert_eq!(pool.occupied(), 1);
    session.cancel();
    assert_eq!(
        pool.acquire(second.generation(), 1).unwrap_err(),
        BufferError::Cancelled
    );
    let next = session.begin();
    assert!(second
        .publish(&mut session, |_| panic!("stale payload published"))
        .unwrap_err()
        .generation()
        .is_cancelled());
    assert_eq!(pool.occupied(), 0);
    let in_flight = pool.acquire(&next, 8).unwrap();
    drop(pool);
    assert_eq!(in_flight.bytes(), &[0; 8]);
    drop(in_flight);
}

#[cfg(target_arch = "x86_64")]
#[test]
fn failed_allocation_releases_its_slot() {
    let mut session = PlaybackGenerations::new();
    let token = session.begin();
    let cannot_allocate = isize::MAX as usize;
    let pool = BufferPool::new(cannot_allocate).unwrap();
    assert_eq!(
        pool.acquire(&token, cannot_allocate).unwrap_err(),
        BufferError::Allocation
    );
    assert_eq!(pool.occupied(), 0);
    let lease = pool.acquire(&token, 1).unwrap();
    assert_eq!(lease.bytes(), &[0]);
    drop(lease);
    assert_eq!(pool.occupied(), 0);
}

#[test]
fn repeated_open_seek_replace_stop_restart_and_close_restore_baseline() {
    let pool = BufferPool::new(32).unwrap();
    let live = Rc::new(Cell::new(0));
    for _ in 0..120 {
        let mut session = PlaybackGenerations::new();
        let open = session.begin();
        let raw = Synthetic::new(Some(64)).track(&live);
        assert!(matches!(
            BufferedSource::with_capacity(raw, 0),
            Err(SourceError::InvalidCapacity)
        ));
        assert_eq!(live.get(), 0);
        let mut source = BufferedSource::new(Synthetic::new(Some(64)).track(&live)).unwrap();
        let pending = pool.acquire(&open, 32).unwrap();
        for position in [12, 1, 31] {
            let seek = session.begin();
            source.seek_absolute(&seek, position).unwrap();
            assert_eq!(source.read(&seek, &mut [0; 1]), Ok(1));
            assert!(open.is_cancelled());
        }
        let replacement = session.begin();
        session.cancel();
        assert_eq!(
            source.read(&replacement, &mut [0; 1]),
            Err(SourceError::Cancelled)
        );
        let restart = session.begin();
        assert!(pending.publish(&mut session, drop).is_err());
        let lease = pool.acquire(&restart, 32).unwrap();
        drop(session);
        assert!(lease.generation().is_cancelled());
        let consumer = thread::spawn(move || drop(lease));
        consumer.join().unwrap();
        drop(source);
        assert_eq!((live.get(), pool.occupied()), (0, 0));
    }
}

#[test]
fn timestamp_rates_and_fractional_long_timelines() {
    for (num, den) in [
        (1, 24),
        (1, 25),
        (1, 30),
        (1, 50),
        (1, 60),
        (1001, 24_000),
        (1001, 30_000),
        (1001, 60_000),
        (1, 44_100),
        (1, 48_000),
        (1, 90_000),
    ] {
        let base = TimeBase::new(num, den).unwrap();
        let ticks = i64::from(den) * 8 * 3600 / i64::from(num);
        for absolute in [0, 1, 29, 10_000, ticks - 1, ticks, ticks + 1] {
            let stamp = Timestamp::new(absolute, base);
            let nanos = stamp.rescale(TimeBase::NANOS, Rounding::Nearest).unwrap();
            let exact_numerator = i128::from(absolute) * i128::from(num) * 1_000_000_000;
            let rounded_numerator = i128::from(nanos.ticks) * i128::from(den);
            assert!(2 * (exact_numerator - rounded_numerator).abs() <= i128::from(den));
            assert_eq!(
                nanos.rescale(base, Rounding::Nearest).unwrap().ticks,
                absolute
            );
        }
    }
    let base = TimeBase::new(1001, 30_000).unwrap();
    let one_hour_region = 107_892;
    let end = Timestamp::new(one_hour_region, base)
        .rescale(TimeBase::MILLIS, Rounding::Nearest)
        .unwrap();
    assert_eq!(end.ticks, 3_599_996);
    assert_ne!(end.ticks, one_hour_region * 33);
    let clock = MediaDuration::from_monotonic_millis(43_200_000);
    let audio = clock
        .rescale(TimeBase::new(1, 48_000).unwrap(), Rounding::Nearest)
        .unwrap();
    assert_eq!(audio.ticks, 2_073_600_000);
    assert_eq!(audio.to_monotonic_millis(Rounding::Nearest), Ok(43_200_000));
}

#[test]
fn fractional_frame_clock_remains_within_half_a_nanosecond_across_one_hour() {
    for rate in [24_000, 30_000, 60_000] {
        let base = TimeBase::new(1001, rate).unwrap();
        let mut previous = -1;
        for frame in 0..=3600 * i64::from(rate) / 1001 {
            let nanos = Timestamp::new(frame, base)
                .rescale(TimeBase::NANOS, Rounding::Nearest)
                .unwrap()
                .ticks;
            assert!(nanos > previous);
            previous = nanos;
            let exact = i128::from(frame) * 1_001_000_000_000;
            assert!((i128::from(nanos) * i128::from(rate) - exact).abs() * 2 <= i128::from(rate));
        }
    }
}

#[test]
fn signed_comparison_rounding_missing_values_and_overflow() {
    let half = TimeBase::new(1, 2).unwrap();
    let seconds = TimeBase::new(1, 1).unwrap();
    assert_eq!(TimeBase::new(1, 0), Err(TimeError::InvalidTimeBase));
    assert_eq!(TimeBase::new(0, 1), Err(TimeError::InvalidTimeBase));
    for (rounding, pos, neg) in [
        (Rounding::TowardZero, 0, 0),
        (Rounding::Floor, 0, -1),
        (Rounding::Ceil, 1, 0),
        (Rounding::Nearest, 1, -1),
    ] {
        assert_eq!(
            Timestamp::new(1, half)
                .rescale(seconds, rounding)
                .unwrap()
                .ticks,
            pos
        );
        assert_eq!(
            Timestamp::new(-1, half)
                .rescale(seconds, rounding)
                .unwrap()
                .ticks,
            neg
        );
    }
    let missing = Timestamps::default();
    assert!(missing.pts.is_none() && missing.dts.is_none());
    let pts = Timestamp::new(-1, half);
    let dts = Timestamp::new(-600, TimeBase::MILLIS);
    assert!(dts < pts);
    assert_eq!(pts, Timestamp::new(-500, TimeBase::MILLIS));
    let large = TimeBase::new(u32::MAX, 1).unwrap();
    let small = TimeBase::new(1, u32::MAX).unwrap();
    assert_eq!(
        Timestamp::new(i64::MIN, seconds)
            .rescale(seconds, Rounding::Floor)
            .unwrap()
            .ticks,
        i64::MIN
    );
    assert_eq!(
        Timestamp::new(i64::MIN, large).rescale(small, Rounding::Nearest),
        Err(TimeError::Overflow)
    );
    assert_eq!(
        Timestamp::new(i64::MAX, large).rescale(small, Rounding::Nearest),
        Err(TimeError::Overflow)
    );
    assert!(Timestamp::new(i64::MIN, large) < Timestamp::new(i64::MIN, small));
    assert!(matches!(
        MediaDuration::new(u64::MAX, large).rescale(small, Rounding::Ceil),
        Err(TimeError::Overflow)
    ));
}
