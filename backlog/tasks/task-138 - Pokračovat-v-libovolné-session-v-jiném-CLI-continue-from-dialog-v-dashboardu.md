---
id: TASK-138
title: >-
  Pokračovat v libovolné session v jiném CLI (--continue-from + dialog v
  dashboardu)
status: Idea
assignee: []
created_date: '2026-11-27T18:10:00Z'
labels: []
dependencies: []
type: feature
ordinal: 251000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Uživatel chce všechny operace se session dělat z hcom-dashboardu přes dialogy, včetně "forku přes transcript" libovolné session do libovolného CLI (např. skončená antigravity session pokračuje v codexu). Nativní hcom f umí jen claude, codex, opencode, kilo, pi, omp, qoder, grok a jen ve stejném CLI. Existuje hcom agent <a> --continue (build_continue_prompt v src/commands/agent.rs), ale bere jen poslední session instance (resolve_instance_transcript) a jen pro catalog agenty. Session id -> transcript: stopped life event nese session_id, tool, transcript_path (find_stopped_event_by_session_id); find_session_on_disk v src/commands/resume.rs pro netrackované session. Navrhovaný směr: nová opt-in volba --continue-from <session-id> (+ --last N) v hcom (návrh: generické hcom <cli>, hcom agent ji přepošle), stávající --continue beze změny; v dashboardu tlačítko Continue in… na kartě session s dialogem (cli, model, reasoning, dir, last, name, prompt, živý příkaz). Návrh poslán na design review agent_architect; po review dospecifikovat (AC, plán) a přepnout na To Do.
<!-- SECTION:DESCRIPTION:END -->
