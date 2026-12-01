---
id: TASK-139
title: Sandboxed hcom must not reap live agents
status: Done
assignee:
  - '@hcom_dev__fix'
created_date: '2026-12-01T19:33:00Z'
updated_date: '2026-12-01T19:43:00Z'
labels: []
dependencies: []
type: bug
ordinal: 252000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A Codex agent ran 'hcom list' inside its Linux sandbox (own PID namespace). reap_if_process_gone (src/instance_lifecycle.rs) saw every tracked PID as gone and stopped 6 live agents (process_identity_gone current=<gone>, 2026-12-01 19:09:05Z). Hooks later recreated rows without a pid, so hcom kill / the Herdr kill key failed. Fix: record the observer's PID namespace (/proc/self/ns/pid) next to pid_identity in launch_context; cleanup and reap skip rows recorded in a different namespace. Legacy rows without the key keep current behavior.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A row whose recorded PID namespace differs from the caller's is never stopped by reap_if_process_gone or the clock-based cleanup
- [x] #2 Storing a PID records the caller's PID namespace in launch_context next to pid_identity
- [x] #3 Rows without a recorded namespace behave as before
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Record pid_ns with pid. 2. Skip reap/clock cleanup for foreign namespace. 3. Tests, review by agent_review, commit, release build.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented pid_ns in launch_context (db/instances.rs), guard in reap_if_process_gone and cleanup_stale_instances. Tests: test_cleanup_spares_rows_recorded_in_another_pid_namespace, test_cleanup_reaps_dead_rows_recorded_in_own_pid_namespace, pid_ns asserted in test_pid_identity_lives_in_launch_context_and_clears_with_pid. Running agents launched before this build carry no pid_ns and stay unprotected until relaunched. Review sent to agent_review.

Review agent_review: pid_ns added to capture_and_store_launch_context preserve_keys; None branch writes pid_ns with '{}' fallback. OK given.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
PID storage records the caller's PID namespace (launch_context.pid_ns, preserved by hook context recapture, cleared with the pid). reap_if_process_gone and cleanup_stale_instances skip rows recorded in another namespace, so a sandboxed hcom list no longer stops live agents. Verified: fmt, clippy, cargo test --bin hcom, cli_smoke lifecycle + kill; review OK.
<!-- SECTION:FINAL_SUMMARY:END -->
