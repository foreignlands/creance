//! creance — assembly crate: the CLI, the workbench service, and
//! diagnostics over the layer crates.

pub mod agents;
pub mod api;
pub mod apply;
pub mod approve;
pub mod cmds;
pub mod desktop;
pub mod diagnose;
pub mod escape;
pub mod evidence;
pub mod gateopen;
pub mod lifecycle;
mod magpie;
pub mod readiness;
pub mod serve;
pub mod term;
pub mod toolchain;
mod ui_assets;
pub mod ws;

pub use creance_net;
pub use creance_proxy;
pub use creance_vm;
