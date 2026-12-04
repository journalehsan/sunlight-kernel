#[cfg(all(
    target_os = "sunlightos",
    any(feature = "window-probe", feature = "native-probe")
))]
extern crate sunlight_libc;

use std::{hint::black_box, time::Instant};
use sun_font::{Canvas, Color};
#[cfg(not(feature = "advanced"))]
use sun_font::{FontRole, TextStyle};
const LABEL: &str = "AV office affine";
const MIXED: &str = "Invoice 42: فارسی و عَرَبِيّ — USD 19";

fn time(name: &str, iterations: usize, mut operation: impl FnMut()) {
    let iterations = if iterations == 500 { 8000 } else { iterations };
    let mut samples = Vec::new();
    for _ in 0..if iterations == 1 { 1 } else { 5 } {
        let start = Instant::now();
        for _ in 0..iterations {
            operation();
        }
        samples.push(start.elapsed().as_nanos() / iterations as u128);
    }
    samples.sort_unstable();
    println!(
        "{name}: median {} ns/op ({iterations} iterations; {:?})",
        samples[samples.len() / 2],
        samples
    );
}

fn main() {
    let mut pixels = vec![0; 720 * 260];
    let mut canvas = Canvas::new(&mut pixels, 720, 720, 260);
    #[cfg(all(target_os = "sunlightos", feature = "native-probe"))]
    std::thread::spawn(|| {
        let Ok(mut telemetry) = sunlight_telemetry::Telemetry::init() else {
            return;
        };
        let pid = sunlight_libc::getpid() as u32;
        let mut peak = 0;
        loop {
            if telemetry.poll() {
                let snap = telemetry.snapshot();
                if let Some(proc) = snap.procs[..snap.proc_count]
                    .iter()
                    .find(|p| p.pid == pid && p.mem_kb != 0)
                {
                    peak = peak.max(proc.mem_kb);
                    println!(
                        "font RSS pid={pid} present={} sampled_peak={} KiB",
                        proc.mem_kb, peak
                    );
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    });
    #[cfg(not(feature = "advanced"))]
    {
        let role = FontRole::UiRegular;
        time("first measure", 1, || {
            black_box(sun_font::measure_text(black_box(LABEL), role));
        });
        for text in [LABEL, MIXED] {
            time(text, 500, || {
                black_box(sun_font::measure_text(black_box(text), role));
            });
        }
        time("label paint", 500, || {
            black_box(sun_font::draw_text(
                &mut canvas,
                LABEL,
                0,
                0,
                &TextStyle::new(role, Color::rgb(255, 255, 255)),
            ));
        });
        #[cfg(target_os = "sunlightos")]
        std::thread::sleep(std::time::Duration::from_secs(3));
        #[cfg(target_os = "linux")]
        report_rss();
    }
    #[cfg(feature = "advanced")]
    {
        use sun_font::advanced::{layout, FontCache, RegisteredFace};
        let paths: Vec<_> = std::env::args()
            .skip(1)
            .filter(|arg| !arg.starts_with("--sunlight-launch="))
            .collect();
        let paths = if paths.is_empty() {
            ["/boot/reg.ttf", "/boot/arab.ttf", "/boot/bold.ttf"]
                .map(String::from)
                .to_vec()
        } else {
            paths
        };
        assert_eq!(
            paths.len(),
            3,
            "expected regular, Arabic and bold TTF paths"
        );
        use std::io::Read;
        let bytes: Vec<Vec<u8>> = paths
            .iter()
            .map(|path| {
                let mut data = Vec::new();
                let start = Instant::now();
                let file = std::fs::File::open(path).expect("open font");
                let opened = start.elapsed();
                let start = Instant::now();
                file.take(16 * 1024 * 1024 + 1)
                    .read_to_end(&mut data)
                    .expect("read font");
                println!("{path} open {:?} read {:?}", opened, start.elapsed());
                data
            })
            .collect();
        let start = Instant::now();
        let blobs: Vec<_> = bytes.iter().map(Vec::as_slice).collect();
        let mut cache = FontCache::new(&blobs).unwrap();
        println!("register three faces: {} ns", start.elapsed().as_nanos());
        #[cfg(feature = "registration-baseline")]
        for data in &bytes {
            time("historical fontdue construction", 1, || {
                let start = Instant::now();
                let geometry =
                    fontdue::Font::from_bytes(data.as_slice(), Default::default()).unwrap();
                println!("fontdue construct only {:?}", start.elapsed());
                black_box(geometry);
            });
        }
        time("warm registration (same bytes)", 100, || {
            black_box(FontCache::new(&blobs).unwrap());
        });
        let faces = cache.faces();
        time("metadata", 500, || {
            for face in faces {
                black_box(face.metadata());
            }
        });
        time("first layout", 1, || {
            black_box(layout(LABEL, faces, 13).unwrap());
        });
        for text in [LABEL, MIXED] {
            time(text, 500, || {
                black_box(layout(black_box(text), &faces, 13).unwrap());
            });
        }
        let id = layout("A", &faces, 13).unwrap().glyphs[0].id;
        time("first raster A", 1, || {
            black_box(faces[0].rasterize(id, 13));
        });
        time("raster A", 500, || {
            black_box(faces[0].rasterize(id, 13).unwrap());
        });
        let paint = |canvas: &mut Canvas, text: &str, size, baseline, fonts: &[RegisteredFace]| {
            let line = layout(text, fonts, size).unwrap();
            for glyph in line.glyphs {
                let (metrics, mask) = fonts[glyph.face].rasterize(glyph.id, size).unwrap();
                for (index, alpha) in mask.into_iter().enumerate() {
                    canvas.blend_pixel(
                        20 + glyph.x.round() as i32 + metrics.xmin + (index % metrics.width) as i32,
                        baseline
                            - glyph.y_offset_up.round() as i32
                            - metrics.ymin
                            - metrics.height as i32
                            + (index / metrics.width) as i32,
                        Color::rgba(255, 255, 255, alpha),
                    );
                }
            }
        };
        time("label paint", 500, || {
            paint(&mut canvas, LABEL, 13, 28, &faces)
        });
        let render = |canvas: &mut Canvas,
                      line: &sun_font::advanced::Line,
                      masks: &[std::rc::Rc<(sun_font::advanced::Metrics, Vec<u8>)>],
                      baseline: i32| {
            for (glyph, mask) in line.glyphs.iter().zip(masks) {
                let (metrics, coverage) = mask.as_ref();
                for (offset, &alpha) in coverage.iter().enumerate() {
                    canvas.blend_pixel(
                        20 + glyph.x.round() as i32
                            + metrics.xmin
                            + (offset % metrics.width) as i32,
                        baseline
                            - glyph.y_offset_up.round() as i32
                            - metrics.ymin
                            - metrics.height as i32
                            + (offset / metrics.width) as i32,
                        Color::rgba(255, 255, 255, alpha),
                    );
                }
            }
        };
        let masks = |cache: &mut FontCache, line: &sun_font::advanced::Line, size| {
            line.glyphs
                .iter()
                .map(|glyph| cache.mask(glyph.face, glyph.id, size).unwrap())
                .collect::<Vec<_>>()
        };
        let line = cache.line(LABEL, 13, 0).unwrap();
        let ready = masks(&mut cache, &line, 13);
        time("blend only", 500, || render(&mut canvas, &line, &ready, 28));
        time("cached paint", 500, || {
            let line = cache.line(LABEL, 13, 0).unwrap();
            let ready = masks(&mut cache, &line, 13);
            render(&mut canvas, &line, &ready, 28);
        });
        println!("cache {:?}", cache.stats());
        let edit = cache.line(MIXED, 27, 0).unwrap();
        let initial = edit.hit(190.);
        let mut draw = |canvas: &mut Canvas, cursor: usize, anchor: usize| {
            canvas.fill_rect(sun_font::Rect::new(0, 0, 720, 260), Color::rgb(28, 34, 47));
            for (text, size, baseline, set) in [
                (LABEL, 32, 50, 0),
                (MIXED, 27, 106, 0),
                ("e\u{301}   A\u{30a}   office", 22, 160, 0),
                ("AV office", 34, 220, 2),
            ] {
                let line = cache.line(text, size, set).unwrap();
                if text == MIXED {
                    let from = line.carets[cursor].byte;
                    let to = line.carets[anchor].byte;
                    for (left, right) in line.selection(from.min(to)..from.max(to)) {
                        canvas.fill_rect(
                            sun_font::Rect::new(
                                20 + left.round() as i32,
                                baseline - 28,
                                (right.round() - left.round()) as u32,
                                34,
                            ),
                            Color::rgb(48, 85, 130),
                        );
                    }
                }
                render(canvas, &line, &masks(&mut cache, &line, size), baseline);
                if text == MIXED {
                    canvas.vline(
                        20 + line.carets[cursor].x.round() as i32,
                        baseline - 28,
                        34,
                        Color::rgb(80, 220, 180),
                    );
                }
            }
        };
        draw(&mut canvas, initial, 4);
        #[cfg(target_os = "linux")]
        report_rss();
        #[cfg(all(target_os = "sunlightos", feature = "window-probe"))]
        {
            use sunlight_ui::{Event, Window, WindowConfig, WindowDecoration};
            let mut window = Window::connect(WindowConfig {
                width: 720,
                height: 260,
                title: "Font backend probe",
                decoration: WindowDecoration::CompactCloseMinimize,
            })
            .expect("window");
            let (mut cursor, mut anchor) = (initial, 4);
            draw(&mut window.canvas(), cursor, anchor);
            window.commit();
            loop {
                match window.poll_event_timeout(500) {
                    Event::Key('q') => break,
                    Event::MouseDown { x, y, .. } if (72..120).contains(&y) => {
                        cursor = edit.hit((x - 20) as f32);
                        anchor = cursor;
                    }
                    Event::KeyPress {
                        keycode,
                        pressed: true,
                        shift,
                        ..
                    } if keycode == 0x4b || keycode == 0x4d => {
                        cursor = if keycode == 0x4b {
                            cursor.saturating_sub(1)
                        } else {
                            (cursor + 1).min(edit.carets.len() - 1)
                        };
                        if !shift {
                            anchor = cursor;
                        }
                    }
                    _ => continue,
                }
                draw(&mut window.canvas(), cursor, anchor);
                window.commit();
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn report_rss() {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for field in status
            .lines()
            .filter(|l| l.starts_with("VmRSS:") || l.starts_with("VmHWM:"))
        {
            println!("{field}");
        }
    }
}
