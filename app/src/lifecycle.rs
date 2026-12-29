//! Desktop presentation and command mapping, independent of the webview.
use creance::lifecycle::{Failure, Operation};

pub(crate) fn up(execute: impl FnOnce(Operation) -> Result<(), Failure>) -> i32 {
    exit_code(execute(Operation::Up))
}

pub(crate) fn stop(execute: impl FnOnce(Operation) -> Result<(), Failure>) -> i32 {
    exit_code(execute(Operation::Stop { keep_proxy: false }))
}

pub(crate) fn exit_code(result: Result<(), Failure>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(failure) => {
            eprintln!("creance: {}", failure.summary());
            failure.exit_code()
        }
    }
}

/// The gate supervisor re-executes the current binary. A desktop child
/// must service its command before taking the GUI's single-instance lock.
pub(crate) fn gate_daemon(
    args: &[String],
    run: impl FnOnce(&str, &str, &str, &str, u16) -> i32,
) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some("gate-daemon") {
        return None;
    }
    let [_, _, profile, instance, config, dir, port] = args else {
        return Some(2);
    };
    let Ok(port) = port.parse() else {
        return Some(2);
    };
    Some(run(profile, instance, config, dir, port))
}
