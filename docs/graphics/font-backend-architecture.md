# SUNLIGHT-FONT-01: two font paths in native userspace

The FONT-01 report below is historical. For the follow-up implementation, see [SUNLIGHT-FONT-02](#sunlight-font-02).

Keep MiniType as the default. The optional `sun-font/advanced` module shaped and rasterized text in a native desktop window. Do not switch ordinary widgets to it yet: registering just three faces took 1.84 seconds in the guest. The [guest scanout](font-backend-guest.png) was captured with QMP after the desktop Run dialog launched the native ELF from an isolated FAT image. No desktop package, kernel, font installation or Helios fixture was changed.

## Existing implementation

There is **no MiniType crate or upstream version** in Cargo.lock. The MIT-licensed workspace crate `sun-font` (0.2.10064-alpha.2 at inspection) implements the MTF1/MTF2 reader, resolver and painter. Its build script loads TrueType through fontdue 0.7.3 (MIT/Apache-2.0/Zlib), rasterizes indexed outlines at fixed sizes and uses Rustybuzz 0.10.0 (MIT) to resolve supported emoji sequences offline. See [build.rs](../../sun-font/build.rs), [runtime](../../sun-font/src/lib.rs) and the [format and role inventory](../MINITYPE_FONTS.md). A CLI suggestion in the generator is not a linked runtime dependency.

Inter supplies UI weights/styles, Fira Code supplies mono, host Noto Serif supplies serif, Material Icons provides symbols and OpenMoji Black supplies monochrome emoji. Text coverage is an explicit build-script list. MTF2 can encode sparse mappings, sequence mappings and per-glyph alpha masks. The integration fixes role sizes, the repertoire, integer advances, the 16-scalar sequence limit and fallback order. The runtime resolves a cluster, including emoji sequences/variation controls or missing text, then uses the same advance for drawing and measurement. Height and ascent come from the font header; bearings place the ink relative to the baseline. Immutable embedded masks are the cache: no eviction, dynamic outline loading or heap allocation during text measurement/paint. Missing OpenType tables, scalable outlines and contextual positioning cannot be recovered from an MTF mask. Adding more codepoints alone cannot implement Persian shaping.

| Consumer | Live path |
|---|---|
| Kernel panic / early output | Fixed bitmap; no dependency on the desktop engine. |
| TTY/login and terminal grids | `sunlight-tui/src/fontatlas.rs` has a separate embedded Inter/Fira atlas, cell metrics and bitmap fallback in `font.rs`. Preserve fixed grid semantics. |
| Toolkit and desktop | `sunlight-ui` accepts injected `VecText` and also has a bitmap Canvas painter. `sun-font::VecFont` implements the toolkit contract. A reverse crate dependency would form a cycle. Display, Vortex, Control Panel, Dialog, Runner, Tasks, UAC and graphical Terminal link sun-font. |
| Applications linking sun-font | API Lab, Bench, Calculator, Calendar, Chronos, Devices, Docview, Edit, Emoji Picker, Empires, Files, Light Lens, Reminders, Silicon Echoes, Voice Recorder, Welcome, Widget Gallery, Writer, Wise Owl Console, Melody Mina and Rappid Rabbit. An application dependency establishes availability, not that every label uses it. |
| Browser | Rappid Rabbit uses native text for chrome and DocumentCanvas generic family selection for document text. The resolver maps CSS family preferences onto available native roles. |
| PDF | Docview chrome is separate from document pixels. `sunlight-docserv/Cargo.toml` opts Hayro 0.8.0 into embedded fonts and CMaps with defaults disabled on its native path. The Hayro probe lock includes two read-fonts/skrifa generations. PDF encodings, CID mapping, embedded/subset faces, standard-font substitution and PDF text placement stay with Hayro. |

The RAMFS inventory at `sunlight-fs/src/ramfs.rs` installs MTFs under `/usr/share/sunlightos/fonts/minitype` and a raw Material Symbols font under `/usr/share/fonts/material-symbols`. Build-host `docs/fonts` and `/usr/share/fonts/noto` are **not** guest font directories. No general native per-user font discovery path was identified. Propose explicit registration from authorized user-selected files or a user's own `.local/share/fonts`; do not enumerate other homes. Helios Qt's qualification disk has its own Liberation Sans resource. Do not assume a particular host, guest or Qt search path is populated.

## Dependency decision

The following versions were inspected in the crates.io index and release API. Download sizes are compressed **single crate** bytes, not transitive cost or linked code size. All six had published releases in 2026; release activity does not qualify a native target.

| Candidate | License; bytes | Compatibility and decision |
|---|---|---|
| read-fonts 0.47.0 | MIT/Apache; 938260 | Fontations table reader, Rust 1.85. Disable default std. Share this version under the shaper and outline provider rather than passing parser objects across APIs. |
| skrifa 0.50.0 | MIT/Apache; 350239 | Same read-fonts generation; libm option. Metrics, variations and outline extraction, not a complete alpha-mask painter. |
| HarfRust 0.16.2 | MIT; 432000 | Uses read-fonts 0.47; libm path without std. OpenType run shaping; needs bidi, script itemization and fallback above it. |
| Parley 0.14.0 | MIT/Apache; 140030 | Rust 1.96; layout and editing candidate, libm through parley_engine and Fontique. Evaluate caret affinity and cluster fallback before replacing hand-written prototype logic. |
| Fontique 0.14.0 | MIT/Apache; 64755 | Rust 1.96; system discovery default pulls platform dependencies. Disable system/defaults and supply font blobs; catalog ownership belongs to the app. |
| Swash 0.2.10 | MIT/Apache; 238263 | With defaults off select libm, scale, render; carries zeno/yazi and restricts skrifa to at most 0.44. This would duplicate the newer Fontations stack. Prefer a mask rasterizer consuming skrifa outlines when evaluating that stack. |

For the experiment, reuse the already locked Rustybuzz and fontdue versions with unicode-bidi 0.3.18 (hardcoded data). These run with alloc and without system discovery. Rustybuzz and fontdue use different ttf-parser generations: acceptable for this comparison, not a reason to standardize on both. Only this combination was linked and run on the native target. A production selection should first cross-build the aligned HarfRust/skrifa stack and measure face registration, resident bytes and binary size against this baseline.

## Backend contracts and limits

* A registered face is process-local. The prototype borrows the exact bytes opened through normal filesystem access and holds a raster object for face index zero. Glyph IDs identify a glyph only within that face. A production face key must also distinguish collection index, generation, variation coordinates and synthetic styling. Dropping the face releases its parsed state; no global registry, IPC or ring-0 parser.
* Layout takes one logical UTF-8 line, a prioritized face slice and integral ppem. Retain the same ordered faces until painting completes. Positions and advances are fractional pixels, x increases rightward, y offset is positive upward. Place a bitmap at baseline minus y offset, bitmap height and ymin. Measure from the shaped advances, not ink bounds. Define ascent/descent/line gap per sized face before adding multi-line layout.
* The prototype orders directional runs with Unicode bidi, shapes their logical substrings, and records each glyph's absolute UTF-8 cluster start and direction. A run can fall back as a whole. Production must itemize scripts within directional runs, preserve grapheme/joining context during fallback, expose missing coverage, and keep byte ranges and visual caret affinity. A cluster can cover several scalars or glyphs. The screenshot's caret is a measured **visual line end**; arbitrary editing and interior ligature carets are not qualified.
* Both painters currently retain zero bytes of **mutable glyph cache**. For an optional process-local LRU, key by face generation, glyph, ppem, subpixel phase, render mode and variations. Budget both mask bytes and entry overhead, reject oversize entries, evict before inserting, invalidate on face removal, and release all entries on application shutdown. The prototype deliberately measures uncached rasterization. Parsed fontdue geometry and transient run/mask allocations are separate costs.
* Production registration should accept only bounded reads from authorized VFS descriptors; impose decoded geometry and total face budgets as well as input-size limits. The probe bounds input per face, text length and ppem; it is not qualified for arbitrary untrusted fonts. Share original licensed bytes and a manifest (family, face index, version, digest, license and source), not mutable parser state. Native apps register those bytes; Hayro may request only external fallback through its existing interpreter boundary. Qt/GTK keep their own font engines and discover the same authorized files through their own configuration. Inter/Fira/Noto redistribution requires their OFL notices; keep Material and OpenMoji attribution/derivative notices with their respective assets. The test copies no new fonts into production.

## Measurements and reproduction

Single host release run, 500 iterations per warm workload; 720×260 software canvas, 13 px. MiniType measures its supported representation of the mixed text, not typographically equivalent output. Font loading times exclude I/O. First measurement and registration are different operations.

| Metric | MiniType host | Advanced host | Advanced native guest |
|---|---:|---:|---:|
| First measurement / three-face registration | 17.6 µs | 24.9 ms | 1.84 s |
| Warm Latin label measurement/layout | 5.92 µs | 10.29 µs | 320 µs |
| Mixed bidi line measurement/layout | 13.51 µs | 28.13 µs | 1080 µs |
| Rasterize A | precomputed | 0.31 µs | 40 µs |
| Repeated label draw incl. layout | 5.67 µs | 23.10 µs | 660 µs |
| Host release ELF, bytes | 898056 | 1112816 | — |
| Host process high-water RSS (wait4), KiB | 9896 | 30184 | not sampled |

Guest values are aggregate elapsed guest clock / iterations, not individual glyph timestamp precision. The registered faces were Inter Regular, Noto Naskh Arabic and Inter Bold. The checked-in standalone MTFs total 827274 bytes, including 557381 bytes for the generated emoji face; neither file length nor heap reservation establishes resident pages. The binaries include only the backend paths exercised by the benchmark; these are not per-widget desktop size deltas. No guest MiniType timing or guest RSS comparison was obtained in this run.

From the workspace root, build/run `cargo run --release --target x86_64-unknown-linux-gnu -p sun-font --bin fontprobe --features std`, then use `--features std,advanced -- docs/fonts/Inter/static/Inter_18pt-Regular.ttf /usr/share/fonts/noto/NotoNaskhArabic-Regular.ttf docs/fonts/Inter/static/Inter_18pt-Bold.ttf`. Use `bash tools/build_native_std.sh build --offline --release -p sun-font --bin fontprobe --features std,window-probe` for the native ELF. Put the ELF and the three TTFs (reg.ttf, arab.ttf, bold.ttf) on a fresh FAT32 fixture. Boot the desktop ISO with that fixture as its first virtio block device, confirm its mount with `storagectl mounts`, log into Desktop and launch `/boot/fontprobe` from Run. Capture the visible window using QMP screendump. Guest timings are in the serial log. Do not attach a qualification disk.

## SUNLIGHT-FONT-02

MiniType remains the default. The new [guest screenshot](font-backend-02-guest.png) shows the native probe after Shift+Right, captured from QMP. The original screenshot is unchanged. The [individual timing samples](font-backend-02-samples.txt) include both host and guest. Source: [layout and editing](../../sun-font/src/advanced.rs), [cache](../../sun-font/src/advanced/cache.rs), [rasterization](../../sun-font/src/advanced/outline.rs), [probe](../../sun-font/src/bin/probe.rs).

**Initialization.** The original timer started *after* all reads. Its registration loop constructed both Rustybuzz and fontdue faces. In the instrumented guest replay, fontdue construction alone took 140, 60 and 150 ms (regular, Arabic, bold); the complete replacement three-face registration did not cross a 10 ms clock tick. Fontdue's constructor enumerates glyphs and compiles outline geometry before returning. This locates the dominant component in the replay; it does not partition the historical 1.84 s into exact sub-times or distinguish every internal stage of fontdue. The diagnostic feature `registration-baseline` enables that constructor separately from the shipping advanced backend.

The replacement registers borrowed Rustybuzz faces once and reads outlines from those same parsed faces on mask misses. There is no eager raster object or separate fallback database initialization. The ordered immutable face array is the database; metadata queries read units-per-em and glyph count. Opening each guest file was below clock resolution; reading took 190/90/160 ms. Host opens took 11.6/6.3/4.1 µs and reads 389/200/268 µs. These are first opens in a new process, not proven cold physical storage. New three-face registration including parser setup took 365 µs host, below one tick guest; warm construction and destruction from the same bytes took 113/400 µs host/guest. Reusing the catalog avoids both operations. Loading only the files requested by a widget would save I/O; no automatic font discovery or file loader was added.

**Cache contract.** One catalog accepts up to eight borrowed face blobs totalling 16 MiB. Face slots cannot be replaced; construct a new catalog to invalidate all lookups. Each of the two LRUs has 64 fixed entry slots plus a 128 KiB retained payload budget, evicts least recently used entries before insertion and bypasses oversized payloads. Accounted bytes include text, vector capacities, value headers and Rc counters; fixed queue storage and allocator overhead are additional. Caller-held Rc handles can outlive eviction. Drop application-owned handles as well as the catalog to release all allocations. The parser borrows input; the raster scratch buffer is limited to 512×512 pixels per glyph.

A layout key contains logical UTF-8, integral pixel size and the first face in the ordered fallback suffix. Direction and script are derived from text. Mask identity is catalog-local face slot, glyph ID and integral ppem. Both keys assume face index zero, default variation coordinates/features, no hinting, integer placement, unit display scale and grayscale coverage. Additional modes must extend the keys before exposure. Foreground color and baseline do not affect coverage. The repeated-label run recorded 40,000 hits/1 miss for layouts and 640,006 hits/10 misses for masks (1,520 and 1,217 retained payload bytes). MiniType uses embedded immutable masks; dynamic cache misses, rasterization and registration do not apply.

**Editing.** Visual-order caret stops carry UTF-8 offsets, including distinct positions at bidi boundaries. Hit testing selects a visual stop; visual arrows move by stop and Shift extends the logical selection. Selection maps grapheme intervals to visual spans. Glyphs retain original shaping-cluster offsets. Inside a multi-grapheme ligature the probe divides its advance evenly; these are approximate positions, not GDEF caret coordinates. The fallback pass prefers an entire script item, keeps graphemes intact and conservatively keeps joining-script items together when coverage is incomplete. No missing-glyph recovery is claimed when no single face covers such an item. The host tests exercised mixed Persian/Arabic/Latin, marks, an ffi ligature, visual order, hit testing, same-direction fallback, and eviction. The guest exercised the display and keyboard path; the screenshot does not qualify all Unicode bidi cases, multiline wrapping, IME, or every font.

**Benchmark.** Five batches of 8,000 operations; medians below in µs/op. One logical line, same 13 px request, text and software canvas; MiniType does not produce equivalent Arabic typography. Registration excludes file I/O. First operations are individual observations. Guest: same four-vCPU KVM desktop ISO and isolated writable FAT copy, with both applications using the existing 128 MiB native probe heap setting. Times below one guest tick are reported as unresolved for single operations.

| Operation | Host MiniType | Host advanced | Guest MiniType | Guest advanced |
|---|---:|---:|---:|---:|
| First measure/layout | 18.96 | 91.64 | <10 ms | <10 ms |
| Repeated uncached label layout | 6.10 | 19.52 | 5.00 | 30.00 |
| Mixed-script line layout | 16.83 | 59.49 | 16.25 | 117.50 |
| First / repeated A raster | embedded | 6.64 / 1.74 | embedded | <10 ms / 1.25 |
| Uncached layout + raster + draw | — | 40.81 | — | 81.25 |
| Repeated draw (MiniType embedded / advanced cached) | 7.49 | 10.68 | 7.50 | 10.00 |
| Advanced final blending only | — | 9.52 | — | 10.00 |
| Release probe ELF bytes | 905760 | 1139784 | 697200 | 881520 |
| Steady / peak RSS KiB | 2504 / 2504 | 5356 / 5356 | 135888 / 135888 | 136800 / 136800 |

Host memory is Linux VmRSS/VmHWM at the reporting point. Guest memory is mapped present user pages for the shared application address space, sampled via the existing telemetry reader at roughly one-second intervals. Guest peaks are **sampled maxima**, not lifetime high-water counters. Advanced was at 136068 KiB before window creation. RSS includes the probe heap, application image, sampling thread and, for the advanced window, display resources; it is not cache memory. Both backends improved over or differed from some historical measurements, so prefer the same-run 40.81 vs 10.68 µs host and 81.25 vs 10 µs guest comparisons to attributing the entire difference from FONT-01's 23.10 µs to caching.

**Reproduction and integration.** Use the FONT-01 host commands. Build the native MiniType probe with `std,native-probe`, advanced with `std,window-probe`, and add `registration-baseline` only for constructor profiling. Place separate binaries and the named TTFs on the private fixture. The probe prints raw batches. For the additional host tests set `FONT_ARABIC=/usr/share/fonts/noto/NotoNaskhArabic-Regular.ttf` and run `cargo test -p sun-font --target x86_64-unknown-linux-gnu --features advanced --test advanced -- --include-ignored`. All 12 original tests passed. The default normal dependency tree contains no Rustybuzz, fontdue, ab_glyph_rasterizer, unicode-script or unicode-bidi. The toolkit already used unicode-segmentation independently. No TTY, recovery, kernel, or Helios code was changed; a new recovery-rendering test was not run.

Start with one opt-in, application-owned rich label via toolkit injection. Keep MTF labels for ordinary UI; even cached advanced drawing remained slower on this workload. Before using this as a general editor, qualify additional script boundaries, font-specific ligature carets, missing coverage and paragraph navigation; before accepting arbitrary user fonts, qualify parser and raster resource limits independently of cache size.
