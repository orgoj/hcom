---
id: TASK-136
title: >-
  Refuse send when --name contradicts the shell's process binding (port tsavo
  88299b5f)
status: Idea
assignee: []
created_date: '2026-11-20T17:42:00Z'
labels: []
dependencies: []
ordinal: 247000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Fork tsavo-at-pieces/hcom 88299b5f: an explicit --name that disagrees with the shell's process binding only warns; after a Codex compaction kept an old bootstrap naming another live agent, the message was recorded as that other agent. The fix refuses an outbound send on the conflict (exit 1, nothing recorded, stderr names both identities and the two ways out); other commands keep the warning; send --from, unbound shells and the verified Claude actor path unchanged. Touches cli_context.rs, router.rs, resume.rs, shared/identity.rs. Do after the upstream v0.7.31 merge. Related candidate: atacolak 97a347bd (resume after launch_failed must not replay that launch's argv), recheck against upstream a8ac3059 after the merge.
<!-- SECTION:DESCRIPTION:END -->
