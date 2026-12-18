use std::{env, fs, path::Path};
use sunlight_media::{
    buffer::BufferError,
    generation::PlaybackGenerations,
    timing::{TimeBase, Timestamp},
    video::{BgraLayout, JpegFrameError, PixelFormat, VideoError, VideoFramePool, MAX_INPUT_BYTES},
};

const BARS: &[u8] = include_bytes!("fixtures/jpeg/BARS.JPG");
const PHOTO: &[u8] = include_bytes!("fixtures/jpeg/PHOTO.JPG");

#[test]
fn fixture_metadata_and_pixel_dump() {
    let pool = VideoFramePool::default();
    let mut session = PlaybackGenerations::new();
    let generation = session.begin();
    let pts = Timestamp {
        ticks: 2,
        base: TimeBase::new(1, 24).unwrap(),
    };
    for (name, packet, width, height) in [
        (
            "SOLID",
            &include_bytes!("fixtures/jpeg/SOLID.JPG")[..],
            16,
            16,
        ),
        (
            "CHECK",
            &include_bytes!("fixtures/jpeg/CHECK.JPG")[..],
            64,
            64,
        ),
        (
            "GRAY",
            &include_bytes!("fixtures/jpeg/GRAY.JPG")[..],
            31,
            17,
        ),
        ("ODD", &include_bytes!("fixtures/jpeg/ODD.JPG")[..], 37, 19),
        ("BARS", BARS, 320, 240),
        ("PHOTO", PHOTO, 640, 360),
        (
            "AVI",
            &include_bytes!("fixtures/jpeg/AVI.JPG")[..],
            320,
            240,
        ),
    ] {
        let frame = pool
            .decode_jpeg(packet, Some(pts), &generation)
            .unwrap()
            .publish(&mut session, |frame| frame)
            .unwrap();
        assert_eq!(frame.pts(), Some(pts));
        assert!(frame.generation().is_same(&generation));
        assert_eq!(frame.pixel_format(), PixelFormat::Bgra8);
        assert_eq!(frame.layout().width(), width);
        assert_eq!(frame.layout().height(), height);
        assert_eq!(frame.layout().stride(), width * 4);
        assert_eq!(frame.pixels().len(), width * height * 4);
        assert!(frame.pixels().chunks_exact(4).all(|pixel| pixel[3] == 255));
        if let Some(out) = env::var_os("MEDIA03A_PIXELS") {
            fs::write(Path::new(&out).join(format!("{name}.bgra")), frame.pixels()).unwrap();
        }
    }
    assert_eq!(pool.occupied(), 0);
}

fn remove_segments(packet: &[u8], marker: u8) -> Vec<u8> {
    let mut output = packet[..2].to_vec();
    let mut offset = 2;
    while packet[offset + 1] != 0xda {
        let len = usize::from(u16::from_be_bytes([packet[offset + 2], packet[offset + 3]]));
        let end = offset + 2 + len;
        if packet[offset + 1] != marker {
            output.extend_from_slice(&packet[offset..end]);
        }
        offset = end;
    }
    output.extend_from_slice(&packet[offset..]);
    output
}

#[test]
fn rejects_malformed_or_out_of_policy_packets_and_recovers() {
    use JpegFrameError::*;
    let pool = VideoFramePool::default();
    let mut session = PlaybackGenerations::new();
    let generation = session.begin();
    let expect = |packet: &[u8], expected| {
        assert_eq!(
            pool.decode_jpeg(packet, None, &generation).unwrap_err(),
            VideoError::Jpeg(expected)
        );
        assert_eq!(pool.occupied(), 0);
    };
    expect(b"", InvalidHeader);
    expect(b"not jpeg", InvalidHeader);
    expect(&BARS[..BARS.len() - 2], Truncated);
    let sos = BARS.windows(2).position(|pair| pair == [255, 218]).unwrap();
    let scan_start = sos + 2 + usize::from(u16::from_be_bytes([BARS[sos + 2], BARS[sos + 3]]));
    let mut short_scan = BARS[..scan_start + 8].to_vec();
    short_scan.extend_from_slice(&[255, 217]);
    expect(&short_scan, Decode);
    expect(&remove_segments(BARS, 0xc0), InvalidHeader);
    expect(&remove_segments(BARS, 0xc4), MissingTables);
    expect(&remove_segments(BARS, 0xdb), MissingTables);
    expect(
        include_bytes!("../../sun-img/tests/fixtures/progressive.jpg"),
        Unsupported,
    );
    expect(
        include_bytes!("../../sun-img/tests/fixtures/cmyk.jpg"),
        Unsupported,
    );
    expect(&vec![0; MAX_INPUT_BYTES + 1], InputLimit);
    assert_eq!(BgraLayout::checked(usize::MAX, 2), Err(Overflow));
    assert_eq!(BgraLayout::checked(usize::MAX / 2, 1), Err(Overflow));

    let sof = BARS.windows(2).position(|pair| pair == [255, 192]).unwrap();
    let mut damaged = BARS.to_vec();
    damaged[sof + 7..sof + 9].copy_from_slice(&0u16.to_be_bytes());
    expect(&damaged, InvalidDimensions);
    damaged[sof + 7..sof + 9].copy_from_slice(&641u16.to_be_bytes());
    expect(&damaged, InvalidDimensions);

    let mut stripped = remove_segments(BARS, 0xc4);
    assert!(sun_img::decode_jpeg(&stripped).is_err());
    stripped.splice(2..2, *b"\xff\xe0\x00\x07AVI1\0");
    expect(&stripped, MissingTables);
    assert_eq!(
        sun_img::decode_jpeg(&stripped).unwrap(),
        sun_img::decode_jpeg(BARS).unwrap()
    );

    let mut damaged = BARS.to_vec();
    let dht = BARS.windows(2).position(|pair| pair == [255, 196]).unwrap();
    damaged[dht + 5] = 2;
    damaged[dht + 7] -= 2;
    expect(&damaged, Decode);

    let prepared = sun_img::jpeg_frame::JpegFrame::inspect(BARS).unwrap();
    let mut output = vec![33; prepared.layout().bytes() + 16];
    let end = prepared.layout().bytes();
    assert_eq!(
        prepared.decode_into(&mut output[..end - 1]),
        Err(OutputTooSmall)
    );
    assert!(output.iter().all(|&byte| byte == 33));
    prepared.decode_into(&mut output).unwrap();
    assert_eq!(&output[end..], &[33; 16]);
    assert_eq!(
        VideoFramePool::new(end - 1)
            .unwrap()
            .decode_jpeg(BARS, None, &generation)
            .unwrap_err(),
        VideoError::Buffer(BufferError::Capacity)
    );
}

#[test]
fn leases_backpressure_recovery_and_generation_changes() {
    let pool = VideoFramePool::default();
    let mut session = PlaybackGenerations::new();
    let generation = session.begin();
    let first = pool
        .decode_jpeg(BARS, None, &generation)
        .unwrap()
        .publish(&mut session, |frame| frame)
        .unwrap();
    let first_sample = first.pixels()[..4].to_vec();
    let second = pool.decode_jpeg(PHOTO, None, &generation).unwrap();
    assert_eq!(pool.occupied(), 2);
    assert_eq!(
        pool.decode_jpeg(BARS, None, &generation).unwrap_err(),
        VideoError::Buffer(BufferError::Backpressure)
    );
    let next = session.begin();
    assert_eq!(first.pixels()[..4], first_sample);
    assert_eq!(
        pool.decode_jpeg(b"", None, &generation).unwrap_err(),
        VideoError::Cancelled
    );
    assert_eq!(
        second.publish(&mut session, |_| panic!("stale publication")),
        Err(VideoError::StaleGeneration)
    );
    assert_eq!(pool.occupied(), 1);
    let recovered = pool.decode_jpeg(PHOTO, None, &next).unwrap();
    assert_eq!(first.pixels()[..4], first_sample);
    drop((first, recovered));
    assert_eq!(pool.occupied(), 0);

    for index in 0..1000 {
        let generation = session.begin();
        let packet = if index % 2 == 0 { BARS } else { PHOTO };
        let frame = pool
            .decode_jpeg(packet, None, &generation)
            .unwrap()
            .publish(&mut session, |frame| frame)
            .unwrap();
        assert_eq!(pool.occupied(), 1);
        assert!(pool.decode_jpeg(b"bad image", None, &generation).is_err());
        assert_eq!(pool.occupied(), 1);
        drop(frame);
        session.cancel();
        assert_eq!(pool.occupied(), 0);
    }
}

fn with_app_segment(packet: &[u8], marker: u8, prefix: &[u8], payload: usize) -> Vec<u8> {
    let mut body = prefix.to_vec();
    body.resize(payload, 0x41);
    let length = body.len() + 2;
    let mut output = packet[..2].to_vec();
    output.extend_from_slice(&[0xff, marker, (length >> 8) as u8, length as u8]);
    output.extend_from_slice(&body);
    output.extend_from_slice(&packet[2..]);
    output
}

#[test]
fn metadata_segments_count_toward_the_scratch_policy() {
    let pool = VideoFramePool::default();
    let mut session = PlaybackGenerations::new();
    let generation = session.begin();
    let mut decode = |packet: &[u8]| {
        pool.decode_jpeg(packet, None, &generation)
            .map(|pending| pending.publish(&mut session, |frame| frame))
            .map(|_| ())
    };
    let small = with_app_segment(PHOTO, 0xe1, b"Exif\0\0", 8 * 1024);
    decode(&small).unwrap();
    assert_eq!(pool.occupied(), 0);
    let large = with_app_segment(PHOTO, 0xe1, b"Exif\0\0", 60 * 1024);
    assert_eq!(decode(&large), Err(VideoError::Jpeg(JpegFrameError::ScratchLimit)));
    let icc = with_app_segment(PHOTO, 0xe2, b"ICC_PROFILE\0\x01\x01", 60 * 1024);
    assert_eq!(decode(&icc), Err(VideoError::Jpeg(JpegFrameError::ScratchLimit)));
    let opaque = with_app_segment(PHOTO, 0xe1, b"Opaque\0\0", 60 * 1024);
    decode(&opaque).unwrap();
    assert_eq!(pool.occupied(), 0);
}
