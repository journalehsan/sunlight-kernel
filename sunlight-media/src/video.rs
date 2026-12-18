//! Owned video frames and admission for complete JPEG packets.

use crate::{
    buffer::{BufferError, BufferLease, BufferPool},
    generation::{Generation, PlaybackGenerations},
    timing::Timestamp,
};
use sun_img::jpeg_frame::JpegFrame;

pub use sun_img::jpeg_frame::{
    BgraLayout, JpegFrameError, MAX_HEAP_SCRATCH_BYTES, MAX_HEIGHT, MAX_INPUT_BYTES,
    MAX_OUTPUT_BYTES, MAX_PIXELS, MAX_STRIDE, MAX_WIDTH,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PixelFormat {
    /// Top-down bytes in B, G, R, A order. Alpha is always 255.
    Bgra8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VideoError {
    Jpeg(JpegFrameError),
    Buffer(BufferError),
    Cancelled,
    StaleGeneration,
}

pub struct DecodedFrame {
    layout: BgraLayout,
    pts: Option<Timestamp>,
    storage: BufferLease,
}

impl core::fmt::Debug for DecodedFrame {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("DecodedFrame")
            .field("layout", &self.layout)
            .field("pts", &self.pts)
            .field("generation", &self.generation())
            .finish_non_exhaustive()
    }
}

impl DecodedFrame {
    pub const fn layout(&self) -> BgraLayout {
        self.layout
    }
    pub const fn pixel_format(&self) -> PixelFormat {
        PixelFormat::Bgra8
    }
    pub const fn pts(&self) -> Option<Timestamp> {
        self.pts
    }
    pub fn pixels(&self) -> &[u8] {
        self.storage.bytes()
    }
    pub fn generation(&self) -> &Generation {
        self.storage.generation()
    }
}

/// Private frame pending publication by the session owner. Dropping it
/// releases the slot, as does rejection by the session.
#[derive(Debug)]
pub struct PendingFrame(DecodedFrame);

impl PendingFrame {
    pub fn publish<R>(
        self,
        session: &mut PlaybackGenerations,
        commit: impl FnOnce(DecodedFrame) -> R,
    ) -> Result<R, VideoError> {
        let generation = self.0.generation().clone();
        session
            .publish(&generation, self.0, commit)
            .map_err(|_| VideoError::StaleGeneration)
    }
}

/// Keep one pool per playback session across generation changes. At most two
/// frames may be reserved, pending publication, or owned by consumers.
#[derive(Debug)]
pub struct VideoFramePool(BufferPool);

impl Default for VideoFramePool {
    fn default() -> Self {
        Self(BufferPool::new(MAX_OUTPUT_BYTES).expect("valid frame capacity"))
    }
}

impl VideoFramePool {
    pub fn decode_mjpeg(
        &self,
        packet: &crate::avi::Packet<'_>,
    ) -> Result<PendingFrame, VideoError> {
        self.decode(
            packet.bytes,
            Some(packet.pts),
            packet.generation,
            |image, output| {
                if (image.layout().width(), image.layout().height()) != packet.dimensions {
                    return Err(JpegFrameError::InvalidDimensions);
                }
                image.decode_into(output)
            },
        )
    }

    /// Allows a session with a smaller per-frame memory budget.
    pub fn new(bytes_per_slot: usize) -> Result<Self, BufferError> {
        if bytes_per_slot > MAX_OUTPUT_BYTES {
            return Err(BufferError::Capacity);
        }
        BufferPool::new(bytes_per_slot).map(Self)
    }

    pub fn occupied(&self) -> usize {
        self.0.occupied()
    }

    /// The borrowed input must be exactly one independent JPEG. Decoding is
    /// synchronous and cannot be interrupted inside the codec. The result
    /// remains private until the current session generation publishes it.
    pub fn decode_jpeg(
        &self,
        packet: &[u8],
        pts: Option<Timestamp>,
        generation: &Generation,
    ) -> Result<PendingFrame, VideoError> {
        self.decode(packet, pts, generation, |image, output| {
            image.decode_into(output)
        })
    }

    fn decode(
        &self,
        packet: &[u8],
        pts: Option<Timestamp>,
        generation: &Generation,
        decode: impl FnOnce(&JpegFrame<'_>, &mut [u8]) -> Result<(), JpegFrameError>,
    ) -> Result<PendingFrame, VideoError> {
        fn current(generation: &Generation) -> Result<(), VideoError> {
            if generation.is_cancelled() {
                Err(VideoError::Cancelled)
            } else {
                Ok(())
            }
        }
        current(generation)?;
        let jpeg = JpegFrame::inspect(packet).map_err(VideoError::Jpeg)?;
        let layout = jpeg.layout();
        current(generation)?;
        let mut storage = self
            .0
            .acquire(generation, layout.bytes())
            .map_err(|error| {
                if error == BufferError::Cancelled {
                    VideoError::Cancelled
                } else {
                    VideoError::Buffer(error)
                }
            })?;
        current(generation)?;
        let result = decode(&jpeg, storage.bytes_mut());
        current(generation)?;
        result.map_err(VideoError::Jpeg)?;
        Ok(PendingFrame(DecodedFrame {
            layout,
            pts,
            storage,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_at_codec_boundary_releases_the_reserved_frame() {
        let pool = VideoFramePool::default();
        let mut session = PlaybackGenerations::new();
        let generation = session.begin();
        let jpeg = include_bytes!("../../sun-img/tests/fixtures/baseline.jpg");
        let result = pool.decode(jpeg, None, &generation, |prepared, output| {
            assert_eq!(pool.occupied(), 1);
            session.begin();
            prepared.decode_into(output)
        });
        assert_eq!(result.unwrap_err(), VideoError::Cancelled);
        assert_eq!(pool.occupied(), 0);
    }
}
