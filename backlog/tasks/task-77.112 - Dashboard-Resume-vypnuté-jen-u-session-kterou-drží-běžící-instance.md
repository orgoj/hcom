---
id: TASK-77.112
title: 'Dashboard: Resume vypnuté jen u session, kterou drží běžící instance'
status: Done
assignee:
  - '@hcom_dev__fix'
created_date: '2026-11-25T20:39:00Z'
updated_date: '2026-11-25T20:49:00Z'
labels: []
dependencies: []
parent_task_id: TASK-77
priority: medium
type: bug
ordinal: 249000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Po výpadku proudu nešlo v Sessions obnovit žádnou session wdt_main: can_resume(agent_running) (contrib/hcom-dashboard/src/sessions.rs) vypne Resume u všech sessions, jakmile běží kterákoli instance agenta (wdt_main__vypadek, fork bozo). Kolize hrozí jen u session, kterou právě drží běžící instance; ukončená session vedle jiné běžící instance je bezpečná. Rozhodnutí uživatele 2026-11-25: Resume zakázat jen u session držené běžící instancí. Fork se jménem (hcom f --as) zatím ne.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resume je vypnuté u session, jejíž session_id drží běžící instance agenta; tooltip to vysvětlí
- [x] #2 Resume ukončené session je zapnuté, i když běží jiná instance téhož agenta
- [x] #3 Hlavička Sessions už netvrdí, že je Resume vypnuté pro celého agenta; README odpovídá
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented: SessionInfo.instance; can_resume(&sessions) blocks only when an open session has the same session_id or the same instance name (hcom r ensure_not_running refuses a running instance). Agent-wide header line RESUME_OFF_TEXT removed; README updated. Tests: test_task_77_69_resume_and_fork_availability, test_task_77_112_resume_off_only_for_the_running_session; dashboard fmt/clippy/test green. Fork naming (hcom f --as) left out by user decision 2026-11-25. Review requested from agent_review.

Review agent_review (non-blocking): an open created without stopped (rename via hcom start --as, lost stop event) counted as running. Fixed: SessionInfo.live is set only when parse_sessions matches a live hcom list session; can_resume checks only live sessions. Regression in test_task_77_69_sessions_* (no live data: s[0].live false, older session not blocked as running).
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Resume in Sessions is off only for a session a live instance holds (same session_id) or whose instance name runs another session (hcom r refuses it); another running instance of the agent no longer blocks it. Removed the agent-wide header line, README updated. Verified with dashboard fmt, clippy, cargo test (279 model tests green).
<!-- SECTION:FINAL_SUMMARY:END -->
