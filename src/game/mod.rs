//! Game loop and engine coordination.

pub mod action;
mod ctrl_c;
pub mod display;
pub mod engine;
pub mod input_source;
pub mod r#loop; // `loop` is reserved keyword, need to escape with `r#`
pub mod menu_input;
pub mod mode;
pub mod record;
pub mod renderer;
pub mod session;
pub mod snapshot;
