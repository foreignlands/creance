//! The system build and a user-requested offline update compile the same source.
//! Only the former writes into /usr/local. No guest paths come from HTTP.
use sha2::{Digest, Sha256};

pub const SELECT: &str = include_str!("select.sh");
const INSPECT: &str = include_str!("inspect.sh");
const COMPILE: &str = include_str!("compile.sh");
const DISPLAY: &str = include_str!("display.c");
const INPUT: &str = include_str!("input.c");
const HEADER: &str = include_str!("input.h");

pub fn revision() -> String {
    let mut hash = Sha256::new();
    for part in [COMPILE, DISPLAY, INPUT, HEADER] {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hex::encode(hash.finalize())
}

fn builder(template: &str) -> String {
    template
        .replace("@COMPILE@", COMPILE)
        .replace("@DISPLAY_C@", DISPLAY)
        .replace("@INPUT_C@", INPUT)
        .replace("@INPUT_H@", HEADER)
        .replace("@SOURCE_REVISION@", &revision())
}

pub(crate) fn first_boot() -> String {
    builder(include_str!("install.sh"))
}

pub fn inspect() -> String {
    format!("{SELECT}\n{INSPECT}\nprintf '%s %s %s\\n' \"$state\" \"$can_update\" \"$revision\"\n")
        .replace("@SOURCE_REVISION@", &revision())
}

pub fn update(observed: &str) -> Result<String, &'static str> {
    if observed.len() != 64 || !observed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("请重新检查来宾组件");
    }
    Ok(builder(
        &include_str!("update.sh")
            .replace("@SELECT@", SELECT)
            .replace("@INSPECT@", INSPECT)
            .replace("@OBSERVED@", observed),
    ))
}
