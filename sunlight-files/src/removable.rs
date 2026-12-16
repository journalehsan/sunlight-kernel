use super::*;
use sunlight_ipc::storage as api;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Device {
    source: u64,
    bytes: u64,
    mount: Option<u64>,
    protected: bool,
}

fn query(op: u64, index: usize, row: &mut [u8; api::MOUNT_RECORD_SIZE]) -> Result<bool, ()> {
    match unsafe {
        libc::sys::syscall3(
            sunlight_ipc::SunlightSyscall::StorageCtl as u64,
            op,
            index as u64,
            row.as_mut_ptr() as u64,
        )
    } {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(()),
    }
}

fn scan() -> Result<Option<Device>, ()> {
    snapshot(query)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(source: u64, mounted: u64) -> Result<Option<Device>, ()> {
        snapshot(|op, index, row| {
            if index != 0 {
                return Ok(false);
            }
            if op == api::INVENTORY {
                for (slot, value) in row
                    .chunks_exact_mut(8)
                    .zip([source, 0, 0, 131072, 17, 0, 0, 512])
                {
                    slot.copy_from_slice(&value.to_le_bytes());
                }
            } else {
                *row = api::mount_record(99, mounted, false, "/mnt").unwrap();
            }
            Ok(true)
        })
    }

    #[test]
    fn volume_status_fences_actions_and_rejects_replacement() {
        use libc::volume_access::{State, Status};
        let mut app = FilesApp::new();
        app.state.current_path = PathBuf::from_str("/mnt/folder").unwrap();
        app.state.view_mode = ViewMode::Directory;
        app.media.device = sample(7, 7).unwrap();
        app.media.device.as_mut().unwrap().mount = api::service_mount_id(1, 3);
        for (state, label) in [
            (State::Restricted, "Writable volume · No app write grant"),
            (State::ReadOnly, "Read-only volume"),
            (State::Uncertain, "Volume quarantined"),
            (State::Stale, "Access unavailable"),
        ] {
            app.media.access = Some(Status::observation(1, 3, state));
            assert_eq!(app.media.permission(|en, _| en), label);
            assert_ne!(app.media.permission(|_, fa| fa), label);
            for item in [ContextMenuItem::Paste, ContextMenuItem::Cut,
                ContextMenuItem::NewTextFile, ContextMenuItem::NewFolder] {
                assert!(app.disabled(item));
            }
            assert!(!app.disabled(ContextMenuItem::Copy));
            assert!(app.create_item(true) && app.paste_from_clipboard());
        }
        app.media.access = Some(Status::observation(1, 3, State::ReadOnly));
        let render = |theme: &Theme, translate| {
            let mut pixels = alloc::vec![0; 640 * 40];
            let mut canvas = Canvas::new(&mut pixels, 640, 640, 40);
            app.draw_permission(&mut canvas, theme, Rect::new(0, 0, 640, 40), translate);
            assert!(pixels.iter().any(|pixel| *pixel != 0));
            pixels
        };
        for theme in [Theme::sunlight_light(), Theme::sunlight_dark()] {
            let persian = render(&theme, |_, fa| fa);
            assert_eq!(app.media.permission(|_, fa| fa), "درایو فقط خواندنی است");
            let mut missing = alloc::vec![0; 640 * 40];
            sf_right(
                &mut Canvas::new(&mut missing, 640, 640, 40),
                Rect::new(0, 0, 640, 40),
                "????? ??? ??????? ???",
                &TextStyle::new(FontRole::UiSmall, theme.text),
                12,
            );
            assert!(persian != missing, "Persian rendered as question marks");
            assert!(persian.chunks(640).all(|row| row[..320].iter().all(|p| *p == 0)));
            assert_ne!(render(&theme, |en, _| en), persian);
        }
        app.media.device.as_mut().unwrap().mount = api::service_mount_id(2, 3);
        assert_eq!(app.media.permission(|en, _| en), "Access unavailable");
        app.media.device.as_mut().unwrap().protected = true;
        assert_eq!(app.media.permission(|en, _| en), "Protected volume");
    }

    #[test]
    fn replacement_does_not_inherit_previous_mount() {
        let first = sample(7, 7).unwrap().unwrap();
        assert_eq!(first.mount, Some(99));
        assert_eq!(first.bytes, 64 << 20);
        let replacement = sample(8, 7).unwrap().unwrap();
        assert_eq!(replacement.mount, None);
        assert!(replacement.protected);
    }

    fn open_menu(app: &mut FilesApp) {
        app.ensure_layout();
        let sidebar = app.body_layout().0;
        let row = FilesApp::sidebar_item_rect(sidebar, 11);
        app.sidebar_scroll.offset_y = row.y - sidebar.y - 60;
        assert!(app.handle_right_click(row.x + 5, sidebar.y + 65));
    }

    #[test]
    fn format_requires_current_device() {
        let mut app = FilesApp::new();
        open_menu(&mut app);
        assert!(app.context_menu.is_none());
        app.media.device = sample(7, 7).unwrap();
        open_menu(&mut app);
        app.media.device = sample(8, 7).unwrap();
        app.activate_context_menu_item(ContextMenuItem::Format);
        assert!(!app.media.format_open);
        app.media.unavailable = true;
        open_menu(&mut app);
        assert!(app.context_menu.is_none());
    }

    #[test]
    fn format_is_modal_and_cancel_only() {
        let mut app = FilesApp::new();
        for mounted in [7, 8] {
            app.media.device = sample(7, mounted).unwrap();
            open_menu(&mut app);
            let menu = app.context_menu.unwrap();
            assert!(matches!(
                FilesApp::context_menu_items(menu.target),
                [ContextMenuItem::Format]
            ));
            let item = menu.item_rect(0);
            app.update(Event::Click {
                x: item.x + 2,
                y: item.y + 2,
            });
            assert!(app.media.format_open);
            assert_eq!(app.media.label(11), "USB 7 · 64 MiB");
            let cancel = app.format_cancel();
            let card = app.format_card();
            for (x, y) in [
                (cancel.x - 100, cancel.y + 3),
                (card.x + 200, card.y + 90),
                (card.x + 22, card.y + 215),
                (card.right() - 90, card.y + 212),
            ] {
                assert!(!app.update(Event::Click { x, y }));
            }
            assert!(!app.update(Event::Key('\n')));
            assert!(app.media.format_open && app.media.pending.is_none());
            if mounted == 7 {
                app.update(Event::Click {
                    x: cancel.x + 2,
                    y: cancel.y + 2,
                });
            } else {
                app.update(Event::KeyPress {
                    keycode: 1,
                    pressed: true,
                    ctrl: false,
                    shift: false,
                    alt: false,
                    extended: false,
                    super_key: false,
                });
            }
            assert!(!app.media.format_open);
        }
    }

    #[test]
    fn format_paints_both_locales_and_themes() {
        let mut app = FilesApp::new();
        app.media.device = sample(7, 7).unwrap();
        let render = |theme: Theme, translate| {
            let mut pixels = alloc::vec![0;960*620];
            let mut canvas = Canvas::new(&mut pixels, 960, 960, 620);
            app.draw_format(&mut canvas, &theme, translate);
            let card = app.format_card();
            for (i, pixel) in pixels.iter().enumerate() {
                if *pixel != 0 {
                    assert!(
                        card.contains(sunlight_ui::Point::new((i % 960) as i32, (i / 960) as i32))
                    );
                }
            }
            pixels
        };
        for theme in [Theme::sunlight_light(), Theme::sunlight_dark()] {
            assert!(render(theme.clone(), |en, _| en) != render(theme, |_, fa| fa));
        }
    }

    #[test]
    fn failure_is_not_absence() {
        assert_eq!(snapshot(|_, _, _| Err(())), Err(()));
        assert_eq!(snapshot(|_, _, _| Ok(false)), Ok(None));
    }
}

fn snapshot(
    mut read: impl FnMut(u64, usize, &mut [u8; api::MOUNT_RECORD_SIZE]) -> Result<bool, ()>,
) -> Result<Option<Device>, ()> {
    let mut row = [0; api::MOUNT_RECORD_SIZE];
    let word = |row: &[u8], i: usize| u64::from_le_bytes(row[i * 8..i * 8 + 8].try_into().unwrap());
    let mut found = None;
    for index in 0..=api::MAX_DEVICES {
        if !read(api::INVENTORY, index, &mut row)? {
            break;
        }
        if index == api::MAX_DEVICES {
            return Err(());
        }
        if word(&row, 4) == 17 && word(&row, 1) == 0 {
            let source = word(&row, 0);
            if found.is_some() || source == 0 {
                return Err(());
            }
            found = Some(Device {
                source,
                bytes: word(&row, 3).checked_mul(word(&row, 7)).ok_or(())?,
                mount: None,
                protected: false,
            });
        }
    }
    let Some(mut device) = found else {
        return Ok(None);
    };
    for index in 0..=api::MAX_DEVICES {
        if !read(api::INVENTORY_MOUNTS, index, &mut row)? {
            return Ok(Some(device));
        }
        let target = word(&row, 3) == 4 && &row[32..36] == b"/mnt";
        if word(&row, 1) == device.source {
            if !target || device.mount.is_some() || word(&row, 0) == 0 {
                return Err(());
            }
            device.mount = Some(word(&row, 0));
            device.protected = word(&row, 2) != 0;
        } else if target {
            device.protected = true
        }
    }
    Err(())
}

#[derive(Default)]
pub(super) struct Media {
    access: Option<libc::volume_access::Status>,
    pub(super) format_open: bool,
    device: Option<Device>,
    unavailable: bool,
    pending: Option<(u64, Device)>,
    next: u64,
}

pub(super) fn has_persian(text: &str) -> bool {
    text.chars().any(|ch| ('\u{0600}'..='\u{06ff}').contains(&ch))
}

pub(super) fn tr(en: &'static str, fa: &'static str) -> &'static str {
    if [b"LC_ALL" as &[u8], b"LC_MESSAGES", b"LANG"]
        .iter()
        .filter_map(|key| env::getenv(key))
        .find(|value| !value.is_empty())
        .is_some_and(|value| value.starts_with("fa"))
    {
        fa
    } else {
        en
    }
}

impl Media {
    pub(super) fn permission(&self, translate: fn(&'static str, &'static str) -> &'static str) -> &'static str {
        use libc::volume_access::State;
        let unavailable = translate("Access unavailable", "دسترسی نامشخص است");
        let Some(device) = self.device.filter(|_| !self.unavailable) else { return unavailable };
        if device.protected { return translate("Protected volume", "درایو محافظت‌شده"); }
        let Some(status) = self.access.filter(|status| {
            device.mount.is_some() && api::service_mount_id(status.epoch, status.publication) == device.mount
        }) else { return unavailable };
        match status.state {
            State::ReadOnly => translate("Read-only volume", "درایو فقط خواندنی است"),
            State::Restricted if status.mode == 2 => translate(
                "Writable volume · No app write grant", "درایو نوشتنی است؛ برنامه مجوز نوشتن ندارد"),
            State::Restricted => translate("Protected volume", "درایو محافظت‌شده"),
            State::Uncertain => translate("Volume quarantined", "درایو قرنطینه شده است"),
            State::Busy => translate("Volume busy", "درایو مشغول است"),
            _ => unavailable,
        }
    }

    pub(super) fn source(&self) -> Option<u64> {
        self.device.filter(|_| !self.unavailable).map(|d| d.source)
    }

    pub(super) fn label(&self, index: usize) -> String {
        if self.device.is_none() && index != 11 {
            return String::new();
        }
        if self.unavailable {
            return tr("Unavailable", "در دسترس نیست").into();
        }
        let Some(device) = self.device else {
            return tr("No USB device", "دستگاهی متصل نیست").into();
        };
        match index {
            11 => format!("USB {} · {} MiB", device.source, device.bytes / 1048576),
            12 if device.mount.is_some() => tr("Open /mnt", "باز کردن \u{200e}/mnt").into(),
            12 => tr("Not mounted", "متصل نشده").into(),
            _ if self.pending.is_some() => tr("Working…", "در حال انجام").into(),
            _ if device.protected => tr("Unavailable", "در دسترس نیست").into(),
            _ if device.mount.is_some() => tr("Unmount", "جدا کردن").into(),
            _ => tr("Mount", "اتصال").into(),
        }
    }
}

impl FilesApp {
    pub(super) fn draw_persian(
        &self,
        canvas: &mut Canvas,
        text: &str,
        rect: Rect,
        color: sunlight_ui::theme::Color,
    ) -> bool {
        use sun_font::advanced::{FontCache, SizedFont};
        if !has_persian(text) {
            return false;
        }
        let fonts = self.localized_fonts.get_or_init(|| {
            core::cell::RefCell::new(
                FontCache::new(&[
                    include_bytes!("../../docs/fonts/Inter/static/Inter_18pt-Regular.ttf"),
                    include_bytes!("../../sunlight-clipman/fonts/NotoNaskhArabic-Regular.ttf"),
                ])
                .expect("bundled Files fonts"),
            )
        });
        let font = SizedFont::new(fonts, 15, 0).expect("Files label size");
        let x = rect.right() - 12 - font.measure_w(text) as i32;
        font.draw_vcenter(canvas, text, x, rect.y, rect.h, color);
        true
    }

    pub(super) fn draw_permission(
        &self, canvas: &mut Canvas, theme: &Theme, rect: Rect,
        translate: fn(&'static str, &'static str) -> &'static str,
    ) {
        let label = self.media.permission(translate);
        let style = TextStyle::new(FontRole::UiSmall, theme.text);
        if !self.draw_persian(canvas, label, rect, theme.text) {
            sf_vcenter(canvas, label, rect.x + 12, rect.y, rect.h, &style);
        }
    }

    pub(super) fn on_volume(&self) -> bool {
        let path = self.state.current_path.as_str();
        self.state.view_mode == ViewMode::Directory && (path == "/mnt" || path.starts_with("/mnt/"))
    }

    pub(super) fn disabled(&self, item: ContextMenuItem) -> bool {
        self.on_volume() && matches!(item, ContextMenuItem::Cut | ContextMenuItem::Paste
            | ContextMenuItem::NewFolder | ContextMenuItem::NewTextFile)
    }

    pub(super) fn poll_media(&mut self, force: bool) -> bool {
        let now = monotonic_millis();
        if !force && now < self.media.next {
            return false;
        }
        self.media.next = now
            + if self.media.pending.is_some() {
                150
            } else {
                1000
            };
        let status = self
            .media
            .pending
            .and_then(|(pid, old)| match libc::try_waitpid(pid) {
                Ok(None) => None,
                other => Some((old, other.ok().flatten())),
            });
        let result = scan();
        let previous = self.media.device;
        let changed = result
            != if self.media.unavailable {
                Err(())
            } else {
                Ok(previous)
            };
        self.media.unavailable = result.is_err();
        self.media.device = result.ok().flatten();
        let old_access = self.media.access;
        self.media.access = self.media.device.and_then(|device| device.mount)
            .and_then(|_| libc::volume_access::query("/mnt", false));
        let changed = changed || old_access != self.media.access;
        if changed {
            self.media.format_open = false;
            if matches!(
                self.context_menu,
                Some(ContextMenu {
                    target: ContextTarget::Usb(_),
                    ..
                })
            ) {
                self.context_menu = None;
            }
            debug_log(&format!("[FILES] USB {:?}\n", result));
            self.set_status("");
            let path = self.state.current_path.as_str();
            if previous.is_some() && (path == "/mnt" || path.starts_with("/mnt/")) {
                self.state.entry_count = 0;
                self.state.show_home();
                self.context_menu = None;
                self.properties = None;
                self.last_clicked_row = None;
                self.filename_tooltip = None;
                self.thumbnails.request(None);
                self.set_status_error(tr("USB volume unavailable", "درایو در دسترس نیست"));
            }
        }
        if let Some((old, exit)) = status {
            self.media.pending = None;
            let confirmed = self.media.device.is_some_and(|new| {
                old.source == new.source && old.mount.is_some() != new.mount.is_some()
            });
            if exit == Some(0) && confirmed {
                self.set_status(if old.mount.is_some() {
                    tr("Unmounted", "جدا شد")
                } else {
                    tr("Mounted", "متصل شد")
                });
            } else {
                self.set_status_error(tr(
                    "USB operation unconfirmed: busy, denied or unavailable",
                    "عملیات تأیید نشد؛ مشغول یا دسترسی محدود",
                ));
            }
        }
        changed || status.is_some()
    }

    pub(super) fn media_click(&mut self, index: usize) -> bool {
        if self.poll_media(true) || self.media.pending.is_some() {
            return true;
        }
        let Some(device) = self.media.device else {
            return true;
        };
        if index == 11 {
            let state = if device.mount.is_none() {
                tr("Not mounted", "متصل نشده")
            } else {
                self.media.permission(tr)
            };
            self.set_status(&format!(
                "USB {} · {} bytes · {}",
                device.source, device.bytes, state
            ));
        } else if index == 12 {
            if device.mount.is_some() {
                self.set_status("");
                self.state.navigate_to(PathBuf::from_str("/mnt").unwrap());
            }
        } else if !device.protected {
            let id = format!("{}", device.mount.unwrap_or(device.source));
            let result = if device.mount.is_some() {
                libc::spawn(
                    b"/bin/storagectl",
                    &[b"storagectl", b"unmount", id.as_bytes()],
                    None,
                )
            } else {
                libc::spawn(
                    b"/bin/storagectl",
                    &[b"storagectl", b"mount", id.as_bytes(), b"/mnt"],
                    None,
                )
            };
            match result {
                Ok(pid) => {
                    self.media.pending = Some((pid, device));
                    self.set_status(tr("Working…", "در حال انجام"));
                }
                Err(_) => self.set_status_error(tr(
                    "Cannot start storagectl",
                    "اجرای ابزار ذخیره‌سازی ممکن نیست",
                )),
            }
        }
        true
    }
}

impl FilesApp {
    fn format_card(&self) -> Rect {
        let bounds = self.client_bounds;
        let w = bounds.w.min(440);
        Rect::new(
            bounds.x + ((bounds.w - w) / 2) as i32,
            bounds.y + (bounds.h.saturating_sub(360) / 2) as i32,
            w,
            360,
        )
    }

    pub(super) fn format_cancel(&self) -> Rect {
        let card = self.format_card();
        Rect::new(card.right() - 116, card.bottom() - 48, 96, 32)
    }

    pub(super) fn draw_format(
        &self,
        canvas: &mut Canvas,
        theme: &Theme,
        translate: fn(&'static str, &'static str) -> &'static str,
    ) {
        let card = self.format_card();
        canvas.fill_rounded_rect_with_border(card, RADIUS, theme.panel, theme.accent, 2);
        let x = card.x + 20;
        let y = card.y;
        let label = |canvas: &mut Canvas, text: &str, top, color| {
            sf_vcenter(
                canvas,
                text,
                x,
                y + top,
                28,
                &TextStyle::new(FontRole::UiSmall, color),
            );
        };
        sf_draw(
            canvas,
            translate("Format", "قالب‌بندی"),
            x,
            y + 14,
            &TextStyle::new(FontRole::UiMedium, theme.accent),
        );
        label(canvas, &self.media.label(11), 40, theme.text);
        canvas.hline(x, y + 72, card.w.saturating_sub(40), theme.border);

        // Inventory supplies identity and capacity only. Mount support says
        // nothing about filesystem creation, geometry or valid label rules.
        for (i, name) in [
            translate("File system", "سیستم فایل"),
            translate("Allocation unit size", "اندازه واحد تخصیص"),
            translate("Volume label", "نام درایو"),
        ]
        .iter()
        .enumerate()
        {
            let top = 84 + i as i32 * 38;
            label(canvas, name, top, theme.text_dim);
            let field = Rect::new(x + 162, y + top, card.w.saturating_sub(202), 28);
            canvas.fill_rounded_rect_with_border(field, 5, theme.panel_alt, theme.border, 1);
            sf_centered(
                canvas,
                field,
                if i == 2 {
                    "—"
                } else {
                    translate("Unavailable", "در دسترس نیست")
                },
                &TextStyle::new(FontRole::UiSmall, theme.text_dim),
            );
        }
        canvas.fill_rounded_rect_with_border(
            Rect::new(x, y + 210, 16, 16),
            3,
            theme.panel_alt,
            theme.border,
            1,
        );
        sf_vcenter(
            canvas,
            translate("Quick Format", "قالب‌بندی سریع"),
            x + 24,
            y + 204,
            28,
            &TextStyle::new(FontRole::UiSmall, theme.text_dim),
        );
        draw_pill(
            canvas,
            theme,
            Rect::new(card.right() - 180, y + 202, 160, 32),
            translate("Restore defaults", "بازنشانی پیش‌فرض‌ها"),
            None,
            false,
            true,
        );
        label(
            canvas,
            translate(
                "Formatting erases all data on this drive.",
                "قالب‌بندی تمام داده‌های این درایو را پاک می‌کند.",
            ),
            244,
            theme.danger,
        );
        label(
            canvas,
            translate(
                "Storage service does not support formatting.",
                "سرویس ذخیره‌سازی از قالب‌بندی پشتیبانی نمی‌کند.",
            ),
            272,
            theme.text,
        );
        let cancel = self.format_cancel();
        draw_pill(
            canvas,
            theme,
            Rect::new(cancel.x - 106, cancel.y, 96, 32),
            translate("Start", "شروع"),
            None,
            false,
            true,
        );
        draw_pill(
            canvas,
            theme,
            cancel,
            translate("Cancel", "انصراف"),
            None,
            true,
            false,
        );
    }
}
