# Release plan

SemVer during 0.x: breaking changes bump the minor, fixes bump the patch.
Before a stable release, align the workspace and app Cargo versions, both
Cargo lockfiles, the Tauri configuration, the UI package and its lockfile.
Update CHANGELOG and run `sh scripts/check-release-version.sh vX.Y.Z` with
Node.js installed. Follow the manual installer workflow below.

## Historical milestones

This early plan predates the [0.10 documentation](docs/README.md).

| Version | Theme | Exit criteria |
|---|---|---|
| 0.2 | Rename + containment probes | 114 tests, escape-test live |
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

## Stable release installers

Use the GitHub Actions **release** workflow to verify package builds separately
from the product CI gate. It builds Ubuntu 24.04 x86_64 `.deb` and Apple Silicon
`.dmg` from locked dependencies, checks the pinned proxy digest, and inspects
both packages. It is **manual and build-only**: PRs and tag pushes do not
run it. Keep ordinary development on product CI; only dispatch a package
check after the maintainer declares a stable version ready. Select the tested
ref and enter its matching `vX.Y.Z` version. This workflow never uploads
artifacts or creates a release. Ubuntu 24.04 builds do not imply Ubuntu 22.04
compatibility. The CLI tarballs and macOS app ZIP are build-only companion
formats.

### Before the first public upload

1. Build candidates from the approved commit on private build hosts, and retain
   them privately for acceptance. A draft release does not make the public
   repository's Actions artifacts private.
2. Verify the maintainer-approved `LICENSE` and `THIRD-PARTY-NOTICES.md`, and
   review the licensing and availability of corresponding source for the exact
   bundled Mihomo builds. The presence of a notice is not a license review.
   Verify the Linux CPU baseline before advertising compatibility.
3. Prepare the macOS distribution package with the approved Developer ID
   identity and verify notarization and stapling before distribution. The
   build-only macOS app is ad hoc signed for local engineering checks. Never
   distribute that build or ask users to disable Gatekeeper.
4. Test the exact final installers: clean install, repeat install/upgrade,
   launch and uninstall with a disposable profile. On Ubuntu, install via apt
   without preinstalled AppIndicator, start from the desktop launcher, and
   verify closing the window and restoring it from the tray. Also test a
   source-to-DEB upgrade: the source-installed CLI in `~/.local/bin` can take
   precedence on PATH, while `/usr/bin/creance` selects the packaged CLI.
   Uninstall must leave the existing user profile intact. Ubuntu needs a
   compatible QEMU/KVM host for actual environment acceptance; macOS needs
   Apple Silicon and Lima/vz. Record app and VM results separately.

### Preparing the release

After acceptance, generate and verify SHA-256 sidecars for the exact final
bytes, after signing and stapling where applicable. Confirm the existing
`vX.Y.Z` tag points to the tested commit on `main` and matches the package
version. Prepare a GitHub release draft separately, using only the accepted
`.deb`, `.dmg`, their final sidecars, and any required corresponding-source
assets. Do not rebuild between acceptance and upload, publish the draft
without maintainer approval, or move an existing tag to retry CI.
