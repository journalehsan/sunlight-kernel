#![cfg(feature = "rich-label")]
use std::cell::RefCell;
#[test]
fn editing_events_preserve_graphemes_and_selected_logical_bytes() {
    use sunlight_ui::{widgets::TextInput, Event};
    let cache = RefCell::new(
        FontCache::new(&[include_bytes!(
            "../../docs/fonts/Inter/static/Inter_18pt-Regular.ttf"
        )])
        .unwrap(),
    );
    let font = SizedFont::new(&cache, 18, 0).unwrap();
    let mut editor = TextInput::<128>::new(Rect::new(0, 0, 75, 30))
        .with_advanced_font(&font)
        .unwrap();
    editor.active = true;
    editor.set_text("فارسی cafe\u{301}");
    editor.update(Event::KeyPress {
        keycode: 0x4b,
        extended: true,
        pressed: true,
        shift: true,
        ctrl: true,
        alt: false,
        super_key: false,
    });
    assert_eq!(editor.selected_text(), Some("e\u{301}"));
    editor.update(Event::Key('ش'));
    assert_eq!(editor.value(), "فارسی cafش");
    editor.update(Event::Key('\u{8}'));
    assert_eq!(editor.value(), "فارسی caf");
}
use sun_font::advanced::{FontCache, SizedFont};
use sunlight_ui::{
    font::VecText,
    layout::{Arrange, GridRow, HBox, LayoutConstraints, Measure, VBox},
    widgets::{RichLabel, TextAlign},
    Canvas, Rect, Size, Theme,
};

#[test]
fn constrained_reflow_parent_clip_and_shared_styles() {
    let regular = include_bytes!("../../docs/fonts/Inter/static/Inter_18pt-Regular.ttf");
    let cache = RefCell::new(FontCache::new(&[regular]).unwrap());
    let font = SizedFont::new(&cache, 13, 0).unwrap();
    let large = SizedFont::new(&cache, 26, 0).unwrap();
    let rect = Rect::new(0, 0, 120, 80);
    let mut label = RichLabel::new(rect, "office AV office AV", &font).unwrap();
    let natural = label.measure(LayoutConstraints::new(Size::new(1000, 80)));
    assert_eq!(natural.w, font.measure_w("office AV office AV"));
    assert_eq!(natural.h, font.line_height());
    assert!(label.minimum_size().w < natural.w);
    let cell = GridRow::new(rect).layout(&[3, 7]).next().unwrap();
    let narrow = label.measure(LayoutConstraints::new(Size::new(cell.w, cell.h)));
    assert!(narrow.h > natural.h);
    let row = VBox::new(cell).layout(&[narrow.h]).next().unwrap();
    label.set_bounds(HBox::new(row).layout(&[cell.w]).next().unwrap());
    let mut pixels = vec![0u32; 120 * 80];
    let mut canvas = Canvas::new(&mut pixels, 120, 120, 80);
    label.align = TextAlign::Right;
    let parent = Rect::new(9, 8, 28, 22);
    label.draw(&mut canvas.sub_canvas(parent), &Theme::sunlight_light());
    let before = cache.borrow().stats();
    label.dim = true;
    label.draw(&mut canvas.sub_canvas(parent), &Theme::sunlight_dark());
    assert_eq!(cache.borrow().stats().0.misses, before.0.misses);
    assert!(pixels.iter().any(|pixel| *pixel != 0));
    for (index, pixel) in pixels.iter().enumerate().filter(|(_, pixel)| **pixel != 0) {
        assert_ne!(*pixel, 0);
        assert!(parent.contains(sunlight_ui::Point::new(
            (index % 120) as i32,
            (index / 120) as i32
        )));
    }
    assert!(label.set_text("e\u{301}\r\n"));
    label.set_font(&large);
    assert_eq!(
        label.measure(LayoutConstraints::new(Size::new(100, 100))).h,
        2 * large.line_height()
    );
}
