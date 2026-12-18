//! Reusable high-level media playback for SunlightOS applications.
//!
//! Applications deal in sources, playback state, time, and bounded updates.
//! Container packets, codec details, PCM queues, and audio devices remain
//! private implementation details.

#![no_std]

extern crate alloc;

#[cfg(test)]
extern crate std;

pub mod avi;
pub mod buffer;
pub mod decoder;
pub mod error;
pub mod generation;
mod mp3;
pub mod output;
pub mod player;
mod resampler;
pub mod source;
#[cfg(any(target_os = "none", test))]
mod state;
pub mod timing;
pub mod types;
pub mod video;
pub mod video_clock;
pub mod visualization;

pub use error::{MediaError, MediaErrorKind};
pub use player::{MediaPlayer, MediaSnapshot};
pub use types::{AudioStreamInfo, MediaTime, PcmFormat, PlaybackState};
pub use visualization::{VisualizationFrame, MAX_VISUALIZATION_BINS};
