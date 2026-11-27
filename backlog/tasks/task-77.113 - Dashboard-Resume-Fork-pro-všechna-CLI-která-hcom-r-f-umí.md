---
id: TASK-77.113
title: 'Dashboard: Resume/Fork pro všechna CLI, která hcom r/f umí'
status: Done
assignee:
  - '@hcom_dev'
created_date: '2026-11-27T17:31:00Z'
updated_date: '2026-11-27T17:48:00Z'
labels: []
dependencies: []
parent_task_id: TASK-77
type: bug
ordinal: 250000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seznamy RESUME_TOOLS/FORK_TOOLS v contrib/hcom-dashboard/src/sessions.rs zastaraly: dashboard vypíná Resume u antigravity, pi, omp, qoder, grok, cursor, kimi, hermes, copilot, ačkoli binárka je umí obnovit (hcom r <session-id> přes stopped event, ověřeno dry-runem na agy session). Fork chybí u pi, omp, qoder, grok. hcom r/f bere jako session id jen UUID nebo ses_<id> (is_session_id v src/commands/resume.rs).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resume je povolen pro každý nástroj, jehož IntegrationSpec má resume, Fork pro každý s resume.fork
- [x] #2 Test v dashboardu porovná seznamy se src/integration_spec.rs, takže se znovu nerozjedou
- [x] #3 Session id, které hcom r/f neumí cílit (ne UUID ani ses_), má Resume i Fork vypnuté s důvodem v tooltipu
- [x] #4 README dashboardu uvádí aktuální chování
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Seznamy RESUME_TOOLS/FORK_TOOLS srovnány s src/integration_spec.rs (test test_task_77_113_* je parsuje přes include_str). Nová kontrola: session id musí být UUID nebo ses_<id> (is_session_id v resume.rs), jinak hcom r/f bere cíl jako jméno instance. Fixtures sid-* v testech přepsány na UUID. Gates: fmt, clippy (0 warnings v dashboardu), cargo test --no-fail-fast zelené kromě 2 časových testů při loadavg 16, samostatně prošly. Diff čeká na agent_review.

agent_review: kompaktní UUID (bez pomlček) dashboard odmítal, hcom je přijímá -> kontrola přes uuid::Uuid::parse_str jako hcom, test s kompaktním UUID.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Resume/Fork v dashboardu povoleny pro všechna CLI s resume/fork v src/integration_spec.rs (test je porovnává), session id musí být to, co hcom r/f cílí (Uuid::parse_str nebo ses_). Ověřeno fmt, clippy, cargo test dashboardu.
<!-- SECTION:FINAL_SUMMARY:END -->
