---
id: TASK-140
title: Catalog launch env leaks into unrelated agent launches
status: Done
assignee:
  - '@hcom_dev'
created_date: '2026-12-01T20:15:00Z'
updated_date: '2026-12-01T20:26:00Z'
labels: []
dependencies: []
type: bug
ordinal: 253000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Observed 2026-12-01: the hcom_dev__fix session (catalog agent hcom_dev, Herdr workspace hcom) carries HCOM_CATALOG_LAUNCH_ENV from another catalog agent's launch: {HCOM_AGENT_NAME: <other agent>, HCOM_HERDR_TAB: <other instance>, HCOM_HERDR_WORKSPACE: <other workspace>, plus that agent's secret-related env such as SOPS_AGE_KEY_FILE and SSH_AUTH_SOCK}. SOPS_AGE_KEY_FILE of the other agent is also present in the session env itself, so catalog env values (incl. credentials paths) reach agents that must not have them. Own HCOM_AGENT_NAME/HCOM_HERDR_* are correct, only HCOM_CATALOG_LAUNCH_ENV and its forwarded keys are foreign. Symptom in tests: commands::resume::tests::test_resume_and_fork_keep_catalog_agent_name and test_resume_restores_stored_herdr_placement_and_fork_takes_own_tab fail when run from such a session (pass with env -u HCOM_CATALOG_LAUNCH_ENV). AGENTS.md: invocation-local values must not leak to children. Not yet investigated: which launch path (roaming launch via hcom send autostart, Herdr autostart, resume) inherits the variable.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 An agent launched from a session that carries another agent's HCOM_CATALOG_LAUNCH_ENV gets neither that variable nor the env keys it lists, only its own catalog env
- [x] #2 Regression test in tests/cli_smoke.rs covers the leaking launch path
- [x] #3 Unit tests in commands::resume pass with a foreign HCOM_CATALOG_LAUNCH_ENV in the test process env
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Root cause: Herdr server (autostarted by the `hcom <tool>` child of `hcom agent wdt_main`) inherited HCOM_CATALOG_LAUNCH_ENV and its keys; every pane inherits the server env, and `hcom <tool>`/`hcom r` in those panes applied the foreign marker as their own catalog env. Fix: `herdr server` spawn drops the marker and the keys it lists; the marker is bound to the direct child via HCOM_CATALOG_LAUNCH_PARENT (pid of `hcom agent`). Already-running Herdr servers stay contaminated until restarted. Regression: cli_smoke catalog_launch_env_reaches_neither_an_autostarted_herdr_server_nor_a_later_launch. Review sent to agent_review.

Review OK (agent_review); cfg(unix) note rejected (Linux-only fork).
<!-- SECTION:NOTES:END -->
