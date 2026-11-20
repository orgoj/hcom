---
id: TASK-135
title: Merge upstream v0.7.31 (de33e31) into orgoj-rebuild
status: Done
assignee:
  - '@hcom_dev'
created_date: '2026-11-20T17:42:00Z'
updated_date: '2026-11-20T18:05:00Z'
labels: []
dependencies: []
type: task
ordinal: 246000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
13 upstream commits not merged. Brings a8ac3059 (argument overrides across launch/resume/fork), 43bb34b5 (reap orphaned Claude subagent rows at root Stop; deny hcom from a row-less subagent, #172), ad44687c (relay publish sizing), e7d468b6 (help page on syntax errors), tool-spec refactors. git merge-tree conflicts 2026-11-20: Cargo.toml/lock, README.md, src/commands/events.rs, src/commands/resume.rs, src/config.rs, src/hooks/claude.rs, src/launcher.rs, src/tui/model.rs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 upstream/main de33e31 is an ancestor of orgoj-rebuild
- [x] #2 Merge commit lists every fork delta in the conflicting files as re-applied or deliberately dropped
- [x] #3 fmt, clippy (zero warnings), cargo test --bin hcom and the merge smoke filters pass
- [x] #4 Released as a new fork version, hcom --version shows it
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. clippy baseline 2. git merge upstream/main, resolve conflicts per fork commits for each file 3. bump version 4. gates 5. review 6. commit + release build
<!-- SECTION:PLAN:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Merged upstream/main de33e31 (v0.7.31) into orgoj-rebuild as 0.7.31-orgoj.1. Conflicts in README, Cargo, events.rs, resume.rs, config.rs, hooks/claude.rs, launcher.rs, tui/model.rs resolved with every fork delta listed in the merge commit. Verified: fmt, clippy 0 warnings, cargo test --bin hcom 2968 passed, cli_smoke 159/159 (skip copilot/cursor/pi); agent_review OK.
<!-- SECTION:FINAL_SUMMARY:END -->
