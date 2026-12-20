# Release plan

SemVer during 0.x: breaking changes bump the minor, fixes bump the patch.
Tags: `vX.Y.Z` on the workspace root. `cargo-release` is the intended tool
(not yet wired); until then, manual: bump `[workspace.package].version`,
update CHANGELOG, `git tag -s vX.Y.Z`.

| Version | Theme | Exit criteria |
|---|---|---|
| 0.2 | Rename + containment probes (this release) | 114 tests, escape-test live |
| 0.3 | VM network enforcement plane | **DONE 2026-11-19**: topology DROP + ssh -R single wire; three probes enforced live |
| 0.4 | Guest profiles + per-session credentials | **DONE 2026-11-19**: gate-daemon owns the wire; generated identity; session-only secrets, hunted by probes |
| 0.4.1 | night-05 hardening (R3 findings 019–026) | **DONE 2026-11-19**: guest privilege path removed (S2 escape closed, live-verified); gate records prove liveness; pid files start-time bound; orphan tunnels reaped |
| 0.4.2 | night-06 hardening (R4 findings 027–031) | **DONE 2026-11-19**: daemon war ended (run_id ownership + disown, live-verified); slow daemons never mutinied (connect-level evidence); zombies harvested (waitpid); dial CRLF refused; provision never skips containment |
| 0.5 | Exit-policy evidence chain | **DONE 2026-11-19**: gate-open grants on live exit observation (trace → anchor + mainland deny, Passed-only); unbound/region/city anchors refuse honestly; evidence keys ride the grant |
| 0.6 | Linux platform support | **DONE 2026-11-21**: QEMU+cloud-init backend live on Ubuntu/KVM — unattended setup→up→shell→escape-test→stop→delete green, node v22.14.0 provisioned, 7/7 host escape probes contained; mihomo in-process supervision green; PID-reuse guard armed via /proc |
| 0.7 | Multi-environment & snapshots | several contained environments per host, snapshot restore |
| 0.8 | API stabilization | rustdoc coverage, MSRV declared, semver-checks in CI |
| 0.9 | RC hardening | no breaking changes; docs complete; escape suite extended |
| 1.0 | Contained workspace GA | enforcement planes all live; published crates |

## Support window
Latest minor: full maintenance. Previous minor: security fixes only.

## 0.10 installer previews

Use the GitHub Actions **release** workflow to verify the installers separately
from the product CI gate. It builds Ubuntu 24.04 x86_64 `.deb` and Apple Silicon
`.dmg` from locked dependencies, checks the pinned proxy digest, inspects the
built packages, and does not publish on a PR or tag push. An Ubuntu 24.04 build
does not imply Ubuntu 22.04 compatibility. Linux CLI tarballs and macOS CLI
tarballs and app ZIPs are kept as companion formats.

Do not use the tagged draft path for private testing: the public repository's
Actions artifacts are downloadable before the draft is created. Keep CI
build-only until the exact assets are cleared for distribution.

For an approved version, select the existing `vX.Y.Z` tag in a manual **release**
run, supply the same version, and enable **prepare_draft**. The run requires the
maintainer-approved `LICENSE` and `THIRD-PARTY-NOTICES.md`, including verified
Mihomo licensing and corresponding source availability for the exact bundled
release. Presence of these files is a build check, not a license review.
After both installers pass their artifact checks, the job creates a draft
pre-release with SHA-256 sidecars; it does not publish or change the latest
release. Do not create a release or move an existing tag just to retry CI.

Before the first public artifact upload, verify clean install, repeat
install/upgrade, launch and uninstall with a disposable profile. On Ubuntu,
install via apt without preinstalled AppIndicator, start from the desktop
launcher, and verify that closing the window and restoring it from the tray
works. Also check a source-to-DEB upgrade: a source-installed CLI in
`~/.local/bin` can take precedence on PATH, while `/usr/bin/creance` selects
the packaged CLI. Uninstall must leave the existing user profile intact.
Ubuntu needs a compatible QEMU/KVM host for actual environment acceptance;
macOS needs Apple Silicon and Lima/vz.
Record app and VM results separately. The current macOS builder is ad hoc signed
and not notarized, for local engineering checks only. Do not use its output
for a public draft run. Before distributing a macOS preview, verify the
approved signing identity and notarization on the exact final package. Never
ask users to disable Gatekeeper.
