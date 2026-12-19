//! # sunlight-ui
//!
//! SunlightOS widget toolkit — framebuffer-native, zero-alloc, no_std compatible.
//!
//! ## Usage
//!
//! ```
//! use sunlight_ui::{Theme, Canvas, widgets::*};
//! use sunlight_ui::geom::Rect;
//!
//! // 1. Pick (or load) a theme — one change repaints every widget.
//! let theme = Theme::sunlight_dark();
//!
//! // 2. Wrap your framebuffer.
//! let mut fb_pixels = [0; 100 * 40];
//! let mut canvas = Canvas::new(&mut fb_pixels, 100, 100, 40);
//!
//! // 3. Draw widgets.
//! let btn = Button::new(Rect::new(10, 10, 80, 24), "Launch");
//! btn.draw(&mut canvas, &theme);
//! ```
//!
//! ## Theming
//!
//! All color references go through [`Theme`]. To add a new theme, construct
//! a `Theme` literal and pass it to your draw calls — no widget code changes.

#![cfg_attr(not(test), no_std)]

extern crate alloc;
#[cfg(feature = "svg")]
extern crate std;

pub mod draw;
pub mod damage;
pub mod event;
pub mod font;
pub mod geom;
pub mod horizon;
pub mod image;
pub mod layout;
pub mod material;
pub mod paint;
pub mod scroll;
pub mod theme;
pub mod widgets;

// Application framework (requires the "app" feature + sunlight-ipc)
#[cfg(feature = "app")]
pub mod app;
#[cfg(feature = "app")]
pub mod clipboard;

// Top-level re-exports for convenience
pub use event::{Event, WindowEvent};
pub use font::{UiGlyph, UiSymbol, VecText};
pub use geom::{Point, Rect, Size};
pub use horizon::{
    HorizonControl, HorizonControlState, HorizonLayout, HorizonMetrics, HorizonPalette,
};
pub use layout::{
    distribute_axis, Arrange, AxisRequirement, AxisSizing, Column, GridColIter, GridRow, HBox,
    LayoutBox, LayoutConstraints, LayoutError, LayoutInvalidation, LayoutPadding, Measure, Row,
    Sizing, Spacer, VBox, MAX_LINEAR_CHILDREN,
};
pub use material::{
    DecorationGeometry, Material, MaterialKind, MaterialPalette, ReadabilityRole, SurfaceRole,
};
pub use paint::Canvas;
pub use scroll::{draw_scrollbar, hit_test_scrollbar, ScrollPolicy, ScrollState, SCROLLBAR_WIDTH};
pub use theme::{ChromeRoles, Color, Theme};

#[cfg(feature = "app")]
pub use app::{
    request_close, set_client_cursor, App, CursorShape, EventPollCounters, Window, WindowConfig,
    WindowDecoration, WindowMaterial, MAX_DESKTOP_OVERLAYS,
};

#[cfg(feature = "deadline-clock")]
pub mod deadline;
