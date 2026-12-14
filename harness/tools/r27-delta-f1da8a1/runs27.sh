#!/bin/zsh
# r27 mutation driver — round 10, independent redo over 33f8463.
#
# For each mutant: apply, run ONLY the intended tests (libtest filters),
# restore, and verify the tree is byte-identical to HEAD afterwards.
# A mutant "passes" this audit when at least one intended test goes red;
# the intended names are written down per mutant so the red can be checked
# against the list rather than against "anything failed".
#
# usage: runs27.sh <mutant-id>...   |  runs27.sh clean <crate-filter triplet>
set -u
cd "$(git rev-parse --show-toplevel)"
HERE=harness/tools/r27-delta-f1da8a1
E=$HERE/evidence
mkdir -p "$E"

run_tests() { # crate, filters...
  local crate=$1; shift
  cargo test --locked -p "$crate" --lib -- "$@" 2>&1
}

restore_check() {
  if ! git diff --quiet -- crates; then
    echo "!! working tree dirty after run — restoring from HEAD"
    git checkout -- crates
  fi
  git diff --quiet -- crates || { echo "!! FATAL: crates/ still dirty"; exit 42; }
}

verdict() { # logfile, intended test names...
  local log=$1; shift
  local red=()
  for t in "$@"; do
    if grep -Eq "^test $t \.\.\. FAILED" "$log"; then red+=("$t"); fi
  done
  if [ "$log" = "-b" ]; then :; fi
  if [ ${#red[@]} -gt 0 ]; then
    echo "RED-ON-INTENDED: ${red[*]}"
  elif grep -q "error: could not compile" "$log"; then
    echo "COMPILE-ERROR (not a verdict)"
  elif grep -Eq "^test result: ok" "$log"; then
    echo "GREEN (no intended test red — mutant survives!)"
  else
    echo "UNDETERMINED (see log)"
  fi
}

cmd=$1; shift
case $cmd in
clean)
  crate=$1; shift
  run_tests "$crate" "$@" > "$E/r27-clean-$crate.out"
  tail -3 "$E/r27-clean-$crate.out"
  ;;
mutate)
  for id in "$@"; do
    log=$E/r27-$id.out
    python3 "$HERE/mutate27.py" check "$id" || { echo "$id: literal check failed"; continue; }
    python3 "$HERE/mutate27.py" apply "$id"
    case $id in
      m01|INT1) ;;
    esac
    case $id in
      m01|m02|m03|m04)
        F=(gate::probe::tests::the_restart_is_polite_first_and_then_sure gate::probe::tests::guest_scripts_stay_inside_the_session_users_privileges); CR=creance-gate ;;
      m05)
        F=(gate::probe::tests::the_confirming_probe_is_the_script_with_the_hosts_line_behind_the_preamble gate::probe::tests::a_data_plane_that_answers_only_slowly_is_squeezed_not_broken); CR=creance-gate ;;
      m06) F=(gate::probe::tests::a_data_plane_that_answers_only_slowly_is_squeezed_not_broken); CR=creance-gate ;;
      m07) F=(gate::probe::tests::a_path_that_answers_only_slowly_is_squeezed_not_broken); CR=creance-gate ;;
      m08) F=(gate::probe::tests::a_squeezed_path_is_no_fault_and_the_probe_after_a_fault_waits_longer); CR=creance-gate ;;
      m09) F=(gate::probe::tests::the_probe_after_a_repair_waits_from_the_repair_not_from_the_last_launch); CR=creance-gate ;;
      m10) F=(gate::probe::tests::a_confirming_probe_is_written_off_only_once_it_can_no_longer_be_waiting); CR=creance-gate ;;
      m11) F=(gate::probe::tests::missing_material_is_sent_again_as_often_as_it_is_missing_and_never_gives_up); CR=creance-gate ;;
      m12) F=(gate::tests::a_closed_gate_is_not_closed_again_and_a_snapshot_never_answers_for_another_authorization); CR=creance-gate ;;
      m13) F=(tunnel::tests::a_tunnel_that_was_stopped_is_reaped_not_left_as_a_zombie); CR=creance-vm ;;
      m14) F=(pidfile::tests::the_reaper_only_reaps_the_process_the_entry_recorded); CR=creance-vm ;;
      m15) F=(pidfile::tests::forged_start_token_never_kills_a_victim); CR=creance-vm ;;
      m16) F=(agents::tests::every_installer_download_is_sealed_against_the_guest_users_settings agents::tests::the_installer_download_takes_no_setting_from_the_guest_user); CR=creance ;;
      m17) F=(gate::tests::wire_verdict_source_pins); CR=creance-gate ;;
      *) echo "$id: unknown"; restore_check; continue ;;
    esac
    run_tests "$CR" "${F[@]}" > "$log" 2>&1
    v=$(verdict "$log" "${F[@]}")
    echo "$id: $v"
    python3 "$HERE/mutate27.py" restore "$id" >> "$log" 2>&1 || { echo "$id: RESTORE FAILED"; git checkout -- crates; }
    restore_check
  done
  ;;
*) echo "usage: runs27.sh clean <crate> <filters...> | runs27.sh mutate <ids...>" ;;
esac
