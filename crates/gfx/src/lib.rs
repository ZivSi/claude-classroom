//! A small software renderer. A `Canvas` only records what is drawn. `Surface::finish` then finds
//! out which tiles of the screen changed since the last frame, and paints only those.
// `max` with `min`, and comparing with `!`, also deal with what is not a number: `clamp` would pass it on.
#![allow(clippy::manual_clamp, clippy::neg_cmp_op_on_partial_ord)]
#![allow(clippy::needless_range_loop, clippy::chunks_exact_to_as_chunks)] // Rows of tiles and pixels are easier to read so

mod cache;
mod canvas;
mod clock;
mod font;
#[cfg(any(target_arch = "x86_64", all(target_arch = "wasm32", target_feature = "simd128")))]
mod four;
mod geom;
#[cfg(windows)]
pub mod late;
mod layout;
mod paint;
mod path;
mod picture;
mod pool;
mod raster;
mod surface;
mod system;
mod text;
#[cfg(any(target_family = "wasm", test))]
mod trace;

pub use canvas::Canvas;
pub use clock::Instant;
pub use geom::{between, Brush, Color, Gradient, Matrix, Pen, PixelRect, Point, Rect, Size};
pub use path::{Geometry, PathBuilder};
pub use picture::Picture;
pub use surface::Surface;
pub use text::{Align, Text, Weight};
