use sunlight_media::{
    avi::{AviDemuxer, AviError::*},
    generation::PlaybackGenerations,
    source::{MediaSource, MemorySource, SourceError},
    video::{JpegFrameError, VideoError, VideoFramePool, MAX_INPUT_BYTES},
};
#[path = "common/avi.rs"]
mod fixture;
use fixture::*;
fn outcome(bytes: &[u8]) -> Result<u64, sunlight_media::avi::AviError> {
    let mut session = PlaybackGenerations::new();
    let mut avi = AviDemuxer::open(MemorySource::new(bytes), &session.begin())?;
    while avi.next_packet()?.is_some() {}
    Ok(avi.observed())
}
#[test]
fn bounds_and_headers() {
    let valid = file(&chunk(b"00dc", JPEG));
    for length in 0..valid.len() {
        assert_eq!(outcome(&valid[..length]), Err(Truncated))
    }
    for (offset, bytes, error) in [
        (0, &b"RUFF"[..], Malformed),
        (8, b"WAVE", Unsupported),
        (8, b"AVIX", Extended),
        (20, b"INFO", Malformed),
        (220, b"INFO", Malformed),
        (108, b"auds", NoVideo),
        (112, b"XYZ ", UnsupportedCodec),
        (128, &[0], InvalidTimeBase),
        (132, &[0], InvalidTimeBase),
        (56, &[17], Limit),
        (176, &[32], Dimensions),
        (224, b"01dc", InvalidStream),
        (224, b"xxdc", InvalidStream),
        (224, b"00wb", InvalidStream),
        (228, &[255; 4], Malformed),
        (92, &[255; 4], Malformed),
        (100, b"indx", Extended),
        (44, &[32], Unsupported),
    ] {
        let mut damaged = valid.clone();
        damaged[offset..offset + bytes.len()].copy_from_slice(bytes);
        assert_eq!(outcome(&damaged), Err(error), "offset {offset}");
    }
    assert_eq!(outcome(&file(&[])), Ok(0));
    assert_eq!(outcome(&file(&chunk(b"00dc", &[]))), Err(Unsupported));
    assert_eq!(
        outcome(&file(&chunk(b"00dc", &vec![0; MAX_INPUT_BYTES + 1]))),
        Err(PacketLimit)
    );
    let mut odd = file(&chunk(b"00dc", JPEG));
    odd[216] -= 1;
    assert_eq!(outcome(&odd), Err(Malformed));
    assert_eq!(
        outcome(&file(&list(b"rec ", &list(b"rec ", &[])))),
        Err(Limit)
    );
    let mut bad = chunk(b"00dc", JPEG);
    bad[4..8].copy_from_slice(&10000u32.to_le_bytes());
    assert_eq!(
        outcome(&file(
            &[list(b"rec ", &bad), chunk(b"JUNK", &[0; 12000])].concat()
        )),
        Err(Malformed)
    );
}
#[test]
fn ownership_rewind_and_timing() {
    let bytes = file(&list(
        b"rec ",
        &[
            chunk(b"abcd", b"odd"),
            chunk(b"00db", JPEG),
            chunk(b"00dc", JPEG),
        ]
        .concat(),
    ));
    let pool = VideoFramePool::default();
    let mut session = PlaybackGenerations::new();
    let mut avi = AviDemuxer::open(MemorySource::new(&bytes), &session.begin()).unwrap();
    assert_eq!(avi.metadata().declared_frames, 255);
    let first = avi.next_packet().unwrap().unwrap();
    assert_eq!(first.pts.ticks, 9);
    assert_eq!(first.bytes, JPEG);
    let held = pool
        .decode_mjpeg(&first)
        .unwrap()
        .publish(&mut session, |frame| frame)
        .unwrap();
    let original = held.pixels().to_vec();
    let next = avi.next_packet().unwrap().unwrap();
    assert_eq!(next.pts.ticks, 10);
    let pending = pool.decode_mjpeg(&next).unwrap();
    assert!(matches!(
        pool.decode_mjpeg(&next),
        Err(VideoError::Buffer(_))
    ));
    assert_eq!(held.pixels(), original);
    for _ in 0..3 {
        assert!(avi.next_packet().unwrap().is_none())
    }
    assert_eq!(avi.observed(), 2);
    avi.rewind(&session.begin()).unwrap();
    assert_eq!(
        pending.publish(&mut session, drop),
        Err(VideoError::StaleGeneration)
    );
    drop(held);
    let packet = avi.next_packet().unwrap().unwrap();
    assert_eq!(packet.index, 0);
    session.cancel();
    assert_eq!(
        pool.decode_mjpeg(&packet).unwrap_err(),
        VideoError::Cancelled
    );
    assert_eq!(avi.peek_size(), Err(Source(SourceError::Cancelled)));
    assert_eq!(pool.occupied(), 0);
}
#[test]
fn corrupt_and_changing_frames() {
    let pool = VideoFramePool::default();
    let mut session = PlaybackGenerations::new();
    for (payload, error) in [
        (&JPEG[..JPEG.len() - 2], JpegFrameError::Truncated),
        (&b"bad packet"[..], JpegFrameError::InvalidHeader),
        (
            include_bytes!("fixtures/jpeg/BARS.JPG").as_slice(),
            JpegFrameError::InvalidDimensions,
        ),
    ] {
        let bytes = file(&[chunk(b"00dc", JPEG), chunk(b"00dc", payload)].concat());
        let mut avi = AviDemuxer::open(MemorySource::new(&bytes), &session.begin()).unwrap();
        drop(
            pool.decode_mjpeg(&avi.next_packet().unwrap().unwrap())
                .unwrap(),
        );
        assert_eq!(
            pool.decode_mjpeg(&avi.next_packet().unwrap().unwrap())
                .unwrap_err(),
            VideoError::Jpeg(error)
        );
        assert_eq!(pool.occupied(), 0);
    }
}
struct Interrupt<'a> {
    data: MemorySource<'a>,
    session: PlaybackGenerations,
    at: u64,
}
impl MediaSource for Interrupt<'_> {
    fn length(&self) -> Option<u64> {
        self.data.length()
    }
    fn position(&self) -> u64 {
        self.data.position()
    }
    fn is_seekable(&self) -> bool {
        true
    }
    fn seek_absolute(&mut self, pos: u64) -> Result<(), SourceError> {
        self.data.seek_absolute(pos)
    }
    fn read(&mut self, out: &mut [u8]) -> Result<usize, SourceError> {
        if self.position() >= self.at {
            self.session.cancel()
        }
        self.data.read(&mut out[..1])
    }
}
#[test]
fn cancelled_short_reads() {
    let bytes = file(&chunk(b"00dc", JPEG));
    for at in [0, 40, 224, 250] {
        let mut session = PlaybackGenerations::new();
        let token = session.begin();
        if at == 0 {
            session.cancel()
        }
        let source = Interrupt {
            data: MemorySource::new(&bytes),
            session,
            at,
        };
        assert_eq!(
            AviDemuxer::open(source, &token).and_then(|mut avi| avi.next_packet().map(drop)),
            Err(Source(SourceError::Cancelled))
        );
    }
}
