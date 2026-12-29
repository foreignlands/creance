//! The tools a complete guest toolchain consists of, and the one audit that
//! says which of them are missing (S1).
//!
//! The first-boot leg installs under one hard budget so the lockdown that
//! follows is always reached. Cut by that budget, it used to be stamped
//! done all the same; a leg that ran to its end with a download failed was
//! stamped done too. Neither outcome says anything about the guest. What is
//! actually there does — so the provision script's stamp and the host's
//! status read this one audit.

/// The PATH every guest script of the product runs on, whatever the
/// channel's shell handed over. Each directory belongs to the
/// administrator, so nothing the session user can write is looked up
/// (F-149). Scripts that are `const` literals spell these two lines out and
/// are pinned to this constant by tests.
pub const TRUSTED_PATH_PREAMBLE: &str =
    "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\nexport PATH\n";

/// The audit, as `sh` source for `sh -s`: one `missing <what>` line per
/// thing that is not there, nothing when the toolchain is complete. It
/// needs no administrator rights — after provisioning there are none. The
/// second lookup keeps it true whatever PATH the caller's shell hands over;
/// a caller speaking for the session user puts it on
/// [`TRUSTED_PATH_PREAMBLE`] first. User-installed agents are checked
/// individually by the workbench and never affect the system audit.
pub const AUDIT: &str = "for tool in node creance-egress creance-browser Xvnc openbox; do type \"$tool\" >/dev/null 2>&1 || [ -x \"/usr/local/bin/$tool\" ] || echo \"missing $tool\"; done\n    \
    display_user=; if [ \"$(/usr/bin/id -u || echo 0)\" = 0 ]; then display_user=\"/usr/bin/timeout 5 /usr/bin/setpriv --reuid=65534 --regid=65534 --clear-groups --no-new-privs\"; fi\n    \
    if ! /usr/bin/env -i PATH=/usr/bin:/bin $display_user /usr/local/bin/creance-display --check >/dev/null 2>&1; then echo \"missing creance-display\"; fi\n    \
    [ \"$(ldd /usr/local/lib/creance-chrome/chrome 2>/dev/null | grep -c \"not found\")\" = 0 ] || echo \"missing creance-browser runtime libraries\"";

/// System requirements. A verified user build can also supply the display helper.
pub const REQUIRED: &[&str] = &[
    "node",
    "creance-egress",
    "creance-browser",
    "Xvnc",
    "openbox",
    "creance-display",
    "creance-browser runtime libraries",
];

/// What an audit's output says is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missing {
    /// Parts the product itself needs.
    pub required: Vec<String>,
}

impl Missing {
    pub fn is_complete(&self) -> bool {
        self.required.is_empty()
    }
}

/// Reads an audit's output. Anything that is not a `missing` line is not
/// read as a part.
pub fn classify(output: &str) -> Missing {
    let mut missing = Missing::default();
    for what in output
        .lines()
        .filter_map(|line| line.trim().strip_prefix("missing "))
    {
        if REQUIRED.contains(&what) {
            missing.required.push(what.to_owned());
        }
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trusted_path_holds_only_the_administrators_directories() {
        // F-149: nothing the session user can write may be looked up.
        let path = TRUSTED_PATH_PREAMBLE
            .strip_prefix("PATH=")
            .and_then(|p| p.strip_suffix("\nexport PATH\n"))
            .unwrap();
        for dir in path.split(':') {
            assert!(
                dir.starts_with('/') && !dir.contains("//") && !dir.contains(".."),
                "{dir}"
            );
        }
        assert!(!path.contains("/home"), "{path}");
    }

    #[test]
    fn every_part_the_product_needs_is_audited() {
        let tools = AUDIT
            .split("for tool in ")
            .nth(1)
            .and_then(|rest| rest.split("; do type").next())
            .expect("the audit looks tools up by name");
        for part in REQUIRED {
            let audited = if matches!(
                *part,
                "creance-browser runtime libraries" | "creance-display"
            ) {
                AUDIT.contains(&format!("echo \"missing {part}\""))
            } else {
                tools.split(' ').any(|tool| tool == *part)
            };
            assert!(
                audited,
                "{part} is called required but never looked for: {AUDIT}"
            );
        }
        // The lookup does not depend on the caller's PATH: the shell the
        // guest is asked in may or may not carry /usr/local/bin.
        assert!(
            AUDIT.contains("type \"$tool\" >/dev/null 2>&1 || [ -x \"/usr/local/bin/$tool\" ] || "),
            "{AUDIT}"
        );
    }

    #[test]
    fn the_toolchain_audit_only_checks_system_components() {
        assert!(!AUDIT.contains("$HOME"));
        assert!(!AUDIT.contains("claude"));
        assert!(!TRUSTED_PATH_PREAMBLE.contains("HOME"));
    }

    #[test]
    fn the_output_is_read_into_what_is_missing() {
        let missing = classify(
            "missing creance-egress\nmissing claude\nincomplete 2026-12-13T08:16:14Z\nmissing Xvnc\ncreance-toolchain-audit v1\n",
        );
        assert_eq!(missing.required, ["creance-egress", "Xvnc"]);
        assert!(classify("missing claude\n").is_complete());
        assert!(!missing.is_complete());
        assert!(classify("").is_complete());
        assert!(classify("incomplete 2026-12-13T08:16:14Z\n").is_complete());
    }

    #[test]
    fn the_audit_runs_and_names_what_is_absent() {
        // Executed, not pinned: the audit is handed to `sh -s` in the guest,
        // so it has to run under a stock POSIX shell with nothing installed.
        // What the host has installed decides nothing — the second lookup
        // is pointed at an empty directory for the run, and HOME at one too.
        let root = std::env::temp_dir().join(format!("creance-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("bin");
        let home = root.join("home");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let audit = AUDIT
            .replace(
                "/usr/local/bin/creance-display",
                &bin.join("creance-display").to_string_lossy(),
            )
            .replace("/usr/local/bin/", "/nonexistent/");
        let run = |path: std::ffi::OsString| {
            std::process::Command::new("/bin/sh")
                .arg("-s")
                .env("PATH", path)
                .env("HOME", &home)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .and_then(|mut child| {
                    use std::io::Write as _;
                    child.stdin.take().unwrap().write_all(audit.as_bytes())?;
                    child.wait_with_output()
                })
                .unwrap()
        };
        let executable = |p: &std::path::Path| {
            std::fs::write(p, "#!/bin/sh\nexit 0\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        };
        let absent = run(bin.clone().into_os_string());
        assert!(absent.status.success(), "{:?}", absent.stderr);
        assert_eq!(
            String::from_utf8_lossy(&absent.stdout),
            "missing node\nmissing creance-egress\nmissing creance-browser\nmissing Xvnc\nmissing openbox\nmissing creance-display\nmissing creance-browser runtime libraries\n",
        );
        // The session user's installations never count as system parts (F-149).
        let home_bin = home.join(".local/bin");
        std::fs::create_dir_all(&home_bin).unwrap();
        for part in ["node", "creance-egress"] {
            executable(&home_bin.join(part));
        }
        let planted = run(bin.clone().into_os_string());
        let planted = String::from_utf8_lossy(&planted.stdout);
        for part in ["node", "creance-egress"] {
            assert!(
                planted.contains(&format!("missing {part}")),
                "a {part} under $HOME counted as installed: {planted}"
            );
        }
        // Every tool present, and the lookup for the libraries on PATH: the
        // audit has nothing left to say.
        for tool in [
            "node",
            "creance-egress",
            "creance-browser",
            "Xvnc",
            "openbox",
        ] {
            executable(&bin.join(tool));
        }
        let mut path = bin.clone().into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap());
        let display = bin.join("creance-display");
        executable(&display);
        std::fs::write(&display, "#!/bin/sh\nexit 1\n").unwrap();
        let broken = run(path.clone());
        assert_eq!(broken.stdout, b"missing creance-display\n");
        std::fs::write(&display, "#!/bin/sh\n[ \"$1\" = --check ]\n").unwrap();
        let present = run(path);
        assert!(present.status.success(), "{:?}", present.stderr);
        assert_eq!(
            String::from_utf8_lossy(&present.stdout),
            "",
            "nothing may be missing"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
