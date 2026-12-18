use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use sun_img::jpeg_frame::{JpegFrame, MAX_HEAP_SCRATCH_BYTES};

thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

fn record(delta: isize, allocation: bool) {
    let _ = TRACKING.try_with(|tracking| {
        if !tracking.get() {
            return;
        }
        let _ = LIVE.try_with(|live| {
            let now = live.get() + delta;
            live.set(now);
            let _ = PEAK.try_with(|peak| {
                if now > peak.get() {
                    peak.set(now);
                }
            });
            if allocation {
                let _ = ALLOCS.try_with(|allocs| allocs.set(allocs.get() + 1));
            }
        });
    });
}

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size() as isize, true);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        record(-(layout.size() as isize), false);
        System.dealloc(pointer, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Measurement {
    peak: usize,
    allocs: usize,
    live: isize,
}

fn measure(body: impl FnOnce()) -> Measurement {
    TRACKING.with(|tracking| tracking.set(true));
    LIVE.with(|live| live.set(0));
    PEAK.with(|peak| peak.set(0));
    ALLOCS.with(|allocs| allocs.set(0));
    body();
    TRACKING.with(|tracking| tracking.set(false));
    Measurement {
        peak: PEAK.with(Cell::get) as usize,
        allocs: ALLOCS.with(Cell::get),
        live: LIVE.with(Cell::get),
    }
}

#[test]
fn avi_live_storage_is_independent_of_packet_count() {
    use sunlight_media::{
        avi::AviDemuxer, generation::PlaybackGenerations, source::MemorySource,
        video::VideoFramePool,
    };
    #[path = "common/avi.rs"]
    mod fixture;
    let mut peaks = Vec::new();
    for count in [1, 1000] {
        let data = fixture::file(&fixture::chunk(b"00dc", fixture::JPEG).repeat(count));
        let result = measure(|| {
            let pool = VideoFramePool::default();
            let mut session = PlaybackGenerations::new();
            let mut avi = AviDemuxer::open(MemorySource::new(&data), &session.begin()).unwrap();
            while let Some(packet) = avi.next_packet().unwrap() {
                pool.decode_mjpeg(&packet)
                    .unwrap()
                    .publish(&mut session, drop)
                    .unwrap();
            }
            assert_eq!(avi.observed(), count as u64);
            assert_eq!(pool.occupied(), 0);
        });
        assert_eq!(result.live, 0);
        println!("avi {count}: peak={} allocs={}", result.peak, result.allocs);
        peaks.push(result.peak);
    }
    assert_eq!(peaks[0], peaks[1]);
}

#[test]
fn decoder_scratch_stays_within_declared_policy() {
    let fixtures: [(&str, &[u8]); 7] = [
        ("SOLID", include_bytes!("fixtures/jpeg/SOLID.JPG")),
        ("CHECK", include_bytes!("fixtures/jpeg/CHECK.JPG")),
        ("GRAY", include_bytes!("fixtures/jpeg/GRAY.JPG")),
        ("ODD", include_bytes!("fixtures/jpeg/ODD.JPG")),
        ("BARS", include_bytes!("fixtures/jpeg/BARS.JPG")),
        ("PHOTO", include_bytes!("fixtures/jpeg/PHOTO.JPG")),
        ("AVI", include_bytes!("fixtures/jpeg/AVI.JPG")),
    ];
    let mut largest = 0;
    for (name, packet) in fixtures {
        let image = JpegFrame::inspect(packet).unwrap();
        let mut output = vec![0u8; image.layout().bytes()];
        let measurement = measure(|| image.decode_into(&mut output).unwrap());
        println!(
            "scratch {name}: peak={} allocs={} live={}",
            measurement.peak, measurement.allocs, measurement.live
        );
        assert_eq!(measurement.live, 0, "{name} leaked decoder scratch");
        assert!(measurement.peak <= MAX_HEAP_SCRATCH_BYTES, "{name}");
        largest = largest.max(measurement.peak);
    }
    println!("scratch largest={largest} policy={MAX_HEAP_SCRATCH_BYTES}");
}
