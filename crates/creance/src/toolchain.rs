//! What the guest's toolchain is missing, read from the guest itself (S1).
//!
//! The first-boot leg installs under one hard budget, and behind the
//! lockdown nothing can be added with administrator rights afterwards. A
//! cut or failed leg used to leave a half-finished guest behind an
//! environment reported as ready. The guest is now asked directly what is
//! there — once per `up`, in the guest user's own shell, through the audit
//! that also stamps the first boot — and the answer is kept on the host for
//! the status to show. The workbench checks selected agents independently.

use std::time::Duration;

use creance_vm::{paths, toolchain as guest, vm};

/// How long the guest has to answer. The audit runs a handful of lookups.
const AUDIT_BUDGET: Duration = Duration::from_secs(20);

/// Last line of an answer that ran to its end. Without it there is no
/// answer: a guest that said nothing is not a complete toolchain.
const AUDIT_END: &str = "creance-toolchain-audit v2";

pub use guest::Missing;

/// The question, as handed to the guest's `sh -s`: the audit on the
/// administrator's PATH — the channel's own PATH is whatever the session
/// user's environment made of it, and a program planted there is not an
/// installed part (F-149) — closed by a last line.
fn probe() -> String {
    format!(
        "{}{}\n{}\necho \"{AUDIT_END}\"\n",
        guest::TRUSTED_PATH_PREAMBLE,
        creance_vm::display::SELECT,
        guest::AUDIT.replace(
            "/usr/local/bin/creance-display --check",
            r#""$display_program" --check </dev/null"#
        )
    )
}

/// The last answer, in the audit's own words. Present until the next
/// answer; nothing else writes it.
fn record_path(profile: &str) -> String {
    paths::join(&vm::state_dir(profile), "toolchain-missing")
}

/// Asks the guest what is missing, right now.
pub fn audit(profile: &str, instance: &str) -> Result<Missing, String> {
    read(&vm::guest_script_within(
        profile,
        instance,
        &probe(),
        AUDIT_BUDGET,
    )?)
}

/// Asks the guest and keeps the answer for the status.
pub fn refresh(profile: &str, instance: &str) -> Result<Missing, String> {
    publish_audit(profile, audit(profile, instance))
}

fn publish_audit(profile: &str, answer: Result<Missing, String>) -> Result<Missing, String> {
    answer
        .and_then(|missing| {
            creance_vm::write_private_atomic(
                &record_path(profile),
                record_text(&missing).as_bytes(),
            )
            .map_err(|e| format!("工具链状态记录失败：{e}"))?;
            Ok(missing)
        })
        .inspect_err(|_| forget(profile))
}

/// The last answer. `None` when no environment of this profile has been
/// asked yet, or when the last question got no answer.
pub fn recorded(profile: &str) -> Option<Missing> {
    // A complete record includes the audit revision even when no tool is
    // missing. Older, unversioned records never tested the display encoder.
    // Leave those records alone until a live audit publishes a fresh result.
    let text = std::fs::read_to_string(record_path(profile)).ok()?;
    let missing = guest::classify(&text);
    (record_text(&missing) == text).then_some(missing)
}

/// Forgets the last answer — a question that got no answer must not leave
/// the previous one standing.
pub fn forget(profile: &str) {
    let _ = std::fs::remove_file(record_path(profile));
}

/// An answer: the audit's lines, closed by the last line.
fn read(out: &str) -> Result<Missing, String> {
    match out.trim().strip_suffix(AUDIT_END) {
        Some(list) => Ok(guest::classify(list)),
        None => Err("客体没有给出完整的答复".to_owned()),
    }
}

fn record_text(missing: &Missing) -> String {
    missing
        .required
        .iter()
        .map(|what| format!("missing {what}\n"))
        .chain(std::iter::once(format!("{AUDIT_END}\n")))
        .collect()
}

/// What `up` tells the user, one line each. Nothing when nothing is missing.
pub fn warnings(missing: &Missing) -> Vec<String> {
    let mut lines = Vec::new();
    if missing.required == ["creance-display"] {
        return vec![
            "工作台桌面不可用，来宾缺少显示程序或编码器。终端仍可使用。".to_owned(),
            "请在应用页检查并更新显示组件。如缺少编译依赖，请先备份，再另建环境。".to_owned(),
        ];
    }
    if !missing.is_complete() {
        lines.push(format!(
            "警告：环境已启动，但工具链不完整——首次创建时没有装完。缺少：{}。",
            missing.required.join("、")
        ));
        lines.push(
            "环境内无法补装这些需要管理员权限的工具。请先备份磁盘和工作区，再在独立的新环境中安装。"
                .to_owned(),
        );
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the guest answers for a given list of missing parts.
    fn answer(list: &str) -> String {
        format!("{list}{AUDIT_END}\n")
    }

    #[test]
    fn failed_refresh_withdraws_the_old_result() {
        let root = std::env::temp_dir().join(format!("tc-refresh-{}", creance_vm::token()));
        let profile = root.to_str().unwrap();
        let file = record_path(profile);
        std::fs::create_dir_all(std::path::Path::new(&file).parent().unwrap()).unwrap();
        publish_audit(profile, Ok(Missing::default())).unwrap();
        assert_eq!(recorded(profile), Some(Missing::default()));
        assert!(publish_audit(profile, Err("fixture".to_owned())).is_err());
        assert!(recorded(profile).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_answer_is_read_only_when_it_ran_to_its_end() {
        assert!(read(&answer("")).unwrap().is_complete());
        let missing = read(&answer("missing creance-egress\nmissing claude\n")).unwrap();
        assert_eq!(missing.required, ["creance-egress"]);
        assert_eq!(record_text(&missing), answer("missing creance-egress\n"));
        // Whatever else came back is no answer — the audit did not run to
        // its end, so nothing may be concluded from it.
        for silent in ["", "missing Xvnc\n", "creance-toolchain-audit v"] {
            assert_eq!(
                read(silent),
                Err("客体没有给出完整的答复".to_owned()),
                "{silent:?}"
            );
        }
    }

    #[test]
    fn runtime_audit_uses_the_bridge_selector_and_keeps_system_tools_on_the_trusted_path() {
        let question = probe();
        assert!(
            question.starts_with(guest::TRUSTED_PATH_PREAMBLE),
            "{question}"
        );
        assert!(
            question[guest::TRUSTED_PATH_PREAMBLE.len()..].starts_with(creance_vm::display::SELECT)
                && question.contains(r#""$display_program" --check"#)
                && !question.contains("/usr/local/bin/creance-display --check"),
            "{question}"
        );
        assert!(
            question.ends_with(&format!("echo \"{AUDIT_END}\"\n")),
            "{question}"
        );
    }

    #[test]
    fn a_program_planted_by_the_session_user_is_not_an_installed_part() {
        // F-149, executed with the real question: the channel's PATH holds
        // two of the product's own parts, planted in a directory of the
        // session user's making. A user installation must not affect the answer.
        let root = std::env::temp_dir().join(format!("creance-planted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("on-the-path");
        let home = root.join("home");
        let home_bin = home.join(".local/bin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&home_bin).unwrap();
        let executable = |p: &std::path::Path| {
            std::fs::write(p, "#!/bin/sh\nexit 0\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        };
        for part in ["creance-egress", "creance-browser"] {
            executable(&dir.join(part));
            executable(&home_bin.join(part));
        }
        let ask = |path: &std::path::Path| {
            use std::io::Write as _;
            let mut child = std::process::Command::new("/bin/sh")
                .arg("-s")
                .env("PATH", path)
                .env("HOME", &home)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(probe().as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let missing = |text: &str| read(text).expect("the audit ran to its end");
        let before = missing(&ask(&dir));
        executable(&home_bin.join("claude"));
        let after = missing(&ask(&dir));
        assert_eq!(before, after);
        for part in ["creance-egress", "creance-browser"] {
            for answer in [&before, &after] {
                assert!(
                    answer.required.iter().any(|m| m == part),
                    "a planted {part} counted as installed: {answer:?}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_user_is_told_what_is_missing_and_what_can_still_be_done() {
        let broken = read(&answer("missing creance-egress\nmissing claude\n")).unwrap();
        let lines = warnings(&broken);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines[0].starts_with("警告：环境已启动，但工具链不完整"),
            "{lines:?}"
        );
        assert!(lines[0].contains("缺少：creance-egress。"), "{lines:?}");
        assert!(
            lines[1].contains("备份") && !lines[1].contains("creance setup"),
            "{lines:?}"
        );
        assert!(warnings(&read(&answer("missing claude\n")).unwrap()).is_empty());
        assert!(warnings(&read(&answer("")).unwrap()).is_empty());
    }

    #[test]
    fn status_observations_distinguish_damaged_records_from_a_complete_toolchain() {
        let root = std::env::temp_dir().join(format!("creance-toolchain-{}", creance_vm::token()));
        let profile = root.to_str().unwrap();
        std::fs::create_dir_all(vm::state_dir(profile)).unwrap();
        let record = record_path(profile);
        assert_eq!(recorded(profile), None);
        publish_audit(profile, Ok(Missing::default())).unwrap();
        assert_eq!(recorded(profile), Some(Missing::default()));
        let missing = read(&answer("missing Xvnc\n")).unwrap();
        publish_audit(profile, Ok(missing.clone())).unwrap();
        assert_eq!(
            std::fs::read_to_string(&record).unwrap(),
            answer("missing Xvnc\n")
        );
        assert_eq!(recorded(profile), Some(missing));
        for broken in [
            "corrupt\n",
            "missing Xvnc\npartial",
            "missing \n",
            "missing unknown\n",
            "missing claude\npartial",
        ] {
            std::fs::write(&record, answer(broken)).unwrap();
            assert_eq!(recorded(profile), None);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_record_holds_the_answer_in_the_audit_s_words() {
        let missing = read(&answer("missing claude\nmissing Xvnc\n")).unwrap();
        assert_eq!(record_text(&missing), answer("missing Xvnc\n"));
        assert_eq!(
            guest::classify(&record_text(&missing)),
            missing,
            "what was written reads back as the same answer"
        );
        assert_eq!(
            record_path("/tmp/creance-x"),
            "/tmp/creance-x/state/toolchain-missing"
        );
    }

    #[test]
    fn up_asks_the_guest_and_the_record_follows_the_answer() {
        // S1: where the question is asked and where the answer is kept.
        // `up` needs a machine, so its wiring is pinned on the source.
        let vm = include_str!("cmds/vm.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let asked = vm
            .find("crate::toolchain::refresh(&profile, &instance)")
            .expect("up asks the guest what is missing");
        let told = vm
            .find("crate::toolchain::warnings(&missing)")
            .expect("up tells the user what the guest answered");
        let up = vm.find("\"Environment is up.").unwrap();
        assert!(asked < told && told < up, "asked, told, then reported up");
        // A rebuilt environment is asked afresh.
        let setup = vm.find("fn invalidate_setup_state").unwrap();
        let setup_end = vm[setup..].find("fn cmd_escape_test").unwrap() + setup;
        let stale = vm[setup..setup_end]
            .find("\"toolchain-missing\"")
            .expect("setup forgets the last answer")
            + setup;
        assert!(setup < stale && stale < setup_end);
        // The installer must check its own receipt and refresh the cached
        // system observation under the same environment binding.
        let serve = include_str!("serve.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let install = serve
            .find("(\"POST\", \"/api/agents/install\" | \"/api/agents/update\")")
            .unwrap();
        // The route that follows the install handler in the table.
        let end = serve[install..]
            .find("(\"POST\", \"/api/proxy/import-paste\")")
            .unwrap()
            + install;
        let again = serve[install..end]
            .find("crate::toolchain::refresh(&ctx.profile, &instance)")
            .expect("the install handler asks the guest again")
            + install;
        let receipt = serve[install..end]
            .find("!updating && out.stdout != format!(\"ready {}\\n\", agent.id)")
            .expect("every selected installer must confirm its own command")
            + install;
        assert!(install < receipt && receipt < again && again < end);
        assert!(serve[again..end].contains("install_binding(ctx).as_ref() != Some(&binding)"));
    }

    #[test]
    fn previous_toolchain_audits_cannot_certify_the_display_runtime() {
        let root = std::env::temp_dir().join(format!("tc-display-{}", creance_vm::token()));
        let profile = root.to_str().unwrap();
        std::fs::create_dir_all(vm::state_dir(profile)).unwrap();
        let record = record_path(profile);
        for old in [
            "",
            "missing claude\n",
            "missing Xvnc\n",
            "missing Xvnc\nmissing claude\n",
            "creance-toolchain-audit v1\n",
        ] {
            std::fs::write(&record, old).unwrap();
            assert_eq!(recorded(profile), None, "{old:?}");
            assert_eq!(std::fs::read_to_string(&record).unwrap(), old);
        }
        let missing = read(&answer("missing creance-display\n")).unwrap();
        assert_eq!(missing.required, ["creance-display"]);
        assert!(warnings(&missing)[0].contains("终端"));
        publish_audit(profile, Ok(missing.clone())).unwrap();
        assert_eq!(recorded(profile), Some(missing));
        std::fs::remove_dir_all(root).unwrap();
    }
}
