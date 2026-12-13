// r4 probe (appended to the gate tests module by run_mutations.sh probe).
// Deterministic demonstration of the evidence-slot epoch re-entry: a sample
// launched before a close lands after the close+re-authorize, and
// close_with's re-tag (ev.epoch = inner.epoch, the NEW epoch) makes the
// late write indistinguishable from current-authorization evidence.
// The contract on EvidenceState.epoch — "a sample that lands after a
// close/re-open must never renew (or convict) the new authorization" —
// requires this test to PASS (fresh authorization survives). On 7cd94f5 it
// FAILS: the drifted sample from the old generation closes the fresh gate.
#[test]
fn stale_sample_after_close_reenters_the_new_authorization() {
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(
        &profile,
        &config_path,
        "lease-epoch",
        Duration::from_secs(600),
    );
    let instance_dir = creance_vm::paths::join(&profile, "qemu/lease-vm");
    // Production shape: a sampler thread is in flight (launched under the
    // CURRENT, pre-close epoch) when the gate closes. Launch semantics are
    // exactly what the watchdog sets at 533-536 of core.rs.
    let launch_epoch = {
        let mut ev = lock_or_recover(&handle.gate.evidence);
        ev.in_flight = true;
        ev.epoch = lock_or_recover(&handle.gate.inner).epoch;
        ev.epoch
    };
    // The stale sampler observed the OLD generation's drifted exit (DE).
    let drifted = Ok((
        creance_vm::config::Config::default(),
        creance_net::trace::ExitSample {
            ip: "9.9.9.9".to_owned(),
            country: "DE".to_owned(),
        },
        true,
    ));
    // Close through the REAL control path (client.close -> control ->
    // close_with, the same path lease expiry/fuse/hard-cap take via
    // close_locked/close_with). Then re-authorize a FRESH generation with a
    // different baseline (JP), exactly like a new gate-open flow would.
    let client = GateClient::open(&instance_dir).unwrap();
    client.close("probe close").unwrap();
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Checking;
        inner.opened_at = Some(Instant::now());
        inner.lease_started_at = Some(Instant::now());
        inner.authorized_at = None;
        inner.lease = Duration::from_secs(180);
        inner.check_id = "probe-window".to_owned();
        inner.status(&handle.gate.run_id); // keep the counts shape warm
    }
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Open;
        inner.opened_at = Some(Instant::now());
        inner.lease_started_at = Some(Instant::now());
        inner.authorized_at = Some(Instant::now());
        inner.lease = Duration::from_secs(60);
        inner.recorded = Some(test_config());
        let checks = [
            ("exit_country".to_owned(), "JP".to_owned()),
            ("exit_ip".to_owned(), "8.8.8.8".to_owned()),
        ]
        .into_iter()
        .collect();
        inner.report = Some(SafetyReport {
            report_id: "r2".to_owned(),
            run_id: handle.gate.run_id.clone(),
            created_at: 1,
            checks,
        });
    }
    let reopen_epoch = lock_or_recover(&handle.gate.inner).epoch;
    assert!(
        reopen_epoch > launch_epoch,
        "close must have bumped the epoch: launch={launch_epoch} reopen={reopen_epoch}"
    );
    // The late spawner write lands AFTER the re-authorization (production:
    // the detached thread finishes up to 10s after the close).
    inject_sample(&handle, drifted);
    std::thread::sleep(Duration::from_millis(900));
    let (state, reason) = {
        let inner = lock_or_recover(&handle.gate.inner);
        (inner.state.clone(), inner.reason.clone())
    };
    println!(
        "probe: launch_epoch={launch_epoch} reopen_epoch={reopen_epoch} state={state:?} reason={reason}"
    );
    // THE CONTRACT under test: the pre-close sample must be discarded
    // (epoch defense), so the fresh JP authorization survives a DE sample
    // from the old generation.
    assert_eq!(
        state,
        GateState::Open,
        "stale pre-close sample must not convict the new authorization (reason: {reason})"
    );
    drop(handle);
    fs::remove_dir_all(&profile).unwrap();
}
