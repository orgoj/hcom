---
id: TASK-138
title: >-
  Pokračovat v libovolné session v jiném CLI (--continue-from + dialog v
  dashboardu)
status: To Do
assignee: []
created_date: '2026-11-27T18:10:00Z'
updated_date: '2026-11-27T18:58:00Z'
labels: []
dependencies: []
type: feature
ordinal: 251000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Uživatel chce všechny operace se session dělat z hcom-dashboardu přes dialogy, včetně "forku přes transcript" libovolné session do libovolného CLI (např. skončená antigravity session pokračuje v codexu). Nativní hcom f umí jen claude, codex, opencode, kilo, pi, omp, qoder, grok a jen ve stejném CLI. Existuje hcom agent <a> --continue (build_continue_prompt v src/commands/agent.rs), ale bere jen poslední session instance (resolve_instance_transcript) a jen pro catalog agenty. Session id -> transcript: stopped life event nese session_id, tool, transcript_path (find_stopped_event_by_session_id); find_session_on_disk v src/commands/resume.rs pro netrackované session. Navrhovaný směr: nová opt-in volba --continue-from <session-id> (+ --last N) v hcom (návrh: generické hcom <cli>, hcom agent ji přepošle), stávající --continue beze změny; v dashboardu tlačítko Continue in… na kartě session s dialogem (cli, model, reasoning, dir, last, name, prompt, živý příkaz). Návrh poslán na design review agent_architect; po review dospecifikovat (AC, plán) a přepnout na To Do.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 hcom <cli> --continue-from <session-id> [--last N] spustí čistou session daného CLI s úvodním promptem ze shrnutí transcriptu té session; --hcom-prompt jde do sekce ## Instructions; stávající --continue se chová beze změny
- [ ] #2 Session se najde v pořadí: živá instance podle session_id, stopped life event, find_session_on_disk; OpenCode/Kilo bez cesty dostanou DB cestu přes opencode_family_db_path; nenalezená session nebo chybějící transcript = chyba, která uvádí jen session id (žádná jména skrytých catalog agentů ani importy)
- [ ] #3 --continue-from a --last jsou v LAUNCH_VALUE_FLAGS; prompt se sestaví před --dry-run i vzdáleným --device; --dry-run v notes ukáže zdroj a délku promptu, ne celý transcript
- [ ] #4 hcom agent <a> --continue-from <sid> [--last N] [--cli X] parsuje volbu sám: vylučuje se s --resume/--continue, přebíjí catalog resume/continue, předá --last, --dry-run ukáže zdroj; nová instance má nové jméno (fork sémantika)
- [ ] #5 hcom-dashboard: na kartě session tlačítko Continue in… otevře Start dialog v režimu ContinueFrom (cli s výchozím CLI session, model, reasoning, dir, last, name s <agent>__ u catalog agenta, prompt, živý příkaz) a spustí hcom agent … nebo hcom <cli> … --continue-from <sid>; tlačítko není chybně vypnuté u OpenCode/Kilo session bez transcript souboru
- [ ] #6 Nápověda (téma i přehled hcom --help), README, docs, skills/hcom-agent-messaging, README dashboardu a testy (cli_smoke, unit, dashboard) pokrývají nové chování
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Binárka: fork-owned modul pro resolve session -> (path, tool, sid) a refaktor build_continue_prompt na zdroj (path, tool, sid, label); --continue výstup beze změny (test).
2. launch.rs: minimální hook v extract_launch_flags + LAUNCH_VALUE_FLAGS, prompt před dry_run a remote dispatch, LaunchPreview.notes.
3. agent.rs: explicitní --continue-from, výlučnost, --last, --dry-run.
4. Testy cli_smoke (claude/codex fixture transcript, opencode DB, dry-run, chyba bez úniku jmen), unit testy.
5. Dashboard: režim ContinueFrom ve Start dialogu, tlačítko, testy.
6. Docs/help, review agent_review, commit, release build binárky i dashboardu.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Design review agent_architect (CHANGES REQUESTED) zapracováno do AC a plánu: pořadí resolve včetně živé session a OpenCode/Kilo DB cesty; explicitní parsování v hcom agent (forward by zahodil --last a zdvojil prompt); LAUNCH_VALUE_FLAGS a prompt před dry-run/--device; dashboard režim ContinueFrom, kontrola transcript_size u OpenCode/Kilo. Rozhodnuto: generické hcom <cli> + explicitní hcom agent; nová instance = nové jméno; resolve přes DB je OK, chyby uvádějí jen session id.

Implementace čeká na výslovné schválení uživatele (odloženo 2026-11-27, větší změna).
<!-- SECTION:NOTES:END -->
