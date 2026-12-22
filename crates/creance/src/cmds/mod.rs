use creance_vm::config;
use std::path::Path;

/// The default trace check target: a plain endpoint that reports the egress IP.
pub const CHECK_URL: &str = "https://1.1.1.1/cdn-cgi/trace";
pub const CHECK_BUDGET: std::time::Duration = std::time::Duration::from_secs(25);

mod backup;
mod creation;
mod identity;
mod plugin;
mod proxy;
mod stop;
pub(crate) mod switch;
mod vm;
use crate::lifecycle::{Environment, Failure, Operation, Target};
pub use backup::{export_archive, import_archive, save_persona};
pub(crate) use creation::{CreationState, creation_state};
pub use identity::*;
pub use plugin::*;
pub use proxy::*;
pub(crate) use switch::require_settled;
pub use vm::*;

pub fn profile() -> String {
    Environment::current().profile().to_owned()
}

pub(crate) fn validate(target: &Target, operation: &Operation) -> Result<(), Failure> {
    match operation {
        Operation::Setup { .. } => target.check_create(),
        Operation::Up => vm::validate_up(target),
        // The switch checks stopped state, grant and candidate under this
        // same permit, then takes the store lock for its transaction.
        Operation::Init
        | Operation::SecurityCheck
        | Operation::ProxyStart
        | Operation::ProxyStop
        | Operation::Stop { .. }
        | Operation::IdentityReset { .. }
        | Operation::PersonaUse { .. } => Ok(()),
    }
}

pub(crate) fn execute(target: Target, operation: Operation) -> Result<(), Failure> {
    match operation {
        Operation::Init => vm::init_at(&target),
        Operation::Setup { memory, cpus } => target.run(memory, cpus),
        Operation::Up => vm::up(&target),
        Operation::SecurityCheck => vm::security_check(&target),
        Operation::ProxyStart => proxy::start_core(&target),
        Operation::ProxyStop => stop::stop_core(&target),
        Operation::Stop { keep_proxy } => stop::execute(&target, keep_proxy),
        Operation::IdentityReset { memory, cpus } => switch::change(&target, None, memory, cpus),
        Operation::PersonaUse { name } => switch::change(&target, Some(&name), 8, 4),
    }
}

pub fn instance() -> String {
    instance_of(&profile())
}

/// The environment's instance name for a profile given explicitly, the same
/// way the CLI derives it from its own.
pub fn instance_of(profile: &str) -> String {
    creance_vm::vm::instance_name(profile, &creance_vm::vm::environment_dir(profile))
}

pub fn fail(err: String) -> i32 {
    eprintln!("{err}");
    1
}

pub fn cmd_simple<F: FnOnce() -> Result<(), String>>(f: F) -> i32 {
    match f() {
        Ok(()) => 0,
        Err(e) => fail(e),
    }
}
