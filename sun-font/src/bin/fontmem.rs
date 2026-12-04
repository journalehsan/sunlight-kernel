use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};
use sunlight_ui::{Canvas, Rect, Theme};
#[cfg(target_os = "sunlightos")]
extern crate sunlight_libc;
struct Counter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static HIGH: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = System.alloc(layout);
        if !ptr.is_null() {
            let live = LIVE.fetch_add(layout.size(), Relaxed) + layout.size();
            HIGH.fetch_max(live, Relaxed);
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        System.dealloc(ptr, layout)
    }
}
#[global_allocator]
static ALLOC: Counter = Counter;
fn sample(stage: &str) {
    let live = LIVE.load(Relaxed);
    let peak = HIGH.swap(live, Relaxed);
    #[cfg(not(target_os = "sunlightos"))]
    let rss = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .filter(|s| s.starts_with("VmRSS:") || s.starts_with("VmHWM:"))
        .collect::<Vec<_>>()
        .join(" ");
    #[cfg(target_os = "sunlightos")]
    let rss = {
        let mut telemetry = sunlight_telemetry::Telemetry::init().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1150));
        telemetry.poll();
        let snap = telemetry.snapshot();
        let kb = snap.procs[..snap.proc_count]
            .iter()
            .find(|p| p.pid == sunlight_libc::getpid() as u32)
            .map(|p| p.mem_kb);
        format!("rssKiB={kb:?}")
    };
    println!("fontmem {stage} live={live} interval_peak={peak} {rss}");
}
fn main() {
    println!("fontmem rich={}", cfg!(feature = "rich-label"));
    sample("baseline");
    {
        #[cfg(target_os = "sunlightos")]
        let paths = ["/boot/reg.ttf", "/boot/arab.ttf", "/boot/bold.ttf"];
        #[cfg(not(target_os = "sunlightos"))]
        let paths = [
            "docs/fonts/Inter/static/Inter_18pt-Regular.ttf",
            "/usr/share/fonts/noto/NotoNaskhArabic-Regular.ttf",
            "docs/fonts/Inter/static/Inter_18pt-Bold.ttf",
        ];
        let blobs = paths.map(|p| std::fs::read(p).unwrap());
        std::hint::black_box(&blobs);
        sample("font-bytes");
        #[cfg(feature = "rich-label")]
        let catalog = std::cell::RefCell::new(
            sun_font::advanced::FontCache::new(&blobs.each_ref().map(Vec::as_slice)).unwrap(),
        );
        #[cfg(feature = "rich-label")]
        let style = sun_font::advanced::SizedFont::new(&catalog, 18, 0).unwrap();
        #[cfg(not(feature = "rich-label"))]
        let style = sun_font::VecFont(sun_font::FontRole::UiRegular);
        sample("catalog");
        let mut pixels = vec![0u32; 560 * 400];
        let mut canvas = Canvas::new(&mut pixels, 560, 560, 400);
        canvas.fill_rect(Rect::new(0, 0, 560, 400), Theme::sunlight_light().bg);
        sample("canvas");
        let labels = [0, 1, 2, 3, 4].map(|index| {
            let rect = Rect::new(18, 18 + 42 * index, 510, 42);
            let text = "Invoice (42) فارسی تَجْرِبَةُ office";
            #[cfg(feature = "rich-label")]
            {
                sunlight_ui::widgets::RichLabel::new(rect, text, &style).unwrap()
            }
            #[cfg(not(feature = "rich-label"))]
            {
                sunlight_ui::widgets::Label::new(rect, text).with_font(&style)
            }
        });
        for count in [1, 2000, 2000, 2000] {
            let start = Instant::now();
            for _ in 0..count {
                for label in &labels {
                    label.draw(&mut canvas, &Theme::sunlight_light());
                }
            }
            println!(
                "fontmem five-label count={count} elapsed={:?}",
                start.elapsed()
            );
        }
        std::hint::black_box(&pixels);
        sample("steady");
        #[cfg(feature = "rich-label")]
        println!(
            "fontmem cache {:?} face_struct={} catalog_struct={}",
            catalog.borrow().stats(),
            std::mem::size_of::<sun_font::advanced::RegisteredFace>(),
            std::mem::size_of_val(&*catalog.borrow())
        );
        #[cfg(target_os = "sunlightos")]
        {
            use sunlight_ui::{Window, WindowConfig, WindowDecoration};
            let mut window = Window::connect(WindowConfig {
                width: 560,
                height: 400,
                title: "Font accounting",
                decoration: WindowDecoration::Normal,
            })
            .unwrap();
            window.canvas().pixels[..560 * 400].copy_from_slice(&pixels);
            window.commit();
            sample("window");
        }
    }
    sample("dropped");
    #[cfg(all(feature = "rich-label", not(target_os = "sunlightos")))]
    if std::env::var_os("FONTMEM_DETAIL").is_some() {
        let blobs = [
            "docs/fonts/Inter/static/Inter_18pt-Regular.ttf",
            "/usr/share/fonts/noto/NotoNaskhArabic-Regular.ttf",
            "docs/fonts/Inter/static/Inter_18pt-Bold.ttf",
        ]
        .map(|path| std::fs::read(path).unwrap());
        let baseline = LIVE.load(Relaxed);
        let faces = blobs
            .each_ref()
            .map(|bytes| sun_font::advanced::RegisteredFace::load(bytes).unwrap());
        let parsed = LIVE.load(Relaxed) - baseline;
        let line =
            sun_font::advanced::layout("Invoice (42) فارسی تَجْرِبَةُ office", &faces, 18).unwrap();
        let mut scratch = 0;
        for glyph in &line.glyphs {
            let before = LIVE.load(Relaxed);
            HIGH.store(before, Relaxed);
            let mask = faces[glyph.face].rasterize(glyph.id, 18).unwrap();
            scratch = scratch.max(HIGH.load(Relaxed) - LIVE.load(Relaxed));
            std::hint::black_box(mask);
        }
        println!("fontmem detail parsed_owned_heap={parsed} face_array={} max_transient_raster_excluding_returned_mask={scratch} counter_static_bytes={}",std::mem::size_of_val(&faces),2*std::mem::size_of::<AtomicUsize>());
    }
}
