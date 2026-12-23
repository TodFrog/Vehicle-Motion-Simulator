//! Drawn shapes of all vehicles: the body of the 3D view and the side view of the cards. They are
//! original designs, not scans or tracings of any production vehicle, and they do not feed the vehicle
//! model.
mod body;
mod look;
mod side_view;

pub use body::Body;
pub use look::Look;
pub use side_view::{color, paint, paint_params};
