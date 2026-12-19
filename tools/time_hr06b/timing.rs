use alloc::{format, vec::Vec};
use sunlight_ipc::debug_log;

/// Keep the first 4096 samples per distribution (over a minute at 60 Hz).
#[derive(Default)]
pub struct Samples(Vec<u64>);
impl Samples {
    pub fn record(&mut self, value: u64) {
        if self.0.is_empty() {
            self.0.reserve_exact(4096);
        }
        if self.0.len() < 4096 {
            self.0.push(value);
        }
    }
    pub fn report(&mut self, name: &str) {
        self.0.sort_unstable();
        let n = self.0.len();
        if n == 0 {
            return;
        }
        let percentile = |p: usize| self.0[(n * p).div_ceil(100) - 1];
        debug_log(&format!(
            "HR06B ns {name} n={n} median={} p95={} p99={} max={}\n",
            percentile(50),
            percentile(95),
            percentile(99),
            self.0[n - 1]
        ));
    }
}
