---
id: TASK-137
title: Skip the batch-ready message when the launcher waited for readiness inline
status: Done
assignee:
  - '@hcom_dev'
created_date: '2026-11-20T20:03:00Z'
updated_date: '2026-11-20T20:14:00Z'
labels: []
dependencies: []
priority: medium
type: bug
ordinal: 248000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
An agent that launches one agent from inside an AI tool (hcom send autostart, hcom launch/r/f with 1 instance) already waits for readiness inline and gets 'Launch ready: <name>' in the command output. check_batch_completion (src/db/events.rs) still inserts the [hcom-launcher] message 'All N instances ready' and the launch tips say 'You'll be automatically notified when instances are launched & ready'. On agy the message is typed into the prompt (src/delivery/antigravity.rs), so it becomes a persisted user turn and costs a full model call (meteo_dev events 411053-411065, 2026-11-20). User decision: variant A first (no ready message after an inline wait, launch-failure notices stay); only if that is not enough, variant B (agy: system messages only together with a real message) as a separate step.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A launch that ran the inline readiness wait inserts no 'All N instances ready' message
- [x] #2 A launch without the inline wait (outside an AI tool, multi-instance) still inserts the ready message
- [x] #3 Launch-failure notices (notify_batch_failure) are unchanged
- [x] #4 The 'automatically notified when ... ready' tip is not printed when the inline wait runs
- [x] #5 Unit test covers both cases of check_batch_completion
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented A: LaunchParams.inline_readiness_wait (set by launch.rs when the inline wait runs, by local resume/fork; remote launch/resume false) is recorded in batch_launched; check_batch_completion skips the ready message when true; launch tip 'automatically notified' skipped; bootstrap Spawn line says 1 agent waits inline, more get a notify. Gates: fmt, clippy (only the pre-existing Cargo.toml manifest homepage lint, Cargo.toml not edited by hand), cargo test --bin hcom 2974 ok, cli_smoke agent_dry_run/launch_scripts_dump/start_/lifecycle/autostart/launch_json/nested_launch ok. No smoke fixture for an inline wait that reaches ready (it would wait the full timeout); the guard is covered by the unit test. Review diff: tmp/task-137-review.diff.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Launches that wait for readiness inline (single launch/resume/fork inside an AI tool, incl. send autostart) record inline_readiness_wait in batch_launched; check_batch_completion then sends no 'All N instances ready' message and the 'automatically notified' tip is skipped. Multi/outside-tool/remote launches and failure notices unchanged. Verified with unit test test_batch_ready_message_skipped_after_inline_readiness_wait, full unit suite, cli_smoke filters; agent_review OK. Variant B (agy system messages only with real messages) only if A is not enough.
<!-- SECTION:FINAL_SUMMARY:END -->
