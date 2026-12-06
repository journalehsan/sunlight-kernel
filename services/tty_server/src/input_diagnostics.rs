use alloc::format;
use sunlight_ipc::input_diag::{self, Status};
use sunlight_tty::console::Console;

pub struct Viewer {
    status: Status,
    pub visible: bool,
    index: u64,
    per_page: u64,
    swallowed: [bool; 4],
    auto_shown: bool,
    dirty: bool,
    refresh_at: u64,
}

impl Viewer {
    pub fn new() -> Self {
        Self {
            status: input_diag::control(input_diag::STATUS).unwrap_or_default(),
            visible: false,
            index: 0,
            per_page: 1,
            swallowed: [false; 4],
            auto_shown: false,
            dirty: false,
            refresh_at: 0,
        }
    }

    pub fn automatic(&self) -> bool {
        self.status.automatic() && !self.auto_shown
    }

    pub fn handle_key(&mut self, packed: u64, tty_active: bool) -> bool {
        if self.status.session == 0 {
            return false;
        }
        let (key, down, _, ctrl, alt, _, _) = sunlight_ipc::unpack_key_event(packed);
        if let Some(index) = (0x42..=0x44)
            .position(|code| code == key)
            .or((key == 0x57).then_some(3))
        {
            if !down && core::mem::take(&mut self.swallowed[index]) {
                return true;
            }
            if down && ctrl && alt {
                if self.swallowed[index] {
                    return true;
                }
                self.swallowed[index] = true;
                let operation = match index {
                    1 => input_diag::MARK,
                    2 => input_diag::FREEZE,
                    3 if !self.status.recording() => input_diag::START,
                    _ => input_diag::STATUS,
                };
                if let Some(status) = input_diag::control(operation) {
                    self.status = status;
                }
                if tty_active && matches!(index, 0 | 2) {
                    self.visible = true;
                    self.index = 0;
                }
                self.dirty = true;
                return true;
            }
        }
        if !self.visible {
            return false;
        }
        if down && !sunlight_ipc::is_text_commit(packed) {
            match key {
                0x01 => self.visible = false,
                0x49 => self.index = self.index.saturating_sub(self.per_page),
                0x51 => {
                    let next = self.index + self.per_page;
                    if next < self.status.records {
                        self.index = next;
                    }
                }
                0x47 => self.index = 0,
                _ => {}
            }
            self.dirty = true;
        }
        true
    }

    pub fn refresh(&mut self, now: u64, framebuffer: (u64, u32, u32, u32)) {
        if (self.automatic() || (self.visible && self.status.recording())) && now >= self.refresh_at
        {
            self.refresh_at = now.saturating_add(1000);
            if let Some(status) = input_diag::control(input_diag::STATUS) {
                self.status = status;
            }
            if self.automatic() && !self.status.recording() {
                self.auto_shown = true;
                self.visible = true;
                self.index = 0;
            }
            self.dirty = true;
        }
        if !self.visible || !core::mem::take(&mut self.dirty) {
            return;
        }

        let (address, width, height, pitch) = framebuffer;
        let (cols, rows) = sunlight_tui::terminal_dims(width, height);
        let mut grid = Console::new(cols, rows);
        grid.feed(
            format!(
                "Input diagnostics  session {}  {}  records {}  dropped {}\r\n",
                self.status.session,
                if self.status.recording() {
                    "RECORDING"
                } else {
                    "FROZEN"
                },
                self.status.records,
                self.status.dropped,
            )
            .as_bytes(),
        );
        grid.feed(b"PgUp/PgDn  Home  Esc | Ctrl+Alt+F9 mark, F10 freeze, F11 new\r\n");
        if !self.status.recording() {
            // Records are at most 255 bytes. Reserve room for wrapping and
            // keep every page boundary on a complete record.
            let record_rows = 256usize.div_ceil(cols.max(1));
            self.per_page = (rows.saturating_sub(4) / record_rows).max(1) as u64;
            let end = (self.index + self.per_page).min(self.status.records);
            grid.feed(
                format!(
                    "Photograph this page. Records {}-{} of {}\r\n",
                    self.index + 1,
                    end,
                    self.status.records
                )
                .as_bytes(),
            );
            for index in self.index..end {
                let mut bytes = [0; 256];
                if let Some(line) = input_diag::read(index, &mut bytes) {
                    grid.feed(line.as_bytes());
                    grid.feed(b"\r\n");
                } else {
                    grid.feed(b"Diagnostic record unavailable\r\n");
                }
            }
        }
        unsafe {
            sunlight_tui::render_terminal_grid_interactive(
                address as *mut u32,
                width,
                height,
                pitch,
                &[],
                0,
                cols,
                rows,
                grid.to_term_cells_with_offset(&sunlight_tui::ANSI_COLORS, 0),
                rows,
                cols,
                &[],
                &[],
                &[],
                0,
                sunlight_tui::TerminalPointerVisual::default(),
                false,
            );
        }
        super::present_tty(width, height);
    }
}
