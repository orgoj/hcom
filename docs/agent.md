# Named agents

`hcom agent` launches recurring agents from JSON catalogs and editable bundles. A catalog stores launch settings; `agents/<name>/SOUL.md` stores evolving instructions and references supporting files in the same bundle.

```bash
hcom agent ops_main                 # launch, or report that it is already running
hcom agent @ops                     # launch every member of the ops catalog group
hcom agent ops_main --as ops_review # same config, independent instance named ops_review
hcom agent ops_main --cli codex     # override the configured CLI
hcom agent ops_main --restart       # kill the running instance, wait, launch again
hcom agent list                     # catalog entries, effective CLI/model, status, and source
hcom agent list --status            # add status columns taken from each agent's last reply
hcom agent list --for-agents        # only names and descriptions, for another agent to read
hcom agent list @ops                # show only members of the ops catalog group
hcom agent list --all               # include agents hidden by recursive selective imports
hcom agent list --local             # only direct and imported agents from this project
hcom agent list --json              # full JSON output with effective config and status
hcom agent list --names             # output agent names only
hcom agent list --groups            # output catalog group names only
hcom agent show ops_main            # effective configuration and exact command
hcom agent attach ops_main          # focus its Herdr pane
hcom agent edit                     # edit the global catalog
hcom agent edit --project           # edit the current project's catalog
hcom agent completions bash         # output shell completions for bash, zsh, or fish
```

Run `hcom agent --help` for all flags. `--dry-run` prints commands without launching them.

## Configured agents and running instances

Two separate registries answer two different questions:

| question | command |
|---|---|
| who is running right now | `hcom list` |
| who can be addressed at all | `hcom agent list` |

`hcom list` shows live instances only, so a configured agent missing from it is stopped, not unknown. Address it by its exact name: `hcom send @<name>` starts a missing or stopped configured agent before delivering. A name never resolves to a similar one: `bin` is the agent `bin`, not a running `project1_bin`. After autostart, send briefly waits for that exact message event to be acknowledged. If the agent is still starting or its UI is settling, the message remains durable, send succeeds, and the output says `Queued; delivery pending` rather than claiming delivery.

## Catalogs and precedence

hcom resolves effective values through this chain, from weakest to strongest, regardless of the
directory where the command runs:

1. built-in defaults (`cli` = `claude`)
2. `defaults` in `~/.hcom/agents.json`
3. the matching catalog's `defaults`
4. the named agent entry
5. global `cli_overrides` maps the catalog CLI once (explicit `--cli` bypasses it)
6. the matching `tools.<effective-cli>` profile (exact key, else an alias: `agy` = `antigravity`)
7. command-line flags

Set `HCOM_AGENTS_FILE` to replace the global catalog path. `HCOM_AGENT_CATALOGS` is a
`:`-separated list of additive catalogs; it does not replace the global one.

Steps 3-4 repeat for every matching imported, additive, or project catalog in catalog order.
A catalog's `defaults` apply to every agent it defines and to every agent it brings in — by import,
or as the enclosing project of a nested `.hcom`. Imports are recursive and apply before the
importing file's local entries. Additive catalogs apply left to right.

The project search walks parent directories and collects every `.hcom` on the way up, independently
of Git boundaries. All of them apply, the outermost weakest and the nearest strongest, so an agent
in a nested repository can also address the enclosing project's agents; a nested project's own
agents stay private to it. The global `~/.hcom` is never a project scope. A project agent ignores a
same-named global/additive entry, but global `defaults` remain its lowest catalog layer. Consequently, the
same project agent inherits the same global defaults whether hcom runs inside the project or from
an external catalog that imports it.

`env`, `inherit_env`, `args`, `groups`, and tool-profile definitions merge; later scalar values replace earlier
ones. Setting `inherit_env: ["VAR1", "VAR2"]` in catalog defaults or an agent entry copies those environment
variables from the caller's environment if set, without hardcoding machine-specific values in shared catalogs.
In particular, a later `system_prompt` replaces rather than appends to the earlier text, and
an explicit empty string clears it. Relative `dir` paths use `$HOME` in the global catalog, the
directory containing `.hcom` in project catalogs (including when imported), and the catalog
directory in other imported/additive catalogs. hcom expands `~` and environment variables.

Keep paths in project catalogs relative to the project root. Do not store machine-specific
absolute paths in a versioned `.hcom/agents.json`; use absolute or `~`-based paths only in
machine-local catalogs such as `~/.hcom/agents.json`.

For a long catalog-wide prompt, set top-level `"system_prompt_file": "SYSTEM_PROMPT.md"`. Relative
paths resolve from the directory containing that catalog, including imported and additive
catalogs. The UTF-8 file content supplies that catalog's default `system_prompt`; an inline
`defaults.system_prompt` in the same catalog overrides it, and `""` clears it. Missing, unreadable,
or non-UTF-8 referenced files are load errors. Omitting the key preserves inline-only behavior.

Global catalog `defaults` apply to every agent. Project defaults apply only to project agents and
override global defaults field by field.

Unknown catalog fields are errors. This catches misspelled configuration instead of silently
ignoring it.

### Local sidecar catalogs

For temporary changes without touching a tracked file, put `<stem>.local.json` next to any catalog
(`agents.json` → `agents.local.json`) and gitignore it. hcom merges it into that catalog as its
strongest part: `defaults` and entries merge like a later catalog (scalars replace, `env`/`args`
merge), it may add agents or set `"disabled": true`, and it keeps the catalog's scope, so an
import's `agents` list and project scope apply to it too. A sidecar may not declare `imports`, and
`cli_overrides` work only in the global catalog's sidecar. `hcom agent show <name>` lists it under
`sources`; `hcom agent list --json` keeps the catalog's own `source`. `~/.hcom/agents.local.json` is
read even without `~/.hcom/agents.json`.

## Local CLI replacement

When a CLI reaches its usage limit, add a top-level mapping to the global catalog
`~/.hcom/agents.json` (or the file selected by `HCOM_AGENTS_FILE`):

```json
"cli_overrides": {
  "codex": "claude"
}
```

This maps the resolved catalog CLI once, before selecting the target `tools.<cli>` profile.
It applies to project and global agents, group launches, and message autostart without changing
project catalogs. `agent show`, dry-run, and listings show the effective CLI and model.
Explicit `--cli` (or `--tool`) bypasses the mapping. Mappings do not chain: with both
`codex -> claude` and `claude -> gemini`, a Codex agent uses Claude. Tool names and aliases
are validated; `adhoc` is not a launchable target or source. Other catalogs cannot define a
nonempty `cli_overrides` map. Remove the mapping to restore the catalog's choices.

Shared `model`, `reasoning`, and `args` still apply. Keep CLI-specific values in `tools.codex`,
`tools.claude`, etc.; the source CLI's profile is not applied after replacement. Without a target
profile or shared settings, the target CLI uses its own defaults.

Running agents keep their current CLI. To replace one and carry over context, use:

```bash
hcom agent reviewer --restart --continue
```

The mapping changes catalog launches only. Direct `hcom r` and `hcom f` continue using the saved
tool; native sessions cannot be resumed in another CLI. Use `--continue` for a handoff summary
when changing CLI, including for an agent configured with `resume: true`.

## Agent bundles

Global and project layouts are identical:

```text
~/.hcom/                         <project>/.hcom/
├── agents.json                 ├── agents.json
├── SYSTEM_PROMPT.md            ├── SYSTEM_PROMPT.md
└── agents/                     └── agents/
    └── reviewer/                   └── reviewer/
        ├── SOUL.md                     ├── SOUL.md
        ├── .claude/                    ├── .claude/
        │   └── skills -> ../skills     │   └── skills -> ../skills
        └── skills/                     └── skills/
            └── review/                     └── review/
                └── SKILL.md                    └── SKILL.md
```

`agents/<name>/SOUL.md` defines an agent even without a matching JSON entry. A JSON-only agent
also remains valid. Discovered directory names must contain only lowercase letters, numbers, and
underscores. Bundle `AGENTS.md` files are not read as a fallback.

The effective `agent_instructions` contains the catalog `system_prompt`, then an `# Agent bundle
instructions` section with absolute bundle and `SOUL.md` paths and its current contents. For CLIs
without native bundle skill loading, it also contains an `# Available agent skills` manifest.
Claude loads bundle skills natively instead: at start, hcom creates `.claude/skills -> ../skills`
when the path is absent and passes the bundle through `--add-dir`, including when it sits inside
the working directory. An existing `.claude/skills` directory or symlink is left alone.
Empty sections are omitted. `prompt` remains the initial user message. hcom rereads `SOUL.md` and
skills on every clean start and named-agent resume, so an agent may improve its bundle for its next
launch. Relative references in the manifest resolve from the bundle or skill directory named there.

If a bundle is outside the working directory, hcom grants only that directory through the CLI's
additional-workspace mechanism. Launch fails clearly when the CLI cannot make it writable at
startup. Antigravity (`agy`, `antigravity`) is the exception: it receives no `--add-dir`, because
AGY 1.4.12 runs `run_command` in the lexicographically first workspace directory, and a bundle
such as `~/.hcom/agents/<name>` sorts before most project directories, so commands would run in
the bundle. The bundle stays reachable as files outside the workspace; without
`--dangerously-skip-permissions`, AGY asks before reading or writing it.

Every launched agent receives `HCOM_INSTANCE_NAME`, its actual instance name, and
`HCOM_AGENT_NAME`, the catalog name it was started from. They differ under `--as` and for roaming
agents (`reviewer` runs as `reviewer_<project>_<hash>`); outside the catalog both carry the instance
name, so one rule keyed on `HCOM_AGENT_NAME` covers every agent. `hcom r` keeps both, a fork keeps
the parent's `HCOM_AGENT_NAME` under its new instance name, and nested child launches set their own.

For catalog-launched Antigravity, hcom sets `DIPPY_POLICY_CWD` to the canonical catalog `dir`
for that agent and passes it to the CLI process and its hooks. This launch scope is independent of
a command-line `--dir` override and tool-call `Cwd`.
The value is recomputed on named resume and a CLI switch to Antigravity. A direct tracked
`hcom r <name>` restores the recorded launch scope; older snapshots without one do not receive
the variable. Child launches do not inherit the parent's policy directory.
The directory must exist at launch so hcom can canonicalize it.

A direct `hcom r <name>` (and `hcom recover`) of a catalog instance also receives the agent's
current catalog `env` and `inherit_env` values, resolved from the directory it resumes in, as
`hcom agent <name> --resume` would set them. An agent no longer in scope there resumes without them; a fork gets none.

## Example: project fleet with local memory

A machine catalog can keep general-purpose agents alongside selective imports from project
catalogs. In this example, `general_research` is available everywhere, while only the project's
coordinator is published outside its repository:

```jsonc
{
  "version": 1,
  "imports": [
    {
      "from": "~/work/example-project/.hcom/agents.json",
      "agents": ["project_main"]
    }
  ],
  "agents": {
    "general_research": {
      "description": "General web and documentation research",
      "dir": "~/work/research",
      "cli": "agy"
    },
    "catalog_maintainer": {
      "description": "Maintain local agent catalogs and bundles",
      "dir": "~",
      "cli": "claude"
    }
  }
}
```

The project catalog keeps its specialist roles private to the project. Different roles can use
different CLIs without changing how they communicate:

```jsonc
{
  "version": 1,
  "system_prompt_file": "SYSTEM_PROMPT.md",
  "defaults": {
    "dir": ".",
    "session": "example-project"
  },
  "agents": {
    "project_main": {
      "description": "Coordinate project work and delegate specialist tasks",
      "cli": "claude"
    },
    "project_research": {
      "description": "Research project-specific external sources",
      "cli": "agy"
    },
    "project_senior": {
      "description": "Review architecture and high-risk changes",
      "cli": "codex"
    },
    "project_security": {
      "description": "Review security-sensitive changes and findings",
      "cli": "codex"
    }
  }
}
```

A bundle may use a small, file-based memory convention:

```text
.hcom/agents/project_main/
├── SOUL.md                 # stable role, boundaries, and critical rules
├── NOTES.md                # current local work and decisions
└── MEMORY/
    └── release-checks.md   # longer lessons recalled for related tasks
```

hcom automatically injects `SOUL.md`; `NOTES.md` and `MEMORY/` are ordinary files, not special
hcom features. The catalog `system_prompt` or `SOUL.md` must tell the agent when to read them.
Clean starts and named-agent resumes reread the bundle, while an already-running session retains
the prompt it started with.

A catalog-wide `system_prompt_file` applies to every agent that inherits its defaults, including
JSON-only agents without a bundle, so do not assume that every agent has `NOTES.md` or `MEMORY/`:
scope reading and writing rules to the agents that use them. For agents with a bundle, the
generated `# Agent bundle instructions` section already gives the resolved absolute bundle and
`SOUL.md` paths; the shared prompt does not need path interpolation.

### Safe unattended execution with Dippy

When multiple agents run in parallel and execute shell commands, interactive approval prompts can cause severe click fatigue, while running completely unrestricted carries obvious safety risks.

A recommended solution is [Dippy](https://github.com/orgoj/Dippy), an approval firewall for AI CLI tools built on a full Bash AST parser (`parable`). Unlike naive regexes, Dippy analyzes the complete syntactic tree (pipelines, subshells, compound commands, and option flags) against declarative allowrules.

In a recurring agent fleet, this enables a self-improving autonomy loop:
- Safe, vetted commands execute unattended with zero prompts.
- Interactive approval is requested only for genuinely unvetted or sensitive commands.
- Meta-agents (e.g. a dedicated tooling developer or coach) can analyze execution audit logs to refine allowrules, progressively increasing fleet autonomy without sacrificing safety.

## Catalog format

```jsonc
{
  "version": 1,
  "defaults": {
    "cli": "claude",
    "resume": false,
    "idle_kill": 3600
  },
  "agents": {
    "ops_main": {
      "description": "Operations: Ansible roles, deployments, runbooks",
      "dir": "~/work/ops",
      "cli": "codex",
      "session": "ops",
      "window": "review",
      "terminal": "herdr",
      "groups": ["ops", "review"],
      "env": { "AWS_PROFILE": "ops" },
      "inherit_env": ["SSH_AUTH_SOCK"],
      "prompt": "Review the current change",
      "system_prompt": "Concentrate on deployment safety",
      "tools": {
        "claude": {
          "model": "sonnet",
          "args": ["--agent", "reviewer"]
        },
        "codex": {
          "model": "gpt-5.4",
          "reasoning": "high"
        }
      }
    },
    "old_helper": { "dir": "~/work/old", "disabled": true }
  }
}
```

Top-level keys: `version`, `defaults`, `agents`, `imports`, `system_prompt_file`, and
`cli_overrides` (global catalog only).

Supported agent fields:

| Field | Purpose |
|---|---|
| `description` | One line on what the agent is for, shown to other agents |
| `dir` | CLI working directory |
| `roaming` | Materialize one project-local instance per sender project |
| `roaming_dirs` | Array of project directories a roaming agent may run in (default: all) |
| `cli` | CLI selected by default |
| `terminal` | hcom terminal preset, or `here` |
| `terminal_command` | Raw terminal command containing `{script}` |
| `session` | Herdr workspace; ignored by other terminals (default: see [Terminal placement](#terminal-placement)) |
| `window` | Herdr tab; defaults to the instance name |
| `tag` | hcom group tag |
| `groups` | Catalog groups used by `hcom agent @<group>`, `hcom send @<group>`, and `hcom kill @<group>` |
| `model` | Default model passed to the selected CLI |
| `reasoning` | Reasoning effort for Claude, Antigravity, or Codex |
| `prompt` | Initial user prompt |
| `system_prompt` | Additional system prompt |
| `resume` | Resume the previous session by default |
| `continue` | Continue previous session with handoff summary by default |
| `env` | Environment variables merged by key |
| `inherit_env` | Variables copied from the caller's environment when set |
| `args` | Additional CLI arguments |
| `idle_kill` | Seconds of idle listening before hcom kills the instance (`0` or `false` disables) |
| `idle_kill_agent_only` | `true` applies `idle_kill` only to launches by another agent or send autostart |
| `disabled` | `true` treats the agent as undefined, see [Disabled agents](#disabled-agents) |
| `tools.<cli>` | Per-CLI `model`, `reasoning`, `prompt`, `system_prompt`, and `args` overrides |

The selected `tools.<cli>` profile replaces shared scalar values and appends its `args`. Command-line flags override both. Top-level `model`, `reasoning`, and `args` remain useful for agents that always use one CLI.

`reasoning` maps to `--effort` for Claude and Antigravity (`agy`), and to Codex's `model_reasoning_effort`. Other CLIs reject the field at launch; use `tools.<cli>.args` when that CLI has its own reasoning control. `--reasoning` overrides the catalog value.

`groups` is independent of `tag`: it does not change runtime display names or `hcom kill tag:...`. `hcom agent @<group>` launches every agent in a catalog group, `hcom send @<group> -- <text>` reaches the members in scope and starts stopped ones, and `hcom kill @<group>` terminates all active agents in that group. A running agent or catalog agent named like the group takes precedence over the group. An agent can belong to multiple catalog groups. Group membership merges additively across catalog layers and duplicate names are ignored. Group names use lowercase letters, numbers, and underscores.

## Disabled agents

`"disabled": true` switches an agent off without deleting its entry. hcom then treats the name as
undefined: no launch, resume, send autostart, roaming instance, group membership, `show`, listing,
or completion. The field merges like any other, so `"disabled": true` in `defaults` with
`"disabled": false` on one entry keeps only that entry enabled. `hcom agent list --all` still shows
disabled agents, marked `disabled`. A running instance stays an ordinary hcom agent: it receives
messages, can be attached, and can be killed by name. For a disabled roaming agent, pass the
materialized instance name itself.

## Idle autokill

`"idle_kill": <seconds>` in catalog defaults or an agent entry kills the launched instance like
`hcom kill` once it has been listening that long with nothing unread and no own `intent=request`
message still waiting for a reply. `0` or `false` disables it. `"idle_kill_agent_only": true` applies it
only when another agent launches the instance (its `hcom agent`, or send autostart), never to an
agent the user launches from a shell. Roaming agents restart on the next
send; others resume with `hcom r`. For a running local instance (not a subagent), set it with
`hcom config -i <name> idle_kill <seconds>`.

## Status columns

Agents often end each turn with a fixed block (`STATUS: WAITING`, `Next: ...`). Define columns for
it in `~/.hcom/config.toml`; when an agent goes idle, hcom applies each regex to its last reply
(Claude and Codex: the Stop hook's `last_assistant_message`; other CLIs: the transcript's last
exchange) and stores the value per instance, so it survives a stop:

```toml
[[status_column]]
name = "status"
regex = '^STATUS:\s*(\S+)'      # multi-line; capture group 1 (or the whole match) of the last match

[[status_column]]
name = "next"
regex = '^Next:\s*(.*)$'
reset = "turn"                  # "keep" (default): stays until a later reply matches again
```

`hcom agent list --status` adds one column per entry with the values of the agent's most recently
updated instance, shortened to one line (also in the `--for-agents` view). `--json` adds
`"status_columns": {"columns", "latest", "instances": {<instance>: [{name, value, updated_at}]}}`
with full values for every stored instance, roaming ones included. `hcom status` reports invalid
entries. Remote (relay) agents and instances without a catalog agent are not covered.

## Roaming agents

Set `"roaming": true` for a reusable role that needs an independent session in each project:

```jsonc
{
  "agents": {
    "reviewer": {
      "description": "Read-only roaming reviewer",
      "roaming": true,
      "cli": "codex",
      "env": {
        "DIPPY_CONFIG_ONLY": "~/.hcom/dippy/roaming-reviewer.dippy"
      }
    }
  }
}
```

A roaming definition must not set `dir`, `session`, or `window`; hcom owns its project placement.
For an agent sender, hcom starts from the sender instance's recorded directory. For an external
sender such as `bigboss`, it starts from the `hcom send` CWD. It chooses the nearest ancestor with
`.git` (a directory or gitfile), otherwise the nearest ancestor with `.hcom/agents.json`, otherwise
the start directory itself.

`hcom send --project-dir <DIR> @reviewer` uses the project root of `<DIR>` instead, so the instance
name and start directory are the same as for a sender inside that project. It affects only roaming
targets; the catalog is still read from the sender's CWD.

The instance name is `<name>_<project>_<hash>`. `<project>` is the root basename normalized to
lowercase ASCII with runs of other characters replaced by one underscore; `<hash>` is a 3-digit
number (100-999) derived from the SHA-256 of the root path, so roots with the same basename, such
as `~/.hcom` and `~/projects/hcom`, get different instances. `hcom send @reviewer` from
`~/projects/weather-app` therefore addresses `reviewer_weather_app_<hash>`. The send and
`hcom agent reviewer` print a stdout line such as
`Note: @reviewer is a roaming agent; in this project it is reviewer_weather_app_412 (use that name).`;
sends to the exact instance name print no note. Instances of the role in other projects are
separate agents and never receive the message.

The original message text keeps `@reviewer`, while stored mentions, thread memberships, request
watches, and delivery use the materialized name. `hcom agent reviewer`, `hcom agent show reviewer`,
and `hcom agent attach reviewer` resolve the current project the same way. `hcom list` marks each
running instance with its catalog agent (`reviewer_hcom_807 ↻reviewer`); in the `hcom agent list`
table the roaming entry shows its running instances in STATUS (`● 2 roaming: a, b`), and
`hcom agent list --json` lists them in `instances`.

If an existing instance with the materialized name already belongs to another project root, the
send fails instead of reaching the wrong project; only a send that addresses that roaming agent by
name, full name, or tag fails.

`"roaming_dirs": ["~/work/app", "~/work/tools"]` limits a roaming agent to project roots equal to
or inside one of the listed directories. Entries expand `~` and `$VAR` and resolve relative to the
catalog file, like `dir`. For any other project root, a send that addresses the agent (by CWD or
with `--project-dir`), `hcom agent <name>`, `hcom agent attach <name>`, and the restart of a
stopped instance (for example a thread member) fail with an error that names the agent, lists the
allowed directories, and suggests `--project-dir <dir>`; nothing is started and no message is
queued. A running instance addressed by its full name stays reachable. `hcom agent show` works
from anywhere, prints each `roaming_dirs:` entry, and marks a disallowed current project on its
`dir:` line; `hcom agent list` shows DIR `<project: ...>`, `--for-agents` appends
`(roaming_dirs: ...)` to the description, and `--json` adds `roaming_dirs`. Absent or empty, every
project is allowed; on a non-roaming agent the field is an error.
Sends route to running agents first, and the catalog is read only for unmatched names, tags (which
include stopped catalog agents), stopped thread members, or `--spawn-as`. An unreadable catalog
prints a warning and the send routes to running agents only. Broadcasts never start a roaming
agent. Catalog `env` values are transported to the
materialized process even when another AI agent triggers the launch; hcom does not interpret the
variables or provide a permission engine itself.

## Command-line flags

`hcom agent <name>` and `hcom agent show <name>` accept the following flags:

| Flag | Purpose |
|---|---|
| `--cli <tool>`, `--tool <tool>` | Select CLI (`claude`, `codex`, `gemini`, `opencode`, `kilo`, `pi`, `omp`, `agy`, `cursor`, `kimi`, `copilot`, `qoder`, `grok`, `hermes`) |
| `--dir <path>` | Working directory |
| `--terminal <preset>` | Terminal preset, or `here` |
| `--terminal-command <cmd>` | Raw terminal command with `{script}` (sets `HCOM_TERMINAL`) |
| `--session <name>` | Herdr workspace (empty string disables) |
| `--window <name>` | Herdr tab (defaults to agent name) |
| `--as <name>` | Launch under an alternate runtime instance name |
| `--tag <val>` | Runtime group tag forwarded to hcom |
| `--model <val>` | Forwarded model name |
| `--reasoning <val>` | Reasoning effort (Claude, Antigravity, and Codex) |
| `--hcom-prompt <text>` | Initial user prompt (overrides catalog `prompt`) |
| `--hcom-system-prompt <text>` | Invocation-local instructions (overrides catalog `system_prompt`) |
| `--env KEY=VALUE` | Extra environment variable (repeatable) |
| `--inherit-env <var>` | Copy a variable from the caller's environment (repeatable) |
| `--catalog <path>` | Use this file instead of the project catalog |
| `--no-project` | Ignore every enclosing project `.hcom/agents.json` |
| `--attach` | Focus the Herdr pane of an already running agent |
| `--restart` | Kill the running agent and wait for it to exit instead of reporting it |
| `--resume` | Resume previous session |
| `--continue` | Start clean session with handoff summary from previous session |
| `--last <N>` | Number of recent exchanges for `--continue` (overrides `continue_last`) |
| `--clean` | Start clean session (overrides configured resume or continue) |
| `--dry-run` | Print commands without launching anything |
| `[tool-args...]` | Arguments after `--` or unparsed flags are forwarded to the CLI |

`hcom agent list` accepts the following options:

| Option | Purpose |
|---|---|
| `@<group>` | Show only members of one catalog group |
| `--all` | Include agents from all reachable imports, including selective omissions |
| `--local` | Show only direct and imported agents from the current project |
| `--json` | Output full JSON array with effective configurations and live statuses |
| `--names` | Output agent names only, one per line |
| `--groups` | Output reachable catalog group names (`@<group>`), one per line |
| `--for-agents` | Output `<name>  <description>` format only (default for non-terminals and pipes) |
| `--for-humans` | Output full table even when stdout is not a terminal |
| `--status` | Add status columns, see [Status columns](#status-columns) |

`hcom agent show <name>` and `hcom agent attach <name>` accept the launch flags (`--as`, `--cli`,
`--catalog`, ...), so `hcom agent show ops_main --as ops_review` previews that variant.

## Imports

A catalog can import all agents or a selected subset from another catalog:

```json
{
  "imports": [
    {
      "from": "~/work/ops/.hcom/agents.json",
      "agents": ["ops_main"]
    },
    { "from": "../shared/.hcom/agents.json" }
  ],
  "agents": {
    "local_override": { "dir": ".", "cli": "codex" }
  }
}
```

Omitting `agents` imports all entries; an empty list imports none. Relative `from` paths use the importing catalog's directory. Imports are recursive, load before local entries, preserve the source catalog's defaults and path base, and reject cycles or unknown selected agents. Every imported or additive catalog discovers bundles in an `agents/` directory beside that catalog file; bundle-only agents participate in selective imports normally.

For normal listing, direct launch, and message routing, an import's `agents` list remains a visibility boundary. `hcom agent list --all` and `hcom agent @<group>` traverse every recursively reachable import and consider all agents, including entries omitted by a selective import. `--all` also works with `--names` and `--json`. This lets a global catalog act as a registry from which agents can be inspected or a project group can be started without switching to that project's directory. hcom does not scan the filesystem for unrelated project catalogs; they must be reachable through an import.

Addressability follows that same boundary. An agent defined only in a project catalog can be launched and messaged from inside its project, and from anywhere else only if a catalog in scope imports it. A selective import publishes exactly the listed agents across repositories and keeps the project's other agents private to that project. An unreachable name is reported as unknown with a note that catalog scope depends on the directory; hcom does not disclose to a caller out of scope whether the name exists elsewhere or in which catalog.

`hcom agent list --local` limits any listing format to the direct and imported agents of the enclosing project catalogs, excluding global and additive catalogs. Combine it with `--all` to include project-imported agents hidden by selective imports.

The table produced by `hcom agent list` shows each agent's effective CLI and model. An unset model appears as `-`; JSON output includes it as `model: null`. Per-CLI tool profiles are resolved before displaying values.

`hcom agent list --for-agents` prints one `<name>  <description>` line per agent (no CLI, model, directory, terminal, or status). It is the listing meant for another agent deciding where to delegate; an agent without a `description` shows `-`. Without either flag, an interactive terminal receives the table and any other output (a pipe, an agent shell) receives `--for-agents`; `--for-humans` forces the table. `--json`, `--names`, and `--groups` are unaffected. A multi-line catalog description is collapsed to one line on output.

## Private agent skills

Private skills live under `<bundle>/skills/`. Each immediate child directory containing `SKILL.md`
is listed in the lazy-loading manifest for CLIs without native bundle skill loading. Claude discovers
them through `<bundle>/.claude/skills` and `--add-dir`, so its prompt does not repeat that manifest.
User, project, and plugin skills remain available.

### Codex and Antigravity bundle compatibility (checked 2026-09-26 07:30 UTC)

Checked with Codex CLI 0.157.1 and Antigravity CLI (`agy`) 1.2.11. Both CLIs support native
`SKILL.md` skills, but neither discovers `<bundle>/skills/<skill>/SKILL.md` merely because hcom
passes `--add-dir <bundle>`:

| CLI | Native project skill location | What hcom currently does for bundle skills |
|---|---|---|
| Codex | `.agents/skills/<skill>/SKILL.md` in the working directory or an ancestor up to the repository root | Adds the bundle as a writable directory when external and lists its skills in the agent instructions |
| Antigravity CLI | `<workspace-root>/.agents/skills/<skill>/SKILL.md` | Lists the bundle's skills in the agent instructions; an external bundle is not added to the workspace (see Agent bundles) |

`--add-dir` is an access/workspace option, not a skill-directory option. A future switch to native
loading needs a CLI-recognized skill location for each agent and an isolated launch check before
removing the prompt manifest. Recheck this snapshot when either CLI changes. See the official
[Codex skill locations](https://learn.chatgpt.com/docs/build-skills) and
[Antigravity skill locations](https://antigravity.google/docs/skills).

Use one child directory per skill:

```text
.hcom/agents/ops_main/skills/
├── review/
│   ├── SKILL.md
│   └── references/
└── release/
    ├── SKILL.md
    └── scripts/
```

YAML frontmatter supplies `name` and `description`. Missing or malformed values fall back to the directory basename and first Markdown heading, then to `Agent-local skill; read SKILL.md for details.` `hcom agent show` warns about malformed metadata, duplicate names, and skipped symlinks that escape the bundle. `hcom agent list --json` exposes `{name, description, path}` entries.

Legacy `skills_dir` and `--skills-dir` are unsupported. Move each skill to `agents/<name>/skills/<skill>/SKILL.md`; old configurations produce a migration error.

## Instruction transport

| CLI | Invocation-local transport |
|---|---|
| Claude / Claude PTY | `--append-system-prompt` |
| Codex | appended to the launch bootstrap in `-c developer_instructions=...` |
| Gemini | per-instance `GEMINI_SYSTEM_MD` file |
| Pi | `--append-system-prompt` |
| OMP | `--append-system-prompt=...` |
| OpenCode / Kilo | per-instance Markdown path merged into inline `instructions` (`OPENCODE_CONFIG_CONTENT` / `KILO_CONFIG_CONTENT`) |
| Copilot | per-instance `COPILOT_CUSTOM_INSTRUCTIONS_DIRS` |
| Hermes | `HERMES_EPHEMERAL_SYSTEM_PROMPT` |
| Qoder | `--system-prompt` |
| Grok | prepended to `--rules` together with the launch bootstrap |
| Antigravity / Cursor / Kimi | marked fallback in the existing one-time hcom bootstrap |

Per-instance files are stored under `$HCOM_DIR/system-prompts/<tool>/<instance>/`. The fallback is an approximation: it is subordinate to genuine system/developer messages, though agents are instructed to prioritize it above ordinary task text. It is not emitted as a separate user task or meta-turn.

Use `hcom agent show <name> --cli <tool>` to inspect the exact effective command before launch.

## Starting, resuming, and messaging

The default start mode is clean. Set `"resume": true` in defaults or an agent entry to continue its stopped session natively. Set `"continue": true` to start a clean session with a synthesized handoff prompt summarizing the previous session (initial goal, modified files, and recent exchanges). `--resume`, `--continue`, and `--clean` override the catalog; if multiple occur, the last one wins. `--last <N>` controls how many recent exchanges are included in the continuation prompt (overriding the `continue_last` configuration value, which defaults to 5). When switching between different AI CLIs (for example, switching from Codex to Claude when hitting rate limits), use `--cli <new-cli> --continue` to carry over the previous session context. `--restart` first replaces a running instance, then applies the selected start mode.

An hcom-managed agent can invoke another AI CLI directly (`codex exec`, `opencode run`, ...). The child inherits the parent environment, but a hook whose tool differs from the launched tool, or that carries its own CLI's shell-only markers, scrubs the inherited identity and runs as a plain unlaunched session. This keeps nested CLI sessions from replacing the parent's session, inbox, status, or delivery binding.

An instance name is unique. Launching an already-running name reports its status and exits without opening another instance. To run one catalog definition concurrently, assign each instance a different name:

```bash
hcom agent ops_main --as ops_review
hcom agent ops_main --as ops_backend
hcom agent show ops_main --as ops_review # inspect the aliased command
```

`ops_main` remains the catalog key used to resolve configuration. The `--as` value becomes the runtime identity used by `hcom list`, messages, duplicate detection, `--restart`, `--attach`, and resume history. It is also the default Herdr tab name; an explicit catalog or CLI `window` still takes precedence. Address an aliased instance directly, for example `hcom send @ops_review -- "Review this"`. Catalog-driven message startup uses the canonical catalog name and does not invent or restart aliases unless requested via `--spawn-as`.

To start a catalog agent under an adhoc clone/alias name directly via send, use `--spawn-as <name>` (alias `--as <name>`):

```bash
hcom send @ops_main --spawn-as ops_main_review --intent request -- "Review the current change"
# or with the --as alias:
hcom send @ops_main --as ops_main_review --intent request -- "Review the current change"
```

If `ops_main_review` is already running, `hcom send` delivers directly to it without relaunching. If stopped or not yet running, it autostarts the catalog agent under that instance name and delivers the message once ready.

To launch several named agents together, add `groups` to their catalog definitions and target the group with `@`:

```bash
hcom agent @ops
hcom agent @ops --dry-run
hcom agent @ops --restart --clean
```

Flags are shared by every member, except `--as` and `--attach`, which are invalid for group launches. Members are processed in name order; already-running agents count as successful. A failure does not prevent subsequent members from launching, but the command returns exit code 1 after printing its summary. Group launches require separate terminal panes and reject `terminal: here`.

A targeted message starts a missing or stopped catalog agent before delivery:

```bash
hcom send @ops_main --intent request -- "Review the current change"
```

This works for direct names, catalog tag groups, multiple recipients, and stopped catalog members in an existing thread. Unknown names fail without storing the message. Broadcasts address only currently deliverable instances and never start the whole catalog.

For an autostarted target, `Sent to:` means the initial event was acknowledged during the bounded
post-start check. `Queued; delivery pending:` means the check expired first; the message remains
stored and the delivery loop continues after the command returns.

When the autostart begins a clean session (the catalog sets neither `resume` nor `continue`), send
adds `Note: <name> started with an empty context; it does not remember earlier sessions.`, so the
sender includes the context the agent needs. A target that was already running, or that resumes or
continues a session, gets no such note.

## Self handoff

A catalog agent can replace itself with a clean session that starts from a prompt it writes:

```bash
hcom handoff "Continue with step 3 of PLAN.md; steps 1-2 are committed."
hcom handoff --cli claude < handoff.md   # prompt from stdin, restart on another CLI
hcom handoff --dry-run "..."             # print the relaunch, stop nothing
```

hcom checks the relaunch first, then runs `hcom agent <HCOM_AGENT_NAME> --as <HCOM_INSTANCE_NAME>
--restart --clean --hcom-prompt <prompt>` from the agent's recorded directory, detached from the
agent it kills. The catalog name is the one recorded at launch, or the agent's own `HCOM_AGENT_NAME`
when none is recorded. The successor is the same catalog agent under the same instance name, so `--as`
aliases and roaming instances keep their names. Without `--cli`, it passes `--cli <tool>` with the CLI
the agent runs on now, so an agent started with a non-default `--cli` keeps it. It also passes the `--model` recorded at
launch, except when `--cli` switches to another CLI. The prompt is its
initial prompt. Run it as the last action of a turn; its output is logged to
`.tmp/logs/handoff-<name>.log` in the hcom data directory (`~/.hcom/.tmp/logs/` by default). Each
handoff that passes validation logs a life event with
action `handoff` when the relaunch starts (`hcom events --action handoff`).
Only agents started by `hcom agent` or send autostart (or resumed or forked from one) can hand off;
others get an error and keep running. `--restart` stops the old agent through its tracked process,
so an agent without one keeps running and the log shows the failed relaunch. With `auto_approve`,
`hcom handoff` is approved like the other safe hcom commands.

## Terminal placement

`terminal` selects the launch backend. `session` and `window` configure Herdr placement.

hcom chooses the launch strategy in this order:

1. `terminal_command`: pass the raw command through `HCOM_TERMINAL`
2. explicit `terminal`: launch through that terminal preset
3. hcom's configured default terminal

For Herdr, `session` selects or creates the space (called a workspace by the CLI), `window` selects or creates the tab, and each agent runs in a pane split inside that tab. Without `session`, the workspace is named after the agent's own `dir` (a roaming agent's `dir` is its project root); an agent without `dir` uses the caller's project name. Unless `window` is configured explicitly, each agent gets a tab named after the agent. This placement also applies when Herdr comes from hcom's configured default, including nested launches and message autostart; the launching agent's workspace and tab are not inherited. `hcom r` returns an agent to its recorded workspace and tab, and `hcom f` opens a tab named after the fork in that workspace. If no Herdr server is running at launch time, hcom automatically starts `herdr server` headless in the background (enabled by default; toggle with `hcom config herdr_autostart true|false` or `HCOM_HERDR_AUTOSTART`). Other terminal presets ignore `session` with a warning. A catalog agent with a terminal preset (explicit or configured) always opens its own pane or window, even when launched from a human shell; `terminal: here` runs it in the invoking terminal. Managed agents retain normal hcom lifecycle behavior, including closing their pane through `hcom kill`. After the agent exits, its new window or pane keeps a `bash -l` open by default; `hcom config keep_shell_on_exit false` (or `HCOM_KEEP_SHELL_ON_EXIT=0`) closes it on exit code 0 and keeps the shell only after a failure.

For Herdr-recognized tools, hcom identifies the outer PTY process to Herdr. Herdr screen manifests and native integrations manage working, idle, blocked state and session-resume metadata. The hcom `pane.report_agent` fallback is reserved for tools Herdr does not recognize.

Known issue, Codex in Herdr (seen with Codex 0.172.0): at startup Codex sends a Kitty graphics query (`ESC _Gi=31,...`) and Herdr answers `ESC _Gi=31;OK ESC \`. Codex usually reads the answer itself. Rarely, timing goes wrong and the answer ends up in the Codex prompt as typed text `Gi=31;OK`. hcom then reports `launch_blocked` (`screen_settled_not_ready`), and messages stay queued because the prompt is not empty. Clear the prompt in the agent's pane and the queued messages are delivered. This is Codex/Herdr behavior; hcom does not filter it.

For `terminal: orca`, hcom creates one unfocused tab in the local Orca runtime
and selects the registered folder workspace matching the agent's canonical
working directory. Orca is the terminal UI only: hcom still owns identity,
hooks, delivery, and lifecycle. `session` and `window` are ignored with the
normal non-multiplexer warning. Remote Orca selectors are rejected; start the
desktop app or a local `orca serve` runtime before launching. The runtime must
advertise `terminal.create-interactive-agent.v1` and
`terminal.create-folder-workspace.v1`. If the canonical agent directory is not
registered yet, hcom asks Orca to add it automatically as a folder workspace;
this does not create a Git worktree.

## Shell completions

Generate shell completions for the entire `hcom` CLI (all commands, agents, groups, and running instances):

```bash
# Bash (eval in ~/.bashrc or install into completions dir)
eval "$(hcom completions bash)"
# or: hcom completions bash > ~/.local/share/bash-completion/completions/hcom

# Zsh
hcom completions zsh > ~/.zsh/completions/_hcom

# Fish
hcom completions fish > ~/.config/fish/completions/hcom.fish
```

To complete only agent names and catalog groups without other commands, `hcom agent completions bash|zsh|fish` remains available.
