use core::sync::atomic::{AtomicU64 as Cell, Ordering::Relaxed};
use sunlight_ipc::{debug_log, IpcMsg};

static ROWS: [[Cell; 30]; 2048] = [const { [const { Cell::new(0) }; 30] }; 2048];
static NEXT: Cell = Cell::new(0);
static WORK: [Cell; 9] = [const { Cell::new(0) }; 9];
// Per-message occlusion details share the existing bounded export window.
const OCCLUSION_FIELDS: usize = 24;
type OcclusionRow = [Cell; OCCLUSION_FIELDS];
static OCCLUSION: [OcclusionRow; ROWS.len()] =
    [const { [const { Cell::new(0) }; OCCLUSION_FIELDS] }; ROWS.len()];

pub fn halo(cached: bool, candidates: u64, blends: u64, clipped: u64) {
    WORK[usize::from(!cached)].fetch_add(1, Relaxed);
    WORK[4].fetch_add(candidates, Relaxed);
    WORK[6].fetch_add(blends, Relaxed);
    WORK[7].fetch_add(clipped, Relaxed);
    occlusion_add(14, blends);
}

pub fn geometry(cached: bool, stores: u64, clipped: u64) {
    WORK[2 + usize::from(!cached)].fetch_add(1, Relaxed);
    WORK[5].fetch_add(stores, Relaxed);
    WORK[7].fetch_add(clipped, Relaxed);
    occlusion_add(15, stores);
}

fn occlusion_row() -> Option<&'static OcclusionRow> {
    OCCLUSION.get(NEXT.load(Relaxed).wrapping_sub(1) as usize)
}

fn occlusion_add(field: usize, value: u64) {
    if let Some(row) = occlusion_row() {
        row[field].fetch_add(value, Relaxed);
    }
}

pub(super) fn application_pixels(pixels: u64) {
    occlusion_add(16, pixels);
}

pub(super) fn occlusion_plan(
    stats: &super::occlusion::Stats,
    visited: u64,
    draws: usize,
    remaining: usize,
) {
    if let Some(row) = occlusion_row() {
        for (cell, value) in row.iter().skip(2).zip([
            visited, stats.skipped, stats.clipped, stats.opaque_area,
            draws as u64, remaining as u64, stats.unknown_opacity, stats.unknown_buffer,
        ]) {
            cell.fetch_add(value, Relaxed);
        }
        row[10].fetch_max(stats.max_fragments, Relaxed);
        row[17].fetch_add(stats.avoided_footprint, Relaxed);
        if stats.opaque_area == 0 {
            row[18].fetch_add(1, Relaxed);
        }
    }
}

pub(super) fn occlusion_result(
    start: u64,
    mode: super::occlusion::Mode,
    decision: super::occlusion::Decision,
    result: &Result<Option<super::occlusion::Plan>, super::occlusion::Fallback>,
) {
    let elapsed = now().saturating_sub(start);
    occlusion_add(0, elapsed);
    if let Some(row) = occlusion_row() {
        use super::occlusion::Decision;
        if mode == super::occlusion::Mode::Adaptive {
            row[19].fetch_add(1, Relaxed);
        }
        let field = match decision {
            Decision::Attempt => 20,
            Decision::TooFewLayers => 21,
            Decision::NoOverlap => 22,
            Decision::UnprovenOpacity => 23,
        };
        row[field].fetch_add(1, Relaxed);
        if let Err(reason) = result {
            row[11].fetch_or(1 << *reason as usize, Relaxed);
            row[12].fetch_add(1, Relaxed);
        } else if matches!(result, Ok(Some(_))) {
            row[1].fetch_add(1, Relaxed);
        }
        row[13].fetch_add(1, Relaxed);
    }
}

const STAGE_TIMING: bool = match option_env!("SUNLIGHT_DISPLAY_OCCLUSION_STAGE_TIMING") {
    Some(value) => matches!(value.as_bytes(), b"1"),
    None => false,
};

#[derive(Clone, Copy)]
pub(super) enum Stage {
    Damage,
    Layers,
    Opacity,
    Coverage,
    Intersection,
    Subtraction,
    Fragmentation,
    Alpha,
}

const STAGE_FIELDS: usize = 8;
static STAGES: [[Cell; STAGE_FIELDS]; ROWS.len()] =
    [const { [const { Cell::new(0) }; STAGE_FIELDS] }; ROWS.len()];

pub(super) struct StageTimer(Option<(Stage, u64)>);

pub(super) fn stage(stage: Stage) -> StageTimer {
    StageTimer(if STAGE_TIMING && occlusion_row().is_some() {
        Some((stage, now()))
    } else {
        None
    })
}

impl Drop for StageTimer {
    fn drop(&mut self) {
        if let Some((stage, start)) = self.0 {
            if let Some(row) = STAGES.get(NEXT.load(Relaxed).wrapping_sub(1) as usize) {
                row[stage as usize].fetch_add(now().saturating_sub(start), Relaxed);
            }
        }
    }
}

pub fn window() {
    WORK[8].fetch_add(1, Relaxed);
    add(28, 1);
}

static SCENES: Cell = Cell::new(0);

pub fn scene() {
    SCENES.fetch_add(1, Relaxed);
}

pub fn now() -> u64 {
    #[cfg(not(test))]
    {
        sunlight_ipc::monotonic_now_ns().unwrap_or_default()
    }
    #[cfg(test)]
    {
        use std::sync::OnceLock;
        use std::time::Instant;
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_nanos() as u64
    }
}

pub fn add(index: usize, value: u64) {
    if let Some(row) = ROWS.get(NEXT.load(Relaxed).wrapping_sub(1) as usize) {
        row[index].fetch_add(value, Relaxed);
    }
}

pub fn start(msg: &IpcMsg) {
    let received = now();
    NEXT.fetch_add(1, Relaxed);
    add(0, msg.badge);
    add(1, msg.label);
    add(2, msg.words[0]);
    add(3, received);
}

pub fn dump() {
    let start = now();
    let work = WORK.each_ref().map(|cell| cell.swap(0, Relaxed));
    let scenes = SCENES.swap(0, Relaxed);
    debug_log(&alloc::format!("DLW scenes={scenes} {work:?}\n"));
    let count = NEXT.swap(0, Relaxed);
    debug_log(&alloc::format!("DLS count={count}\n"));
    for (index, row) in ROWS.iter().take(count as usize).enumerate() {
        let values = row.each_ref().map(|v| v.swap(0, Relaxed));
        debug_log(&alloc::format!("DLS {:?}\n", &values[..20]));
        if values[21] != 0 || values[26] != 0 {
            debug_log(&alloc::format!("DLR {} {} {} {:?}\n",
                values[0], values[1], values[2], &values[20..]));
        }
        let visibility = OCCLUSION[index].each_ref().map(|cell| cell.swap(0, Relaxed));
        if values[21] != 0 {
            debug_log(&alloc::format!("DLO {index} {visibility:?}\n"));
            if STAGE_TIMING {
                let stages = STAGES[index].each_ref().map(|cell| cell.swap(0, Relaxed));
                debug_log(&alloc::format!("DLA {index} {stages:?}\n"));
            }
        }
    }
    let elapsed = now().saturating_sub(start);
    debug_log(&alloc::format!("DLW export_ns={elapsed}\n"));
}

#[cfg(any(test, target_os = "none"))]
pub fn witness_start() {
    WORK.each_ref().iter().for_each(|cell| cell.store(0, Relaxed));
    ROWS[0].iter().for_each(|cell| cell.store(0, Relaxed));
    OCCLUSION[0].iter().for_each(|cell| cell.store(0, Relaxed));
    STAGES[0].iter().for_each(|cell| cell.store(0, Relaxed));
    NEXT.store(1, Relaxed);
}

#[cfg(any(test, target_os = "none"))]
pub(super) fn occlusion_witness() -> [u64; OCCLUSION_FIELDS] {
    OCCLUSION[0].each_ref().map(|cell| cell.load(Relaxed))
}

#[cfg(target_os = "none")]
pub(super) fn finish_replay() -> [u64; STAGE_FIELDS] {
    NEXT.store(0, Relaxed);
    WORK.each_ref().iter().for_each(|cell| cell.store(0, Relaxed));
    ROWS[0].iter().for_each(|cell| cell.store(0, Relaxed));
    OCCLUSION[0].iter().for_each(|cell| cell.store(0, Relaxed));
    STAGES[0].each_ref().map(|cell| cell.swap(0, Relaxed))
}

#[cfg(any(test, target_os = "none"))]
pub fn witness_result() -> ([u64; 9], [u64; 30]) {
    (WORK.each_ref().map(|cell| cell.load(Relaxed)),
     ROWS[0].each_ref().map(|cell| cell.load(Relaxed)))
}
