use super::*;
use sunlight_ui::app::{App, EventPollCounters};

struct Baseline {
    civil: Civil,
    cadence: Option<Cadence>,
    counters: EventPollCounters,
    callbacks: u64,
    ticks: u64,
    frames: u64,
    skipped: u64,
    loops: u64,
}

impl App for Baseline {
    fn view(&mut self, c: &mut sunlight_ui::Canvas, _: &Theme) {
        self.civil.paint(c, None);
        self.frames += 1;
    }
    fn update(&mut self, e: Event) -> bool {
        self.loops += 1;
        if matches!(e, Event::Key('q' | 'Q')) {
            sunlight_ui::app::request_close();
        }
        self.ticks += u64::from(e == Event::Tick);
        if let Some(lost) = self
            .cadence
            .as_mut()
            .and_then(|f| f.advance(monotonic_now_ns().unwrap()))
        {
            self.skipped += lost;
            self.callbacks += 1;
            return true;
        }
        false
    }
    fn poll_timeout_ms(&self) -> u64 {
        self.cadence.as_ref().map_or(200, |f| {
            f.deadline()
                .saturating_sub(monotonic_now_ns().unwrap())
                .div_ceil(1_000_000)
        })
    }
    fn event_poll_counters(&mut self, c: EventPollCounters) -> bool {
        self.counters = c;
        false
    }
    fn window_event(&mut self, _: sunlight_ui::WindowEvent) -> bool {
        true
    }
}

pub(super) fn run(mut w: Window, mode: &str, rate: u32) -> bool {
    let mut civil = Civil::default();
    civil.sample(monotonic_now_ns().unwrap());
    let now = monotonic_now_ns().unwrap();
    let epoch = if rate == 1 {
        now.saturating_sub(civil.day_ns(now) % SECOND)
    } else {
        now
    };
    let mut baseline = Baseline {
        civil,
        cadence: (rate != 0)
            .then(|| Cadence::new(epoch, rate, if rate == 24000 { 1001 } else { 1 })),
        counters: EventPollCounters::default(),
        callbacks: 0,
        ticks: 0,
        frames: 0,
        skipped: 0,
        loops: 0,
    };
    debug_log(&format!(
        "HR06B start mode={mode} legacy=true registered=true\n"
    ));
    w.run(&mut baseline);
    drop(w);
    let b = baseline;
    debug_log(&format!(
        "HR06B loops={} ticks={} callbacks={} frames={} skipped={} polls={} input={} legacy=true\n",
        b.loops,
        b.ticks,
        b.callbacks,
        b.frames,
        b.skipped,
        b.counters.display_polls,
        b.counters.events_dequeued
    ));
    true
}
