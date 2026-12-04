#[cfg(target_os = "sunlightos")]
extern crate sunlight_libc;
use std::{cell::RefCell, fs::File, io::Read, time::Instant};
use sun_font::{
    advanced::{FontCache, SizedFont},
    FontRole, VecFont,
};
use sunlight_ui::{
    layout::{Arrange, LayoutConstraints, Measure, VBox},
    widgets::{Label, RichLabel, TextAlign, TextInput},
    Canvas, Rect, Size, Theme,
};

fn bench(name: &str, count: usize, mut run: impl FnMut(usize)) {
    let start = Instant::now();
    for iteration in 0..count {
        run(iteration)
    }
    println!(
        "{name}: {} ns/op ({count} iterations)",
        start.elapsed().as_nanos() / count as u128
    );
}
fn main() {
    let startup = Instant::now();
    #[cfg(target_os = "sunlightos")]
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
                    .find(|proc| proc.pid == pid && proc.mem_kb > peak)
                {
                    peak = proc.mem_kb;
                    println!("richdemo sampled peak {peak} KiB");
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    });
    #[cfg(target_os = "sunlightos")]
    let paths = ["/boot/reg.ttf", "/boot/arab.ttf", "/boot/bold.ttf"];
    #[cfg(not(target_os = "sunlightos"))]
    let paths = [
        "docs/fonts/Inter/static/Inter_18pt-Regular.ttf",
        "/usr/share/fonts/noto/NotoNaskhArabic-Regular.ttf",
        "docs/fonts/Inter/static/Inter_18pt-Bold.ttf",
    ];
    let blobs=paths.map(|path|{
        let start=Instant::now();
        let mut file=File::open(path).unwrap();
        let length=file.metadata().unwrap().len();
        assert!(length<=16*1024*1024);
        let opened=start.elapsed();
        let start=Instant::now();
        let mut data=vec![0;length as usize];
        let alloc=start.elapsed();
        let start=Instant::now();
        file.read_exact(&mut data).unwrap();
        let read=start.elapsed();
        let mut scratch=vec![0;length as usize];
        let start=Instant::now();
        scratch.copy_from_slice(&data);
        std::hint::black_box(&scratch);
        println!("{path} {length} open+stat {opened:?} alloc+zero {alloc:?} read_exact {read:?} separate memcpy {:?}",start.elapsed());
        data
    });
    let start = Instant::now();
    let catalog = RefCell::new(FontCache::new(&blobs.each_ref().map(Vec::as_slice)).unwrap());
    println!(
        "register {:?}; elapsed since main {:?}",
        start.elapsed(),
        startup.elapsed()
    );
    let body = SizedFont::new(&catalog, 18, 0).unwrap();
    let small = SizedFont::new(&catalog, 13, 0).unwrap();
    let title = SizedFont::new(&catalog, 26, 2).unwrap();
    let bounds = Rect::new(18, 8, 510, 42);
    let mini = VecFont(FontRole::UiRegular);
    let theme = Theme::sunlight_light();
    let mut pixels = vec![0; 560 * 400];
    let mut canvas = Canvas::new(&mut pixels, 560, 560, 400);
    let text = "AV office affine";
    let label = Label::new(bounds, text).with_font(&mini);
    let mut rich = RichLabel::new(bounds, text, &small).unwrap();
    bench("MiniType Label", 4000, |_| label.draw(&mut canvas, &theme));
    bench("RichLabel cold", 1, |_| rich.draw(&mut canvas, &theme));
    bench("RichLabel warm", 4000, |_| rich.draw(&mut canvas, &theme));
    bench("measure + redraw", 4000, |_| {
        std::hint::black_box(rich.measure(LayoutConstraints::new(Size::new(bounds.w, 42))));
        rich.draw(&mut canvas, &theme)
    });
    bench("text update + draw", 1000, |iteration| {
        rich.set_text(if iteration % 2 == 0 {
            text
        } else {
            "Invoice 42: فارسی"
        });
        rich.draw(&mut canvas, &theme)
    });
    bench("resize + draw", 1000, |iteration| {
        rich.set_bounds(Rect::new(
            18,
            8,
            if iteration % 2 == 0 { 65 } else { 180 },
            90,
        ));
        rich.draw(&mut canvas, &theme)
    });
    let mut labels = [
        RichLabel::new(bounds, "Typography", &title).unwrap(),
        RichLabel::new(
            bounds,
            "AV office affine  ·  cafe\u{301}  ·  A\u{30a}",
            &body,
        )
        .unwrap(),
        RichLabel::new(
            bounds,
            "در این پنجره متن فارسی را همراه با شماره 42 و نام SunlightOS می‌خوانید.",
            &body,
        )
        .unwrap(),
        RichLabel::new(
            bounds,
            "تَجْرِبَةُ النَّصِّ العَرَبِيِّ مع الحركات والأرقام 123 في نافذة واحدة.",
            &body,
        )
        .unwrap(),
        RichLabel::new(bounds, "Invoice 42: فارسی و عَرَبِيّ — USD 19", &small).unwrap(),
    ];
    labels[2].align = TextAlign::Right;
    labels[3].align = TextAlign::Right;
    labels[4].align = TextAlign::Center;
    let mut frame = |canvas: &mut Canvas, theme: &Theme| {
        canvas.fill_rect(Rect::new(0, 0, canvas.width, canvas.height), theme.bg);
        let area = Rect::new(
            18,
            12,
            canvas.width.saturating_sub(36),
            canvas.height.saturating_sub(12),
        );
        Label::new(
            Rect::new(area.x, area.y, area.w, 24),
            "MiniType  /  Native widget gallery     [F6] Theme",
        )
        .with_font(&mini)
        .draw(canvas, theme);
        let heights = labels.each_ref().map(|label| {
            label
                .measure(LayoutConstraints::new(Size::new(area.w, area.h)))
                .h
        });
        for (label, row) in labels.iter_mut().zip(
            VBox::new(Rect::new(area.x, 42, area.w, area.h.saturating_sub(30)))
                .with_spacing(8)
                .layout(&heights),
        ) {
            label.set_bounds(row);
            label.draw(canvas, theme);
        }
    };
    bench("five shared labels + MiniType frame", 500, |_| {
        frame(&mut canvas, &theme)
    });
    println!("layout/mask stats {:?}", catalog.borrow().stats());
    let mut mini_input = TextInput::<512>::new(Rect::new(18, 307, 280, 32)).with_font(&mini);
    mini_input.set_text("MiniType input");
    let mut editor = TextInput::<512>::new(Rect::new(18, 349, 280, 34))
        .with_advanced_font(&body)
        .unwrap();
    editor.set_text("Invoice (42) فارسی — تَجْرِبَةُ office affine cafe\u{301} — متن فارسی");
    editor.active = true;
    for _ in 0..3 {
        bench("uncached mixed editor layout", 1000, |_| {
            std::hint::black_box(sun_font::advanced::layout(
                editor.value(),
                catalog.borrow().faces(),
                18,
            ));
        });
        for shift in [false, true] {
            bench(
                if shift {
                    "extend selection"
                } else {
                    "move caret"
                },
                4000,
                |i| {
                    editor.update(sunlight_ui::Event::KeyPress {
                        keycode: if i % 2 == 0 { 0x4b } else { 0x4d },
                        extended: true,
                        pressed: true,
                        shift,
                        ctrl: false,
                        alt: false,
                        super_key: false,
                    });
                },
            );
        }
        bench("editable mixed line draw", 2000, |_| {
            editor.draw(&mut canvas, &theme)
        });
        bench("insert and backspace", 1000, |_| {
            editor.update(sunlight_ui::Event::Key('ش'));
            editor.draw(&mut canvas, &theme);
            editor.update(sunlight_ui::Event::Key('\u{8}'));
        });
    }
    #[cfg(target_os = "sunlightos")]
    {
        use sunlight_ui::{Event, Window, WindowConfig, WindowDecoration};
        let mut window = Window::connect(WindowConfig {
            width: 560,
            height: 400,
            title: "Sunlight Typography",
            decoration: WindowDecoration::Normal,
        })
        .unwrap();
        let mut dark = false;
        loop {
            let theme = if dark {
                Theme::sunlight_dark()
            } else {
                Theme::sunlight_light()
            };
            frame(&mut window.canvas(), &theme);
            mini_input.draw(&mut window.canvas(), &theme);
            editor.draw(&mut window.canvas(), &theme);
            window.commit();
            loop {
                match window.poll_event_timeout(250) {
                    Event::KeyPress {
                        keycode: 0x40,
                        pressed: true,
                        ..
                    } => {
                        dark = !dark;
                        break;
                    }
                    event if mini_input.update(event) | editor.update(event) => break,
                    _ if window.take_window_event().is_some() => break,
                    _ => {}
                }
            }
        }
    }
}
