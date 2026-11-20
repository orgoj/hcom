---
id: TASK-136
title: >-
  Refuse send when --name contradicts the shell's process binding (port tsavo
  88299b5f)
status: Done
assignee:
  - '@hcom_dev'
created_date: '2026-11-20T17:42:00Z'
updated_date: '2026-11-20T19:16:00Z'
labels: []
dependencies: []
type: bug
ordinal: 247000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Fork tsavo-at-pieces/hcom 88299b5f: an explicit --name that disagrees with the shell's process binding only warns; after a Codex compaction kept an old bootstrap naming another live agent, the message was recorded as that other agent. The fix refuses an outbound send on the conflict (exit 1, nothing recorded, stderr names both identities and the two ways out); other commands keep the warning; send --from, unbound shells and the verified Claude actor path unchanged. Touches cli_context.rs, router.rs, resume.rs, shared/identity.rs. Do after the upstream v0.7.31 merge. Related candidate: atacolak 97a347bd (resume after launch_failed must not replay that launch's argv), recheck against upstream a8ac3059 after the merge.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 hcom send with an explicit --name that contradicts the shell's process binding exits 1, records no message and names both identities with both ways out
- [x] #2 send --from, unbound shells, a matching name and a subagent of the bound instance send as before; other commands keep the warning
- [x] #3 The resume prompt states --name <name> and retires older identity instructions
- [x] #4 Unit and cli_smoke tests cover refusal and the unchanged cases; help/docs mention the refusal where the warning is documented
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
2026-11-20 user decision: option 1, refuse always (no opt-in key).
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Ported tsavo-at-pieces 88299b5f: CommandContext::identity_conflict; router refuses an outbound send on it (exit 1, nothing recorded, stderr names both identities and both ways out); other commands, send --from, unbound shells, matching names and subagents unchanged; resume prompt re-asserts --name. Docs: send help line, top-level help overview, README, skill. Verified: fmt, clippy 0, 2973 unit, cli_smoke 160/160; agent_review finding (README + overview missing) fixed.
<!-- SECTION:FINAL_SUMMARY:END -->
