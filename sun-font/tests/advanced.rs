#![cfg(feature = "advanced")]
use sun_font::advanced::FontCache;
use unicode_segmentation::UnicodeSegmentation;
const INTER: &[u8] = include_bytes!("../../docs/fonts/Inter/static/Inter_18pt-Regular.ttf");

#[test]
fn eviction_and_face_size_identity() {
    let bold = include_bytes!("../../docs/fonts/Inter/static/Inter_18pt-Bold.ttf");
    let mut cache = FontCache::new(&[INTER, bold]).unwrap();
    let line = cache.line("ABC", 18, 0).unwrap();
    let id = line.glyphs[0].id;
    let plain = cache.mask(0, id, 18).unwrap();
    assert_ne!(plain.1, cache.mask(1, id, 18).unwrap().1);
    assert_ne!(plain.1, cache.mask(0, id, 19).unwrap().1);
    for n in 0..80 {
        cache.line(&format!("row {n}"), 18, 0).unwrap();
        cache.mask(0, n, 18).unwrap();
    }
    let before = cache.stats();
    assert_eq!(cache.mask(0, id, 18).unwrap().1, plain.1);
    cache.line("ABC", 18, 0).unwrap();
    assert_eq!(cache.stats().0.misses, before.0.misses + 1);
    assert!(cache.stats().0.bytes <= 128 * 1024 && cache.stats().1.bytes <= 128 * 1024);
    assert!(FontCache::new(&[INTER; 9]).is_none());
}

#[test]
#[ignore = "set FONT_ARABIC to the licensed Noto Naskh Arabic test face"]
fn script_fallback_and_visual_editing() {
    let arabic = std::fs::read(std::env::var("FONT_ARABIC").unwrap()).unwrap();
    let mut cache = FontCache::new(&[INTER, &arabic]).unwrap();
    let text = "ABC فارسی عَرَبِيّ e\u{301} لا";
    let mixed = cache.line(text, 27, 0).unwrap();
    assert!(mixed.glyphs.iter().all(|glyph| glyph.id != 0));
    assert!(mixed
        .glyphs
        .iter()
        .any(|glyph| glyph.rtl && glyph.face == 1));
    let boundaries: Vec<_> = text
        .grapheme_indices(true)
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .collect();
    assert!(mixed
        .carets
        .iter()
        .all(|caret| boundaries.contains(&caret.byte)));
    for boundary in boundaries {
        assert!(mixed.carets.iter().any(|caret| caret.byte == boundary));
    }
    assert!(mixed
        .carets
        .windows(2)
        .all(|pair| pair[0].x <= pair[1].x + 0.0001));
    assert!(mixed
        .carets
        .windows(2)
        .any(|pair| pair[0].byte > pair[1].byte));
    for caret in &mixed.carets {
        assert_eq!(mixed.carets[mixed.hit(caret.x)].x, caret.x);
    }
    let lam = cache.line("لا", 27, 0).unwrap();
    assert_eq!(lam.selection(0.."ل".len()).count(), 1);
    let serif = std::fs::read("/usr/share/fonts/noto/NotoSerif-Regular.ttf").unwrap();
    let mut latin = FontCache::new(&[&serif]).unwrap();
    let ligature = latin.line("ffi", 27, 0).unwrap();
    assert!(ligature.glyphs.len() < 3);
    assert_eq!(ligature.carets.len(), 4);
    let same_run = cache.line("ع—ع", 27, 0).unwrap();
    assert!(same_run.glyphs.iter().all(|g| g.rtl));
    assert!(same_run.glyphs.iter().any(|g| g.face == 0));
    assert!(same_run.glyphs.iter().any(|g| g.face == 1));
}
