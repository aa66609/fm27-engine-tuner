//! Pure-Rust FM27 `27.2.0` `sianim` binary parser, 86-bone pose solver, 1vN simulator, and patch engine.

pub mod patch;
pub mod pose;
pub mod sianim;
pub mod sim;

pub use sim::compute_hidden_move_pool_shares;
