---
name: hcom-agent-messaging
description: >
  Multi-agent communication for AI coding tools. Agents message, watch,
  and spawn each other across terminals. Use when sending or replying to
  hcom messages, launching an agent or a clone of yourself (hcom agent,
  --as, spawn, fork), setting up hcom, or troubleshooting.
---

# hcom — multi-agent communication for AI coding tools

## send or reply (do this first, no other commands needed)

Your name and the incoming message's sender and event id are in the message header.

```bash
# reply to a [request #<id>] from <sender>
hcom send @<sender> --intent ack --reply-to <id> --name <your-name> -- 'reply text'
# reply to an [inform #<id>] or [ack #<id>] (ack is rejected there)
hcom send @<sender> --intent inform --reply-to <id> --name <your-name> -- 'reply text'
# new message that expects an answer
hcom send @<name> --intent request --name <your-name> -- 'message text'
# text with backticks, code or markdown
hcom send @<name> --intent inform --name <your-name> --file /abs/path/msg.md
# text with an apostrophe (user's, don't) or backticks never goes in '...': use a quoted heredoc
hcom send @<name> --intent inform --name <your-name> <<'EOF'
the user's text
EOF
```

All flags go before `--`; everything after `--` is the message. `@<group>` reaches every catalog agent of that group in your scope and starts stopped ones. Intents: `request` (want reply), `inform` (no reply needed), `ack` (answer to a `request`, requires `--reply-to`; to an `inform` or `ack` reply with `inform --reply-to`). No need to run `hcom status`, `hcom list` or `--help` before sending; use them only if the send fails. A send refused because this shell is bound to another agent: use the name it names, or `hcom start --as <your-name>` if yours is right.

When the user tells you who to message (an agent or group, with or without `@`), send the user's request to that name right away. Do not research the content first (web, code, transcripts) and do not verify the name with `hcom list` or the catalog; the recipient does the analysis. Look the name up only if the send fails, with `hcom agent list` (catalog names and descriptions); never `hcom list` (running instances only) or agents.json.

AI agents running in separate terminals are isolated. hcom connects them via hooks and a shared database so they can message, watch, and spawn each other in real-time.

Start an agent with `hcom` in front, then prompt normally.

Use hcom to:

- coordinate multi-agent pipelines
- run different AI CLIs as each other's subagents
- avoid copy-pasting

```bash
cargo install --git https://github.com/orgoj/hcom --locked
hcom claude       # or: hcom gemini, hcom codex, hcom opencode, hcom kilo, hcom pi, hcom omp, hcom agy, hcom cursor, hcom kimi, hcom copilot, hcom qoder, hcom grok, hcom hermes
hcom              # TUI dashboard
```

Quickstart:

```bash
# terminal 1
hcom claude

# terminal 2
hcom codex
```

Prompt normally — e.g. `review what claude did and send it fixes`

---

## what humans can do

tell any agent:

> send a message to claude

> when codex goes idle send it the next task

> watch gemini's file edits, review each and send feedback if any bugs

> fork yourself to investigate the bug and report back

> find which agent worked on terminal_id code, resume them and ask why it sucks

---

## what agents can do

**Message** each other in real time: mid-turn or wake immediately when idle

**Observe** each other: status, transcripts, file edits, live terminal screens, command history. `hcom transcript <name> --json` gives each exchange's `final_text`: the assistant text after the last tool call (empty when the parser cannot tell). `hcom transcript --path <file>` reads a transcript file directly, e.g. an agent's earlier session.

**Subscribe** and notify on status changes, file edits, collisions, specific events. React automatically. Scripts can stream matching events as JSON Lines with `hcom events --follow`.

**Spawn**, **fork**, **resume**, **kill** in any terminal emulator or headless. In Herdr, a catalog agent without `session` lands in the workspace named after its own `dir` (a roaming agent: the project it runs for; no `dir`: the caller's project); `hcom r` returns an agent to its recorded tab and `hcom f` opens a tab named after the fork; neither inherits your tab. `hcom kill` takes names, `@group`, `tag:<tag>`, `tool:<cli>` (e.g. `tool:agy`) or `SELF` (the calling agent ends itself). `hcom kill --soft <name>...` kills only an agent that is not working (listening, no TUI gate, nothing unread) and prints one line per name: `killed`, `not running`, or `not killed: working (<status>)` (exit 1 when any is spared); use it to end an agent that may still be busy. Add `--json` to a launch, `hcom r`, `hcom f` or `hcom kill` to get the outcome as one JSON object. After a crash or power loss, `hcom recover` lists agents whose process vanished (latest stop `process_exit`, not running now); `hcom recover <name>...` or `--all` resumes them.

**Shell after exit**: a new window/pane keeps `bash -l` open after the agent exits; `hcom config keep_shell_on_exit false` closes it on exit code 0 (a failure still leaves the shell).

**Idle autokill**: `hcom config -i <name|self> idle_kill <seconds>` (or catalog `"idle_kill"`; with `"idle_kill_agent_only": true` only when an agent or send autostart launches it) kills a local agent (not a remote one or a subagent) that stays idle that long; `0` clears. An agent waiting for a reply to its own `--intent request` message, or with unread messages, is not killed.

**Request watch**: an `--intent request` message notifies its sender when the recipient goes idle or stops without replying. `hcom config request_idle_notify false` keeps only the stopped notice. A reply with `--reply-to` answers only that request; when the recipient replies to one of your requests while another stays open, you are told once at that moment.

**User notification**: `hcom config bigboss_notify_command "notify-send -u critical -a bigboss {from} {preview}"` runs that command (no shell; placeholders `{from}`, `{preview}` = first 200 characters on one line, `{text}` = full text, `{id}`) whenever a message is addressed to bigboss, so the user sees it outside hcom. Unset by default.

**Roaming catalog agent**: `"roaming": true` makes `@<name>` address `<name>_<project>_<hash>` for the sender's Git/project root (`<hash>` = 3-digit number from SHA-256 of the root path, so roots with the same basename get different instances) and start it there when missing. `hcom send --project-dir <DIR> @<name>` uses `<DIR>`'s project root instead (roaming targets only). Send and `hcom agent <name>` print a `Note:` line on stdout with that instance name; address it by that name. Instances of the role in other projects are separate agents. `hcom list` marks each instance `↻<name>`; `hcom agent list --json` gives a roaming entry's running `instances`.

**Agent status columns**: `[[status_column]]` tables in `~/.hcom/config.toml` (`name`, `regex`, `reset = "keep" | "turn"`) take values from each agent's last reply when it goes idle. `hcom agent list --status` shows the latest values per catalog agent (also for stopped ones); `--status --json` adds `status_columns` with full values per instance and `latest`. Remote (relay) agents are not covered.

**Disabled catalog agent**: `"disabled": true` in `agents.json` (entry or `defaults`; a later layer's `false` re-enables) makes hcom treat the agent as undefined: no launch, send autostart, group membership or listing; `hcom agent list --all` shows it marked `disabled`. A running instance keeps receiving messages and can be killed by name.

**Catalog sidecar**: `<stem>.local.json` next to any catalog (`agents.json` → `agents.local.json`, usually gitignored) is merged into it for temporary changes: same fields, may add or disable agents, same scope as its catalog, no `imports`. `hcom agent show <name>` lists it under `sources`.

**Clones for a side task**: a catalog agent that needs a side task done while it stays on its main task starts a visible clone of itself: `hcom agent <own name> --as <own name>__clone --hcom-prompt "<task>"` (a fresh catalog instance with the same SOUL/bundle; `hcom send @<own name> --as ...` still fails with the self-target error). It uses this instead of harness subagents or `hcom f` (a session fork under a random name). When another agent's role is needed while its instance is busy, `hcom send @<role> --as <role>__clone --intent request -- "<task>"` starts a clone of that role. A clone may edit any file (hcom and its harness report concurrent edits); it commits only the files it changed itself (path-limited commit), never everything.

**Agent bundles**: `agents/<name>/SOUL.md` next to a catalog defines a persistent agent and is injected into its instructions on every clean start and named resume; `NOTES.md` and `MEMORY/` beside it are a file-based memory convention the agent's instructions must name.

Read `references/named-agents.md` when defining or launching recurring agents with `hcom agent`: catalogs and precedence, imports and scope, bundles and memory, roaming, start modes, handoff, per-CLI `tools` profiles.

run `hcom --help` for full command syntax and flags.

---

Works with Claude Code, Gemini CLI, Codex, OpenCode, Kilo Code, Pi, Oh My Pi, Antigravity, Cursor, Kimi, Copilot, Qoder CLI, Grok Build, Hermes Agent, and other tools

---

## setup

Only when setting up hcom or when a send fails, run:

```bash
hcom status
```

If hcom status works: run `hcom list`

If hcom list shows "Your name: <name>" where `<name>` is not "(not participating)": congratulations!

If running `hcom status` returns "command not found", install first:
```bash
cargo install --git https://github.com/orgoj/hcom --locked
```

See the [hcom README](https://github.com/orgoj/hcom#install) for other install options. The `uv` and `brew` packages install upstream hcom without this fork's features.

If hcom status shows a list of CLI tools and you are not any of them, run `hcom start` to connect to hcom.

If you've just installed hcom now or if hcom list shows "Your name: (not participating)" and you are a tool in the hcom status list of CLI tools:

Relaunch into hcom properly for automatic message delivery and full hcom functionality. User should exit and run `hcom <tool>`.
Or if you know your sessionID/ses_/thread_name: user can exit and run `hcom r <session-id>` to resume you inside hcom. See `hcom r --help`.

---

## troubleshooting

### "hcom not working"

```bash
hcom status          # check installation
hcom hooks status    # check hooks specifically
hcom relay status    # check cross-device relay
```

still broken? Report the failing command, its output and the three status
results to the user or the agent that maintains hcom on this machine, if any.
Never run `hcom reset` yourself: it replaces the shared database and config
for every agent on the machine, and only the user decides that.


### sandbox / permission issues

Use project-local hcom state when the normal hcom directory is unavailable:

```bash
HCOM_DIR=$PWD/.hcom hcom <tool>
```

## files

| what | location |
|------|----------|
| database | `~/.hcom/hcom.db` |
| config | `~/.hcom/config.toml` |
| env | `~/.hcom/env` |
| logs | `~/.hcom/.tmp/logs/` |
| user scripts | `~/.hcom/scripts/` |

---

## more info

```bash
hcom --help
hcom <command> --help
hcom run docs --scripts   # script authoring info
```

Github: https://github.com/orgoj/hcom (fork of https://github.com/aannoo/hcom)
