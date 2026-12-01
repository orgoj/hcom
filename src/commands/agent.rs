//! `hcom agent` — named agent catalog.
//!
//! Catalog loading and named-agent lifecycle commands.

use std::collections::{BTreeMap, BTreeSet};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::db::HcomDb;
use crate::shared::{SenderIdentity, SenderKind};
use crate::status_columns::StoredColumns;

const GLOBAL_FILE: &str = "agents.json";
const PROJECT_DIR: &str = ".hcom";
const PROJECT_FILE: &str = "agents.json";
const EXTRA_CATALOGS_ENV: &str = "HCOM_AGENT_CATALOGS";
pub(crate) const CATALOG_LAUNCH_ENV: &str = "HCOM_CATALOG_LAUNCH_ENV";
/// PID of the `hcom agent` process that set CATALOG_LAUNCH_ENV: only its
/// direct child applies that env, never a process that merely inherited it.
pub(crate) const CATALOG_LAUNCH_PARENT_ENV: &str = "HCOM_CATALOG_LAUNCH_PARENT";
const DEFAULT_CLI: &str = "claude";
pub(crate) const DIPPY_POLICY_CWD: &str = "DIPPY_POLICY_CWD";
/// Catalog name an agent was launched from; differs from HCOM_INSTANCE_NAME
/// under `--as` and for roaming agents. The launcher defaults it to the
/// instance name for launches outside the catalog.
pub(crate) const AGENT_NAME_ENV: &str = "HCOM_AGENT_NAME";
/// Herdr workspace and tab one launch places its agent into.
pub(crate) const HERDR_WORKSPACE_ENV: &str = "HCOM_HERDR_WORKSPACE";
pub(crate) const HERDR_TAB_ENV: &str = "HCOM_HERDR_TAB";

// ── CLI entry ───────────────────────────────────────────────────────────

#[derive(clap::Parser, Debug)]
#[command(name = "agent", about = "Launch named agents from a JSON catalog")]
pub struct AgentArgs {
    /// Agent name or subcommand, plus flags forwarded to hcom
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub args: Vec<String>,
}

pub fn help_text() -> String {
    format!(
        "Usage:
  hcom agent <name> [flags] [tool-args...]   Launch a catalog agent (no-op if already running)
  hcom agent @<group> [flags]                Launch every agent in a catalog group
  hcom agent list [@<group>] [--all] [--local] [--json] [--names|--groups]
                 [--for-agents|--for-humans] [--status]
                                             Catalog entries, filtered names, or reachable groups
  hcom agent show <name> [flags]             Effective config and the exact command
  hcom agent attach <name> [flags]           Focus a running agent's Herdr pane
  hcom agent edit [--project]                Open a catalog in $VISUAL or $EDITOR (default vi;
                                             creates a starter file)
  hcom agent completions [bash|zsh|fish]     Shell completion for agent names (default: bash)

  show and attach accept the launch flags below (--as, --cli, --catalog, ...).
  A roaming name resolves to <name>_<project>_<hash> for the current directory;
  for a disabled roaming agent pass that instance name itself.

Agent fields (in an \"agents\" entry or in \"defaults\"):
  description, cli, dir, model, reasoning, prompt, system_prompt, terminal,
  terminal_command, session, window, tag, groups, env, inherit_env, args,
  resume, continue, idle_kill, idle_kill_agent_only, roaming, roaming_dirs, disabled, tools.
  Top level: version, defaults, agents, imports, system_prompt_file, and
  cli_overrides (global catalog only).

Catalog and bundles (weakest to strongest, regardless of launch directory):
  1. built-in defaults (cli={DEFAULT_CLI})
  2. \"defaults\" in ~/.hcom/{GLOBAL_FILE}          (override path: HCOM_AGENTS_FILE)
  3. matching catalog \"defaults\"
  4. the named agent entry
  5. global cli_overrides maps the catalog CLI once (explicit --cli bypasses it)
  6. the matching tools.<effective-cli> profile (exact key, else an alias: agy = antigravity)
  7. command-line flags

  Steps 3-4 repeat for each matching imported, additive, or project catalog in
  catalog order. A catalog's \"defaults\" apply to every agent it defines and to
  every agent it brings in - by import, or as the enclosing project of a nested
  .hcom. Imports are recursive and apply before the importing file's
  local entries; {EXTRA_CATALOGS_ENV} catalogs apply left to right. Project
  .hcom discovery is Git-independent: every .hcom on the path from the launch
  directory up applies, outermost weakest, so a nested project also addresses
  the enclosing project's agents. Global defaults remain the lowest catalog
  layer for a project agent whether hcom runs inside or outside that project.
  env and args merge; later scalar values replace earlier ones. In particular,
  system_prompt replaces rather than appends, and an explicit empty string clears it.
  A top-level \"system_prompt_file\" reads a catalog-wide default from a UTF-8
  file relative to that catalog. Inline defaults.system_prompt overrides it.

  Every catalog may use \"imports\" to reference all or selected agents from other
  catalogs: [{{\"from\": \"../shared/agents.json\", \"agents\": [\"builder\"]}}]; without
  \"agents\" every entry is imported, [] imports none. A project agent is
  addressable, by `hcom agent` and by `hcom send`, from inside its project, and
  elsewhere only where a catalog in scope imports it - a selective import's \"agents\" list keeps the project's other agents
  private to that project.
  Sidecar: <stem>.local.json beside any catalog (agents.json -> agents.local.json,
  e.g. gitignored for temporary changes) is merged into it as its strongest part:
  defaults and entries merge like a later catalog, it may add or disable agents,
  and it keeps that catalog's scope. It may not use \"imports\"; cli_overrides only
  beside the global catalog. `hcom agent show` lists it under sources.
  A sibling agents/<name>/SOUL.md also defines an agent and is appended to its
  system instructions after the catalog system_prompt. Bundle-local skills are
  discovered from agents/<name>/skills/*/SKILL.md. AGENTS.md is not a fallback.
  Claude launches create .claude/skills -> ../skills if absent and pass the
  bundle through --add-dir; Claude loads those skills natively, without a
  duplicate skill manifest in the prompt. Existing .claude/skills is left alone.
  A project agent ignores a
  same-named non-project entry but still inherits global defaults.
  External bundles are granted through each CLI's additional-workspace mechanism,
  except agy and antigravity: they get no --add-dir, because AGY runs run_command
  in the lexicographically first workspace dir, which would be the bundle; the
  bundle stays reachable as files outside the workspace.
  Every launched agent receives HCOM_INSTANCE_NAME (its actual name) and
  HCOM_AGENT_NAME (the catalog name it started from; under --as or roaming it
  differs from the instance name, outside the catalog both are equal). Resume
  keeps both, a fork keeps HCOM_AGENT_NAME, and children set their own.
  Catalog-launched agy/antigravity also receive DIPPY_POLICY_CWD: the canonical
  catalog dir, independent of --dir overrides and tool Cwd.
  Tracked hcom r restores that scope from the stopped instance snapshot.
  A direct hcom r (or hcom recover) of a catalog instance also gets the agent's
  current catalog env, resolved from the directory it resumes in (not a fork).
  Relative import paths resolve against the importing file. Relative \"dir\" resolves
  against $HOME globally, the parent of project .hcom (also when imported), or its
  file for other catalogs.
  ~ and $VAR are expanded.

Local CLI replacement:
  Only the global catalog accepts top-level \"cli_overrides\": {{\"codex\": \"claude\"}}.
  Applies to named launches, groups, and send autostart; running instances stay as they are.
  Replacements do not chain. --cli/--tool wins; remove the mapping to restore catalog choices.
  The target tools.<cli> profile supplies CLI-specific settings. Shared model/reasoning/args
  still apply: move CLI-specific values into tools.<cli>. Direct hcom r/f use the saved tool.
  Use --restart --continue to switch an existing agent with a handoff summary.

Roaming agents:
  \"roaming\": true defines a project-local archetype without dir/session/window.
  A targeted send to @<name> resolves the sender's Git/project root and addresses
  <name>_<project>_<hash>: <project> is the root's basename, <hash> a 3-digit
  number (100-999) from SHA-256 of its path, so roots with the same basename differ.
  Missing instances start in that root. Broadcasts never start them.
  Send and hcom agent <name> print a Note line on stdout naming that instance.
  The agent list table shows its running instances in STATUS
  (\"● 2 roaming: a, b\"; --json: \"instances\"); hcom list marks each with ↻<name>.
  \"roaming_dirs\": [\"~/work/app\", ...] allows only project roots equal to or inside
  a listed dir (~, $VAR, catalog-relative). Elsewhere send, launch, attach and restart
  fail, list the allowed dirs and suggest --project-dir <dir>; nothing starts or queues.
  show, list (DIR <project: ...>, --for-agents, --json \"roaming_dirs\") display them.
  Catalog env values are passed to the materialized process; for an isolated Dippy
  policy use \"env\": {{\"DIPPY_CONFIG_ONLY\": \"/path/to/policy.dippy\"}}.

Disabled agents:
  \"disabled\": true in catalog defaults or an agent entry makes hcom treat the agent as
  undefined: no launch, resume, send autostart, roaming, group membership, show,
  listing or completion. It merges like other fields; a later layer's false re-enables it.
  A running instance stays an ordinary instance: messageable, killable, attachable.

Catalog groups:
  \"groups\": [\"review\", \"all\"] assigns groups independently of the runtime
  messaging \"tag\". Group launch traverses all recursively reachable imports,
  including agents omitted by a selective import's \"agents\" list.
  hcom send @<group> -- <text> reaches only the group's members in scope and
  starts stopped ones; a running or catalog agent with that name wins.

Listing:
  @<group>                  Show only members of one catalog group
  --all                     Include all agents from recursively reachable imports,
                            and disabled agents marked as disabled
  --local                   Show only project agents, direct and imported
  --for-agents              Name and \"description\" only, for another agent to read
  --for-humans              Full table, even when output is not a terminal
  Without either flag, a terminal gets the table and anything else --for-agents.
  Table output shows the effective model; JSON also includes reasoning.
  --status                  Add status columns: values taken from each agent's
                            last reply by [[status_column]] tables in config.toml
                            (name, regex, reset = \"keep\" | \"turn\"). The table and
                            --for-agents show the latest instance's values shortened;
                            --json adds \"status_columns\": {{\"columns\", \"latest\",
                            \"instances\": {{<instance>: [{{name, value, updated_at}}]}}}}
                            in full. Remote (relay) agents and instances without a
                            catalog agent are not covered.

Flags:
  --cli, --tool <tool>      claude | codex | gemini | ... (default: {DEFAULT_CLI})
  --dir <path>              Working directory
  --terminal <preset>       hcom terminal preset, or \"here\"
  --terminal-command <cmd>  Raw terminal command with {{script}} (passed via HCOM_TERMINAL)
  --session <name>          Herdr space/workspace; empty string disables
  --window <name>           Herdr tab (default: agent name)
  --as <name>               Run under a different instance name
  --tag / --model <val>     Forwarded to hcom / the tool
  --reasoning <val>         Reasoning effort (Claude, Antigravity, and Codex)
  --hcom-prompt <text>      Initial user prompt (catalog key: prompt)
  --hcom-system-prompt <text>
                            Invocation-local instructions (catalog key: system_prompt)
  --env K=V                 Extra environment variable (repeatable)
  --inherit-env <var>       Inherit environment variable from caller (repeatable)
  --catalog <path>          Use this file instead of the project catalog
  --no-project              Ignore every enclosing project .hcom/{PROJECT_FILE}
  --attach                  Focus the agent's Herdr pane when it is already running
  --restart                 Kill a running agent and wait for it to exit instead of reporting it
  --resume                  Continue the agent's previous session
  --continue                Start a clean session with handoff summary from previous session
  --clean                   Start a clean session (overrides configured resume/continue)
  --last <N>                Number of recent exchanges for --continue (overrides config continue_last)
  --dry-run                 Print the commands without running anything

  Any other flag is forwarded verbatim to `hcom <cli>`.

Catalog tool profiles:
  \"tools\": {{ \"claude\": {{ \"model\": \"sonnet\", \"reasoning\": \"high\" }} }}
  The profile for the effective --cli may set model, reasoning, prompt,
  system_prompt, and args. Reasoning maps to --effort for Claude/Antigravity
  and model_reasoning_effort for Codex.
  Common fields are applied first, then the tool profile, then command-line flags.

Start mode:
  \"resume\": true|false or \"continue\": true|false may be set in catalog defaults or an agent entry.
  Unset falls back to false (clean); --resume, --continue, and --clean override the catalog.

Idle autokill:
  \"idle_kill\": <seconds> in catalog defaults or an agent entry kills the launched instance
  like `hcom kill` once it has been listening that long with nothing unread and no own
  intent=request message still waiting for a reply. 0 or false disables it.
  \"idle_kill_agent_only\": true applies it only to launches by another agent (its
  hcom agent, or send autostart), never to an agent the user launches from a shell.
  Roaming agents restart on the next send; others resume with hcom r.
  For a running local instance (not a subagent): hcom config -i <name> idle_kill <seconds>.

Terminal strategy, in order:
  1. terminal_command set          -> hcom launches with HCOM_TERMINAL=<cmd>
  2. terminal preset selected      -> hcom launches through that preset
  3. otherwise                     -> hcom uses its configured default terminal

For Herdr, session selects the space (workspace), window selects the tab, and the agent
runs in a split pane. Other presets ignore session and window.
Without session, the workspace is named after the agent's dir (a roaming agent's dir is
its project); an agent without dir uses the caller's project name.
Configured-default Herdr launches use the catalog placement, not a parent agent's location.
`hcom r` returns an agent to its recorded workspace and tab; `hcom f` opens a tab named
after the fork in that workspace. No launch inherits its caller's placement.

An instance name is unique: launching one that already runs prints its status and exits 0.
Use --as <name> to launch the same catalog definition as another independent instance."
    )
}

pub fn cmd_agent(args: &AgentArgs, ctx: &crate::shared::CommandContext) -> i32 {
    let by_agent = ctx
        .identity
        .as_ref()
        .is_some_and(|id| id.kind == crate::shared::SenderKind::Instance);
    match run(&args.args, by_agent) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("Error: {e:#}");
            1
        }
    }
}

/// `by_agent`: the caller is an hcom instance, not a user's shell.
fn run(argv: &[String], by_agent: bool) -> Result<i32> {
    let Some(first) = argv.first().map(|s| s.as_str()) else {
        println!("{}", help_text());
        return Ok(0);
    };

    match first {
        "list" => cmd_list(&argv[1..]),
        "show" => cmd_show(&argv[1..]),
        "attach" => cmd_attach(&argv[1..]),
        "edit" => cmd_edit(&argv[1..]),
        "completions" => cmd_completions(&argv[1..]),
        _ if first.starts_with('-') => {
            println!("{}", help_text());
            Ok(0)
        }
        group if group.starts_with('@') => cmd_launch_group(&group[1..], &argv[1..], by_agent),
        name => cmd_launch(name, &argv[1..], by_agent),
    }
}

// ── Catalog model ───────────────────────────────────────────────────────

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentDef {
    description: Option<String>,
    dir: Option<String>,
    roaming: Option<bool>,
    /// Project roots a roaming agent may materialize in (each root equal to
    /// or inside one entry); absent or empty allows every project.
    roaming_dirs: Option<Vec<String>>,
    /// true hides the entry from the catalog as if it were not defined.
    disabled: Option<bool>,
    #[serde(default)]
    skills_dir: Option<serde_json::Value>,
    cli: Option<String>,
    terminal: Option<String>,
    terminal_command: Option<String>,
    session: Option<String>,
    window: Option<String>,
    tag: Option<String>,
    #[serde(default)]
    groups: Vec<String>,
    model: Option<String>,
    reasoning: Option<String>,
    prompt: Option<String>,
    system_prompt: Option<String>,
    resume: Option<bool>,
    #[serde(rename = "continue")]
    continue_session: Option<bool>,
    /// Seconds idle before hcom kills the instance; 0 or false disables.
    idle_kill: Option<serde_json::Value>,
    /// true applies `idle_kill` only to launches by another agent.
    idle_kill_agent_only: Option<bool>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    inherit_env: Vec<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    tools: BTreeMap<String, ToolDef>,
    #[serde(skip)]
    agent_dir: Option<String>,
    #[serde(skip)]
    instructions: Option<String>,
    #[serde(skip)]
    instructions_content: Option<String>,
    #[serde(skip)]
    cli_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolDef {
    model: Option<String>,
    reasoning: Option<String>,
    prompt: Option<String>,
    system_prompt: Option<String>,
    #[serde(default)]
    args: Vec<String>,
}

impl ToolDef {
    fn merge_from(&mut self, over: &ToolDef) {
        if over.model.is_some() {
            self.model = over.model.clone();
        }
        if over.reasoning.is_some() {
            self.reasoning = over.reasoning.clone();
        }
        if over.prompt.is_some() {
            self.prompt = over.prompt.clone();
        }
        if over.system_prompt.is_some() {
            self.system_prompt = over.system_prompt.clone();
        }
        self.args.extend(over.args.iter().cloned());
    }
}

impl AgentDef {
    fn merge_from(&mut self, over: &AgentDef) {
        macro_rules! take {
            ($($f:ident),+ $(,)?) => {$(
                if over.$f.is_some() {
                    self.$f = over.$f.clone();
                }
            )+};
        }
        take!(
            description,
            dir,
            roaming,
            roaming_dirs,
            disabled,
            cli,
            terminal,
            terminal_command,
            session,
            window,
            tag,
            model,
            reasoning,
            prompt,
            system_prompt,
            resume,
            continue_session,
            idle_kill,
            idle_kill_agent_only,
            agent_dir,
            instructions,
            instructions_content
        );
        for (k, v) in &over.env {
            self.env.insert(k.clone(), v.clone());
        }
        for var in &over.inherit_env {
            if !self.inherit_env.contains(var) {
                self.inherit_env.push(var.clone());
            }
        }
        for group in &over.groups {
            if !self.groups.contains(group) {
                self.groups.push(group.clone());
            }
        }
        self.args.extend(over.args.iter().cloned());
        for (tool, profile) in &over.tools {
            self.tools
                .entry(tool.clone())
                .or_default()
                .merge_from(profile);
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    #[serde(default)]
    #[allow(dead_code)]
    version: Option<u32>,
    system_prompt_file: Option<String>,
    #[serde(default)]
    cli_overrides: BTreeMap<String, String>,
    #[serde(default)]
    imports: Vec<CatalogImport>,
    #[serde(default)]
    defaults: AgentDef,
    #[serde(default)]
    agents: BTreeMap<String, AgentDef>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogImport {
    from: String,
    /// Omitted imports every agent; an empty list intentionally imports none.
    agents: Option<Vec<String>>,
}

#[derive(Debug)]
struct CatalogFile {
    path: PathBuf,
    label: String,
    catalog: Catalog,
    /// Agents this file's `defaults` apply to: its own entries plus every agent
    /// it brought in, by import or as an enclosing project catalog.
    defaults_apply_to: BTreeSet<String>,
    /// The `<stem>.local.json` merged into `catalog`, when present.
    sidecar: Option<PathBuf>,
}

/// Expand `~` and `$VAR`, then absolutize against `base`.
fn expand_path(raw: &str, base: &Path) -> String {
    let expanded = expand_vars(raw);
    let expanded = if let Some(rest) = expanded.strip_prefix("~/") {
        match home_dir() {
            Some(home) => home.join(rest).to_string_lossy().into_owned(),
            None => expanded,
        }
    } else if expanded == "~" {
        home_dir()
            .map(|h| h.to_string_lossy().into_owned())
            .unwrap_or(expanded)
    } else {
        expanded
    };

    let p = PathBuf::from(&expanded);
    if p.is_absolute() {
        expanded
    } else {
        normalize(&base.join(p)).to_string_lossy().into_owned()
    }
}

/// Drop `.` and resolve `..` lexically (no filesystem access, no symlink
/// resolution — the directory may not exist yet).
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn expand_vars(raw: &str) -> String {
    let bytes: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != '$' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        let (name, next) = if bytes.get(i + 1) == Some(&'{') {
            match bytes[i + 2..].iter().position(|c| *c == '}') {
                Some(end) => (
                    bytes[i + 2..i + 2 + end].iter().collect::<String>(),
                    i + 3 + end,
                ),
                None => (String::new(), i + 1),
            }
        } else {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_alphanumeric() || bytes[j] == '_') {
                j += 1;
            }
            (bytes[i + 1..j].iter().collect::<String>(), j)
        };
        if name.is_empty() {
            out.push('$');
            i += 1;
            continue;
        }
        out.push_str(&std::env::var(&name).unwrap_or_default());
        i = next;
    }
    out
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// `<stem>.local.json` next to a catalog: a gitignored override merged into it.
fn sidecar_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = name.strip_suffix(".json").unwrap_or(&name);
    path.with_file_name(format!("{stem}.local.json"))
}

fn load_catalog_file(path: &Path, base: &Path, label: String) -> Result<CatalogFile> {
    let mut catalog = parse_catalog(path, base, &label)?;
    let mut defaults_apply_to: BTreeSet<String> = catalog.agents.keys().cloned().collect();
    let sidecar = sidecar_path(path);
    let sidecar = if sidecar.is_file() {
        let over = parse_catalog(&sidecar, base, &label)?;
        if !over.imports.is_empty() {
            bail!(
                "imports are not supported in a sidecar catalog: {}",
                sidecar.display()
            );
        }
        catalog.defaults.merge_from(&over.defaults);
        for (name, def) in &over.agents {
            defaults_apply_to.insert(name.clone());
            catalog
                .agents
                .entry(name.clone())
                .or_default()
                .merge_from(def);
        }
        catalog.cli_overrides.extend(over.cli_overrides);
        Some(sidecar)
    } else {
        None
    };

    let agents_dir = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("agents");
    if agents_dir.is_dir() {
        for entry in std::fs::read_dir(&agents_dir)
            .map_err(|e| anyhow::anyhow!("cannot read {}: {e}", agents_dir.display()))?
        {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let dir = std::fs::canonicalize(entry.path()).unwrap_or_else(|_| entry.path());
            let instructions = dir.join("SOUL.md");
            let instructions_declared = match std::fs::symlink_metadata(&instructions) {
                Ok(_) => true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) => {
                    bail!(
                        "cannot inspect agent bundle instructions {}: {e}",
                        instructions.display()
                    );
                }
            };
            if instructions_declared {
                if !crate::identity::is_valid_base_name(&name) {
                    bail!("invalid agent bundle name '{}': {}", name, dir.display());
                }
                catalog.agents.entry(name.clone()).or_default();
                defaults_apply_to.insert(name.clone());
            }
            if let Some(def) = catalog.agents.get_mut(&name) {
                def.agent_dir = Some(dir.to_string_lossy().into_owned());
                if instructions_declared {
                    let content = std::fs::read_to_string(&instructions).map_err(|e| {
                        anyhow::anyhow!(
                            "cannot read agent bundle instructions {}: {e}",
                            instructions.display()
                        )
                    })?;
                    def.instructions = Some(instructions.to_string_lossy().into_owned());
                    def.instructions_content = Some(content);
                }
            }
        }
    }
    Ok(CatalogFile {
        path: path.to_path_buf(),
        label,
        catalog,
        defaults_apply_to,
        sidecar,
    })
}

/// Parse and validate one catalog file; a missing file is an empty catalog.
fn parse_catalog(path: &Path, base: &Path, label: &str) -> Result<Catalog> {
    let mut catalog: Catalog = if path.is_file() {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("cannot read {}: {e}", path.display()))?;
        serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("invalid JSON in {}: {e}", path.display()))?
    } else {
        Catalog::default()
    };

    if !catalog.cli_overrides.is_empty() && label != "global" {
        bail!(
            "cli_overrides is only supported in the global catalog: {}",
            path.display()
        );
    }
    let mut overrides = BTreeMap::new();
    for (source, target) in &catalog.cli_overrides {
        let parse = |name: &str| -> Result<crate::tool::Tool> {
            let tool = name
                .parse::<crate::tool::Tool>()
                .map_err(|e| anyhow::anyhow!("invalid cli_overrides in {}: {e}", path.display()))?;
            if tool == crate::tool::Tool::Adhoc {
                bail!(
                    "invalid cli_overrides in {}: adhoc is not a launchable CLI",
                    path.display()
                );
            }
            Ok(tool)
        };
        let source = catalog_cli_name(parse(source)?);
        let target = catalog_cli_name(parse(target)?);
        if overrides.insert(source.clone(), target).is_some() {
            bail!(
                "duplicate cli_overrides source '{source}' in {}",
                path.display()
            );
        }
    }
    catalog.cli_overrides = overrides;

    if let Some(raw) = catalog.system_prompt_file.as_deref() {
        if raw.trim().is_empty() {
            bail!("empty system_prompt_file in {}", path.display());
        }
        let catalog_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let prompt_path = PathBuf::from(expand_path(raw, catalog_dir));
        let prompt = std::fs::read_to_string(&prompt_path).map_err(|e| {
            anyhow::anyhow!(
                "cannot read system prompt {} referenced by {}: {e}",
                prompt_path.display(),
                path.display()
            )
        })?;
        if catalog.defaults.system_prompt.is_none() {
            catalog.defaults.system_prompt = Some(prompt);
        }
    }

    for (owner, def) in std::iter::once(("defaults", &catalog.defaults)).chain(
        catalog
            .agents
            .iter()
            .map(|(name, def)| (name.as_str(), def)),
    ) {
        for group in &def.groups {
            if !crate::identity::is_valid_base_name(group) {
                bail!(
                    "invalid agent group '{group}' in {owner}: use lowercase letters, numbers, and underscore"
                );
            }
        }
    }

    // Resolve `dir` while we still know which file it came from.
    if let Some(dir) = catalog.defaults.dir.take() {
        catalog.defaults.dir = Some(expand_path(&dir, base));
    }
    for dir in catalog.defaults.roaming_dirs.iter_mut().flatten() {
        *dir = expand_path(dir, base);
    }
    reject_legacy_skills_dir(&catalog.defaults, "defaults", path)?;
    validate_idle_kill(&catalog.defaults, "defaults", path)?;
    for (name, def) in catalog.agents.iter_mut() {
        if let Some(dir) = def.dir.take() {
            def.dir = Some(expand_path(&dir, base));
        }
        for dir in def.roaming_dirs.iter_mut().flatten() {
            *dir = expand_path(dir, base);
        }
        reject_legacy_skills_dir(def, "agent", path)?;
        validate_idle_kill(def, &format!("agent '{name}'"), path)?;
    }

    Ok(catalog)
}

/// Load a catalog and its imports in precedence order. Imports are expanded
/// before the importing file, and may themselves import other catalogs.
#[cfg(test)]
fn load_catalog_tree(
    path: &Path,
    base: &Path,
    label: String,
    stack: &mut Vec<PathBuf>,
) -> Result<Vec<CatalogFile>> {
    load_catalog_tree_with_mode(path, base, label, stack, false)
}

fn load_catalog_tree_with_mode(
    path: &Path,
    base: &Path,
    label: String,
    stack: &mut Vec<PathBuf>,
    include_all_import_agents: bool,
) -> Result<Vec<CatalogFile>> {
    let absolute = if path.is_absolute() {
        normalize(path)
    } else {
        normalize(&base.join(path))
    };
    let identity = std::fs::canonicalize(&absolute).unwrap_or_else(|_| absolute.clone());
    if let Some(pos) = stack.iter().position(|p| p == &identity) {
        let mut cycle = stack[pos..]
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>();
        cycle.push(identity.display().to_string());
        bail!("catalog import cycle: {}", cycle.join(" -> "));
    }

    stack.push(identity);
    let result = (|| {
        let file_base = absolute
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut current = load_catalog_file(&absolute, base, label.clone())?;
        let imports = std::mem::take(&mut current.catalog.imports);
        let mut files = Vec::new();

        for import in imports {
            let imported_path = PathBuf::from(expand_path(&import.from, &file_base));
            let imported_label = format!("import:{}", imported_path.display());
            let imported_base = catalog_relative_base(&imported_path);
            let mut imported = load_catalog_tree_with_mode(
                &imported_path,
                &imported_base,
                imported_label,
                stack,
                include_all_import_agents,
            )?;
            if let Some(selected) = import.agents {
                let selected: BTreeSet<String> = selected.into_iter().collect();
                let available: BTreeSet<String> = imported
                    .iter()
                    .flat_map(|f| f.catalog.agents.keys().cloned())
                    .collect();
                let missing = selected.difference(&available).cloned().collect::<Vec<_>>();
                if !missing.is_empty() {
                    bail!(
                        "catalog import {} requests unknown agent(s): {}",
                        imported_path.display(),
                        missing.join(", ")
                    );
                }
                if !include_all_import_agents {
                    for file in &mut imported {
                        file.catalog
                            .agents
                            .retain(|name, _| selected.contains(name));
                    }
                }
            }
            files.extend(
                imported
                    .into_iter()
                    .filter(|f| !f.catalog.agents.is_empty()),
            );
        }
        // An importing catalog's defaults are a layer under the agents it
        // brings in, not only under its own entries.
        current
            .defaults_apply_to
            .extend(files.iter().flat_map(|f| f.catalog.agents.keys().cloned()));
        files.push(current);
        Ok(files)
    })();
    stack.pop();
    result
}

fn catalog_relative_base(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if path.file_name().is_some_and(|name| name == PROJECT_FILE)
        && parent.file_name().is_some_and(|name| name == PROJECT_DIR)
    {
        parent.parent().unwrap_or(parent).to_path_buf()
    } else {
        parent.to_path_buf()
    }
}

fn global_catalog_path() -> PathBuf {
    match std::env::var_os("HCOM_AGENTS_FILE") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => crate::paths::hcom_dir().join(GLOBAL_FILE),
    }
}

/// Every project `.hcom` walking up from `start`, outermost first, independent
/// of Git roots. A nested project sees the enclosing project's agents, with the
/// nearest catalog strongest. The user's global hcom directory is not a project
/// scope.
fn find_project_hcom_dirs(start: &Path) -> Vec<PathBuf> {
    let global = global_catalog_path()
        .parent()
        .map(normalize)
        .unwrap_or_else(|| normalize(&crate::paths::hcom_dir()));
    let mut found = Vec::new();
    let mut dir = Some(start);
    while let Some(d) = dir {
        let candidate = normalize(&d.join(PROJECT_DIR));
        if candidate.is_dir() && candidate != global && !outside_test_tree(&candidate) {
            found.push(candidate);
        }
        dir = d.parent();
    }
    found.reverse();
    found
}

/// Unit tests run from the repository checkout, whose ancestors can reach the
/// developer's real `~/.hcom`. Only catalogs inside the temp tree are in scope
/// there, so a test can never route to (or autostart) a real agent.
#[cfg(test)]
fn outside_test_tree(dir: &Path) -> bool {
    let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
    !std::fs::canonicalize(dir)
        .unwrap_or_else(|_| dir.to_path_buf())
        .starts_with(temp)
}

#[cfg(not(test))]
fn outside_test_tree(_dir: &Path) -> bool {
    false
}

/// Root a project catalog's relative paths resolve against.
fn project_root_of(hcom_dir: &Path) -> PathBuf {
    if hcom_dir.file_name().is_some_and(|name| name == PROJECT_DIR) {
        hcom_dir.parent().unwrap_or(hcom_dir).to_path_buf()
    } else {
        hcom_dir.to_path_buf()
    }
}

pub(crate) struct Catalogs {
    base_files: Vec<CatalogFile>,
    project_files: Vec<CatalogFile>,
    project_root: Option<PathBuf>,
}

impl Catalogs {
    fn load(no_project: bool, explicit: Option<&Path>) -> Result<Self> {
        Self::load_with_mode(no_project, explicit, false, None)
    }

    pub(crate) fn load_for_groups(no_project: bool, explicit: Option<&Path>) -> Result<Self> {
        Self::load_with_mode(no_project, explicit, true, None)
    }

    /// `start`: directory whose project catalogs are in scope (default: cwd).
    fn load_with_mode(
        no_project: bool,
        explicit: Option<&Path>,
        include_all_import_agents: bool,
        start: Option<&Path>,
    ) -> Result<Self> {
        let mut base_files = Vec::new();
        let mut stack = Vec::new();

        let global = global_catalog_path();
        let global_bundles = global.parent().is_some_and(|p| p.join("agents").is_dir());
        if global.is_file() || global_bundles || sidecar_path(&global).is_file() {
            let base = home_dir().unwrap_or_else(|| PathBuf::from("."));
            if global.is_file() {
                base_files.extend(load_catalog_tree_with_mode(
                    &global,
                    &base,
                    "global".to_string(),
                    &mut stack,
                    include_all_import_agents,
                )?);
            } else {
                base_files.push(load_catalog_file(&global, &base, "global".to_string())?);
            }
        }

        if let Some(raw) = std::env::var_os(EXTRA_CATALOGS_ENV).filter(|v| !v.is_empty()) {
            for path in std::env::split_paths(&raw) {
                if !path.is_file() {
                    bail!(
                        "catalog from {EXTRA_CATALOGS_ENV} not found: {}",
                        path.display()
                    );
                }
                let base = path
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
                base_files.extend(load_catalog_tree_with_mode(
                    &path,
                    &base,
                    format!("extra:{}", path.display()),
                    &mut stack,
                    include_all_import_agents,
                )?);
            }
        }

        let project_hcom = match explicit {
            Some(p) => {
                if !p.is_file() {
                    bail!("catalog not found: {}", p.display());
                }
                p.parent().map(Path::to_path_buf).into_iter().collect()
            }
            None if no_project => Vec::new(),
            None => start
                .map(Path::to_path_buf)
                .or_else(|| std::env::current_dir().ok())
                .map(|cwd| find_project_hcom_dirs(&cwd))
                .unwrap_or_default(),
        };
        let project_root = project_hcom.last().map(|dir| project_root_of(dir));
        let mut per_dir: Vec<Vec<CatalogFile>> = Vec::new();
        for hcom_dir in &project_hcom {
            let path = explicit
                .map(Path::to_path_buf)
                .unwrap_or_else(|| hcom_dir.join(PROJECT_FILE));
            let base = project_root_of(hcom_dir);
            if path.is_file() {
                per_dir.push(load_catalog_tree_with_mode(
                    &path,
                    &base,
                    "project".to_string(),
                    &mut stack,
                    include_all_import_agents,
                )?);
            } else {
                per_dir.push(vec![load_catalog_file(
                    &path,
                    &base,
                    "project".to_string(),
                )?]);
            }
        }

        // An enclosing project's defaults are a layer under the agents of every
        // project nested inside it, exactly as an import's are.
        for i in 0..per_dir.len() {
            let inner: BTreeSet<String> = per_dir[i + 1..]
                .iter()
                .flatten()
                .flat_map(|f| f.catalog.agents.keys().cloned())
                .collect();
            for file in &mut per_dir[i] {
                file.defaults_apply_to.extend(inner.iter().cloned());
            }
        }
        let project_files: Vec<CatalogFile> = per_dir.into_iter().flatten().collect();

        Ok(Self {
            base_files,
            project_files,
            project_root,
        })
    }

    /// Enabled names in catalog order, mapped to the label of the last file defining them.
    fn names(&self) -> BTreeMap<String, String> {
        self.enabled(self.names_any())
    }

    /// Enabled project-scoped names, including agents from the project's imports.
    fn local_names(&self) -> BTreeMap<String, String> {
        self.enabled(self.local_names_any())
    }

    fn enabled(&self, mut names: BTreeMap<String, String>) -> BTreeMap<String, String> {
        names.retain(|name, _| self.resolve(name).is_some());
        names
    }

    /// Like `names`, but also disabled entries; only `list --all` shows those.
    fn names_any(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for file in &self.base_files {
            for name in file.catalog.agents.keys() {
                out.entry(name.clone())
                    .and_modify(|l: &mut String| *l = format!("{l}+{}", file.label))
                    .or_insert_with(|| file.label.clone());
            }
        }
        for file in &self.project_files {
            for name in file.catalog.agents.keys() {
                out.insert(name.clone(), file.label.clone());
            }
        }
        out
    }

    fn local_names_any(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for file in &self.project_files {
            for name in file.catalog.agents.keys() {
                out.insert(name.clone(), file.label.clone());
            }
        }
        out
    }

    /// The effective definition, or None when it is undefined or disabled.
    fn resolve(&self, name: &str) -> Option<AgentDef> {
        self.resolve_any(name)
            .filter(|def| def.disabled != Some(true))
    }

    fn resolve_any(&self, name: &str) -> Option<AgentDef> {
        if self
            .project_files
            .iter()
            .any(|f| f.catalog.agents.contains_key(name))
        {
            return Self::resolve_from(&self.project_files, &self.base_files, name);
        }
        Self::resolve_from(&self.base_files, &self.base_files, name)
    }

    pub(crate) fn group_members(&self, group: &str) -> Vec<String> {
        self.names()
            .into_keys()
            .filter(|name| {
                self.resolve(name)
                    .is_some_and(|def| def.groups.iter().any(|item| item == group))
            })
            .collect()
    }

    pub(crate) fn group_names(&self) -> BTreeSet<String> {
        self.names()
            .into_keys()
            .filter_map(|name| self.resolve(&name))
            .flat_map(|def| def.groups)
            .collect()
    }

    fn resolve_from(
        files: &[CatalogFile],
        base_files: &[CatalogFile],
        name: &str,
    ) -> Option<AgentDef> {
        if !files.iter().any(|f| f.catalog.agents.contains_key(name)) {
            return None;
        }
        // Global defaults are the lowest-precedence base for every catalog
        // agent, including project agents and agents brought in by imports.
        // Apply them before the catalog-order merge so imported and project
        // definitions can override them.
        let mut def = AgentDef::default();
        for file in base_files.iter().filter(|file| file.label == "global") {
            def.merge_from(&file.catalog.defaults);
            def.cli_overrides = file.catalog.cli_overrides.clone();
        }
        for file in files {
            let entry = file.catalog.agents.get(name);
            if file.label != "global" && file.defaults_apply_to.contains(name) {
                def.merge_from(&file.catalog.defaults);
            }
            if let Some(entry) = entry {
                def.merge_from(entry);
            }
        }
        Some(def)
    }

    fn paths(&self) -> Vec<&Path> {
        self.base_files
            .iter()
            .chain(&self.project_files)
            .flat_map(|f| std::iter::once(f.path.as_path()).chain(f.sidecar.as_deref()))
            .filter(|path| path.is_file())
            .collect()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CatalogRoute {
    pub alias: String,
    pub instance: String,
    pub tag: Option<String>,
    pub launch_name: String,
    pub launch_dir: Option<PathBuf>,
    /// Allowed project roots of a roaming agent (canonical); empty allows all.
    pub roaming_dirs: Vec<PathBuf>,
}

pub(crate) fn retarget_roaming_route(
    db: &HcomDb,
    route: &CatalogRoute,
    instance: &str,
) -> Result<Option<CatalogRoute>> {
    if route.launch_dir.is_none() || !instance.starts_with(&format!("{}_", route.alias)) {
        return Ok(None);
    }
    let Some(existing) = db.get_instance_full(instance)? else {
        return Ok(None);
    };
    let directory = PathBuf::from(&existing.directory);
    if !directory.is_dir() {
        return Ok(None);
    }
    let root = roaming_project_root(&directory);
    let expected = format!("{}_{}", route.alias, roaming_project_slug(&root)?);
    if expected != instance {
        return Ok(None);
    }
    check_roaming_root(&route.alias, &root, &route.roaming_dirs)?;
    let mut retargeted = route.clone();
    retargeted.instance = instance.to_string();
    retargeted.launch_dir = Some(root);
    Ok(Some(retargeted))
}

fn canonical_directory(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| normalize(path))
}

/// Directory whose project a roaming target resolves to: `project_dir`
/// (`send --project-dir`) when given, else the sender's working directory.
fn roaming_context_directory(
    identity: &SenderIdentity,
    project_dir: Option<&Path>,
) -> Result<PathBuf> {
    let raw = if let Some(dir) = project_dir {
        dir.to_path_buf()
    } else if identity.kind == SenderKind::Instance {
        identity
            .instance_data
            .as_ref()
            .and_then(|data| data.get("directory"))
            .and_then(|value| value.as_str())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "cannot route a roaming agent: sender '{}' has no working directory",
                    identity.name
                )
            })?
    } else {
        std::env::current_dir()
            .map_err(|e| anyhow::anyhow!("cannot route a roaming agent: cannot read CWD: {e}"))?
    };
    if !raw.is_dir() {
        bail!(
            "cannot route a roaming agent: context directory '{}' does not exist or is not a directory",
            raw.display()
        );
    }
    Ok(canonical_directory(&raw))
}

fn roaming_project_root(start: &Path) -> PathBuf {
    let start = canonical_directory(start);
    if let Some(root) = start.ancestors().find(|dir| dir.join(".git").exists()) {
        return root.to_path_buf();
    }
    if let Some(root) = start
        .ancestors()
        .find(|dir| dir.join(PROJECT_DIR).join(PROJECT_FILE).is_file())
    {
        return root.to_path_buf();
    }
    start
}

pub(crate) fn roaming_project_slug(root: &Path) -> Result<String> {
    let basename = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let mut slug = String::new();
    let mut separator = false;
    for ch in basename.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            separator = false;
        } else if !slug.is_empty() && !separator {
            slug.push('_');
            separator = true;
        }
    }
    while slug.ends_with('_') {
        slug.pop();
    }
    if slug.is_empty() {
        bail!(
            "cannot route a roaming agent: project root '{}' has no usable name",
            root.display()
        );
    }
    // Roots that share a basename (~/.hcom, ~/projects/hcom) get distinct names.
    // A 3-digit decimal is one token for common tokenizers; hex is several.
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(root.as_os_str().as_encoded_bytes());
    let value = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    slug.push_str(&format!("_{}", value % 900 + 100));
    Ok(slug)
}

/// Canonical `roaming_dirs` of a definition; empty allows every project.
fn roaming_dirs(def: &AgentDef) -> Vec<PathBuf> {
    def.roaming_dirs
        .iter()
        .flatten()
        .filter(|dir| !dir.trim().is_empty())
        .map(|dir| canonical_directory(Path::new(dir)))
        .collect()
}

fn roaming_root_allowed(root: &Path, allowed: &[PathBuf]) -> bool {
    allowed.is_empty() || allowed.iter().any(|dir| root.starts_with(dir))
}

/// Fail unless `root` is equal to or inside one of the allowed directories.
fn check_roaming_root(name: &str, root: &Path, allowed: &[PathBuf]) -> Result<()> {
    if roaming_root_allowed(root, allowed) {
        return Ok(());
    }
    let list = allowed
        .iter()
        .map(|dir| format!("  {}", dir.display()))
        .collect::<Vec<_>>()
        .join("\n");
    bail!(
        "roaming agent '{name}' may not run in project '{}'; allowed project directories:\n{list}\nRun it from one of them, or send with --project-dir <dir>.",
        root.display()
    )
}

fn validate_roaming_definition(name: &str, def: &AgentDef) -> Result<()> {
    if def.roaming != Some(true) {
        if def.roaming_dirs.is_some() {
            bail!("agent '{name}' sets roaming_dirs, which requires \"roaming\": true");
        }
        return Ok(());
    }
    let conflicts = [
        def.dir
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(|_| "dir"),
        def.session
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(|_| "session"),
        def.window
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(|_| "window"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if !conflicts.is_empty() {
        bail!(
            "roaming agent '{name}' cannot set {}; hcom derives project placement",
            conflicts.join(", ")
        );
    }
    Ok(())
}

/// Instance and project root of a roaming agent for `start`, enforcing
/// `roaming_dirs`.
fn materialize_roaming_definition(
    db: &HcomDb,
    name: &str,
    def: &AgentDef,
    start: &Path,
) -> Result<Option<(String, PathBuf)>> {
    let resolved = resolve_roaming_instance(db, name, def, start)?;
    if let Some((_, root)) = &resolved {
        check_roaming_root(name, root, &roaming_dirs(def))?;
    }
    Ok(resolved)
}

/// Like `materialize_roaming_definition`, without the `roaming_dirs` check
/// (for `hcom agent show`, which only reports).
fn resolve_roaming_instance(
    db: &HcomDb,
    name: &str,
    def: &AgentDef,
    start: &Path,
) -> Result<Option<(String, PathBuf)>> {
    validate_roaming_definition(name, def)?;
    if def.roaming != Some(true) {
        return Ok(None);
    }
    let root = roaming_project_root(start);
    let instance = format!("{name}_{}", roaming_project_slug(&root)?);
    if let Some(existing) = db.get_instance_full(&instance)? {
        if existing.directory.is_empty() {
            bail!(
                "cannot route roaming agent '{name}': instance '{instance}' has no recorded project directory"
            );
        }
        if canonical_directory(Path::new(&existing.directory)) != root {
            bail!(
                "cannot route roaming agent '{name}': instance '{instance}' already belongs to '{}', not '{}'; roaming instance name collides with another project root",
                existing.directory,
                root.display()
            );
        }
    }
    Ok(Some((instance, root)))
}

fn roaming_route(
    db: &HcomDb,
    identity: &SenderIdentity,
    project_dir: Option<&Path>,
    name: &str,
    def: &AgentDef,
) -> Result<Option<CatalogRoute>> {
    if def.roaming != Some(true) {
        validate_roaming_definition(name, def)?;
        return Ok(None);
    }
    let Some((instance, root)) = materialize_roaming_definition(
        db,
        name,
        def,
        &roaming_context_directory(identity, project_dir)?,
    )?
    else {
        return Ok(None);
    };
    let eff = effective(name, def.clone(), &Cli::default());
    Ok(Some(CatalogRoute {
        alias: name.to_string(),
        instance,
        tag: eff.tag,
        launch_name: name.to_string(),
        launch_dir: Some(root),
        roaming_dirs: roaming_dirs(def),
    }))
}

/// A catalog agent that cannot be routed from the sender's context.
#[derive(Debug)]
pub(crate) struct UnroutableAgent {
    /// Every target that names this agent: alias, materialized instance, and
    /// their `tag-` full names.
    pub names: Vec<String>,
    pub tag: Option<String>,
    pub reason: String,
}

/// Catalog routing for one send: routable agents, plus catalog agents that
/// cannot be routed from the sender's context. An unroutable agent only fails
/// a send that addresses it by name or tag.
#[derive(Debug, Default)]
pub(crate) struct CatalogTargets {
    pub routes: Vec<CatalogRoute>,
    pub unroutable: Vec<UnroutableAgent>,
}

/// Catalog agent identities available for message routing, including stopped agents.
/// `project_dir` overrides the sender's directory for roaming agents only.
pub(crate) fn catalog_message_targets(
    db: &HcomDb,
    identity: &SenderIdentity,
    project_dir: Option<&Path>,
) -> Result<CatalogTargets> {
    let catalogs = Catalogs::load(false, None)?;
    let mut routes = Vec::new();
    let mut unroutable = Vec::new();
    for name in catalogs.names().keys().filter(|name| !name.contains(':')) {
        let Some(def) = catalogs.resolve(name) else {
            continue;
        };
        let roaming = match roaming_route(db, identity, project_dir, name, &def) {
            Ok(route) => route,
            Err(e) => {
                let tag = effective(name, def.clone(), &Cli::default()).tag;
                let mut names = vec![name.clone()];
                if let Some(slug) = roaming_context_directory(identity, project_dir)
                    .ok()
                    .and_then(|dir| roaming_project_slug(&roaming_project_root(&dir)).ok())
                {
                    names.push(format!("{name}_{slug}"));
                }
                if let Some(tag) = tag.as_deref().filter(|tag| !tag.is_empty()) {
                    names.extend(
                        names
                            .clone()
                            .into_iter()
                            .map(|name| format!("{tag}-{name}")),
                    );
                }
                unroutable.push(UnroutableAgent {
                    names,
                    tag,
                    reason: format!("{e:#}"),
                });
                continue;
            }
        };
        if let Some(route) = roaming {
            routes.push(route);
        } else {
            let eff = effective(name, def, &Cli::default());
            routes.push(CatalogRoute {
                alias: name.clone(),
                instance: name.clone(),
                tag: eff.tag,
                launch_name: name.clone(),
                launch_dir: None,
                roaming_dirs: Vec::new(),
            });
        }
    }
    Ok(CatalogTargets { routes, unroutable })
}

/// Names of the roaming catalog agents, for the `hcom list` badge.
pub(crate) fn roaming_agent_names() -> BTreeSet<String> {
    let Ok(catalogs) = Catalogs::load(false, None) else {
        return BTreeSet::new();
    };
    catalogs
        .names()
        .into_keys()
        .filter(|name| {
            catalogs
                .resolve(name)
                .is_some_and(|def| def.roaming == Some(true))
        })
        .collect()
}

/// Running instances of the roaming catalog agent `name`, sorted.
fn roaming_instances(name: &str, live: &BTreeMap<String, LiveAgent>) -> Vec<String> {
    live.values()
        .filter(|agent| {
            !agent.replaceable
                && agent.name != name
                && agent
                    .launch_context
                    .get("agent_name")
                    .and_then(|v| v.as_str())
                    == Some(name)
        })
        .map(|agent| agent.name.clone())
        .collect()
}

/// Members of a catalog group in the sender's scope, for `hcom send @<group>`.
/// A catalog agent with the group's name keeps precedence, and members hidden
/// by a selective import stay out, so the send reveals no out-of-scope agent.
pub(crate) fn catalog_send_group_members(group: &str) -> Result<Vec<String>> {
    let catalogs = Catalogs::load(false, None)?;
    if catalogs.names().contains_key(group) {
        return Ok(Vec::new());
    }
    Ok(catalogs.group_members(group))
}

/// How long autostart waits for the launched agent's instance row to appear.
///
/// This wait is the one place where expiry really does drop the message (a
/// send with no recipient row has nowhere to queue), so it is generous: the
/// row is normally reserved within milliseconds of the launch starting.
const CATALOG_REGISTRATION_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// What a launch exit code means for the send that triggered the autostart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AutostartOutcome {
    /// Agent reported ready.
    Started,
    /// Still launching, or blocked on user attention: the process is up, only
    /// readiness was not observed within the inline wait.
    StillLaunching,
    /// The agent could not be spawned at all.
    Failed,
}

pub(crate) fn classify_autostart_exit(code: i32) -> AutostartOutcome {
    match code {
        0 => AutostartOutcome::Started,
        2 => AutostartOutcome::StillLaunching,
        _ => AutostartOutcome::Failed,
    }
}

/// Start a configured agent using its effective catalog start mode.
///
/// A launch that is merely still starting must not abort the send: the message
/// is written to the DB after the instance row is reserved, so the agent
/// receives it once its delivery loop starts. Treating that as a start failure
/// used to discard the payload while reporting a failure that had not happened.
///
/// Returns whether this call started the agent with an empty context.
pub(crate) fn autostart_catalog_agent(db: &HcomDb, route: &CatalogRoute) -> Result<bool> {
    let catalogs = Catalogs::load(false, None)?;
    let cli = Cli {
        as_name: Some(route.instance.clone()),
        by_agent: true,
        ..Cli::default()
    };
    let (code, clean) = launch_named_with_roaming(
        &route.launch_name,
        &cli,
        &catalogs,
        route
            .launch_dir
            .as_deref()
            .map(|dir| (route.instance.as_str(), dir)),
    )?;
    let name = &route.instance;
    match classify_autostart_exit(code) {
        AutostartOutcome::Started => {
            wait_for_catalog_agent_registration(db, name, CATALOG_REGISTRATION_WAIT)?;
            Ok(clean)
        }
        AutostartOutcome::StillLaunching => {
            wait_for_catalog_agent_registration(db, name, CATALOG_REGISTRATION_WAIT)?;
            println!(
                "Agent '{name}' is still starting - message queued, it is delivered when the agent is ready."
            );
            Ok(clean)
        }
        AutostartOutcome::Failed => {
            bail!("could not start catalog agent '{name}' (exit {code})")
        }
    }
}

/// Catalog `env` (plus `inherit_env` values set here) of `agent` as seen from
/// `dir`, for a direct `hcom r` of its instance. Empty when the agent is not
/// in scope there or the catalog cannot be read: resume then runs as upstream.
pub(crate) fn catalog_env_for(agent: &str, dir: &Path) -> BTreeMap<String, String> {
    let Some(mut def) = Catalogs::load_with_mode(false, None, false, Some(dir))
        .ok()
        .and_then(|c| c.resolve(agent))
    else {
        return BTreeMap::new();
    };
    for key in &def.inherit_env {
        if !def.env.contains_key(key)
            && let Ok(val) = std::env::var(key)
            && !val.is_empty()
        {
            def.env.insert(key.clone(), val);
        }
    }
    def.env
}

fn wait_for_catalog_agent_registration(
    db: &HcomDb,
    name: &str,
    timeout: std::time::Duration,
) -> Result<()> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if db
            .get_instance_full(name)
            .ok()
            .flatten()
            .is_some_and(|row| {
                row.status != "stopped"
                    && row.status_context != "launch_failed"
                    && !(row.status == "inactive" && row.status_context.starts_with("exit:"))
            })
        {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            bail!("catalog agent '{name}' did not register before timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

/// Scope note for a name this directory cannot address.
///
/// A project keeps its internal agents to itself: a catalog exports what its
/// import selects and nothing else, and that isolation is the point. So this
/// says that scope depends on the directory and stops there — never whether
/// some other name exists elsewhere, in which file, or how to widen an import.
/// Someone standing outside the project learns nothing about its inside; the
/// person who can act on this reads it in a shell that is already in scope.
pub(crate) const OUT_OF_SCOPE_NOTE: &str = "Catalog scope depends on the directory: a project's .hcom/agents.json is in scope inside that project, and elsewhere only for the agents another catalog in scope imports.";

fn unknown_agent_error(name: &str, catalogs: &Catalogs) -> anyhow::Error {
    let names = catalogs.names();
    let mut msg = format!("unknown agent '{name}'");
    if let Some(close) = closest(name, names.keys()) {
        msg.push_str(&format!(" (did you mean '{close}'?)"));
    }
    if !names.is_empty() {
        msg.push('\n');
        msg.push_str(OUT_OF_SCOPE_NOTE);
    }
    if names.is_empty() {
        let paths = catalogs.paths();
        if paths.is_empty() {
            msg.push_str(&format!(
                "\nNo catalog found. Create {} or run `hcom agent edit`.",
                global_catalog_path().display()
            ));
        } else {
            msg.push_str("\nCatalog is empty: ");
            msg.push_str(
                &paths
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
    } else {
        msg.push_str("\nKnown agents: ");
        msg.push_str(&names.keys().cloned().collect::<Vec<_>>().join(", "));
    }
    anyhow::anyhow!(msg)
}

pub(crate) fn closest<'a, I: Iterator<Item = &'a String>>(
    target: &str,
    candidates: I,
) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for c in candidates {
        let d = levenshtein(target, c);
        if d <= target.len().div_ceil(2) && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
            best = Some((d, c.clone()));
        }
    }
    best.map(|(_, name)| name)
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

// ── Command-line overrides ──────────────────────────────────────────────

#[derive(Default)]
struct Cli {
    def: AgentDef,
    as_name: Option<String>,
    attach: bool,
    dry_run: bool,
    restart: bool,
    resume: Option<bool>,
    continue_session: Option<bool>,
    continue_last: Option<usize>,
    no_project: bool,
    catalog: Option<PathBuf>,
    passthrough: Vec<String>,
    /// Launched by another agent (its `hcom agent`, or send autostart):
    /// only then does the catalog `idle_kill` apply.
    by_agent: bool,
}

fn parse_cli(argv: &[String]) -> Result<Cli> {
    let mut cli = Cli::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = argv[i].as_str();
        if arg == "--" {
            cli.passthrough.extend(argv[i + 1..].iter().cloned());
            break;
        }
        let value = || -> Result<String> {
            argv.get(i + 1)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("{arg} needs a value"))
        };
        match arg {
            "--cli" | "--tool" => {
                cli.def.cli = Some(value()?);
                i += 2;
            }
            "--dir" => {
                cli.def.dir = Some(expand_path(
                    &value()?,
                    &std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
                ));
                i += 2;
            }
            "--skills-dir" => bail!(
                "--skills-dir was removed; move each skill to agents/<name>/skills/<skill>/SKILL.md"
            ),
            "--terminal" => {
                cli.def.terminal = Some(value()?);
                i += 2;
            }
            "--terminal-command" => {
                cli.def.terminal_command = Some(value()?);
                i += 2;
            }
            "--session" => {
                cli.def.session = Some(value()?);
                i += 2;
            }
            "--window" => {
                cli.def.window = Some(value()?);
                i += 2;
            }
            "--as" => {
                cli.as_name = Some(value()?);
                i += 2;
            }
            "--tag" => {
                cli.def.tag = Some(value()?);
                i += 2;
            }
            "--model" => {
                cli.def.model = Some(value()?);
                i += 2;
            }
            "--reasoning" => {
                cli.def.reasoning = Some(value()?);
                i += 2;
            }
            "--hcom-prompt" => {
                cli.def.prompt = Some(value()?);
                i += 2;
            }
            "--hcom-system-prompt" => {
                cli.def.system_prompt = Some(value()?);
                i += 2;
            }
            "--env" => {
                let kv = value()?;
                let (k, v) = kv
                    .split_once('=')
                    .ok_or_else(|| anyhow::anyhow!("--env expects KEY=VALUE, got '{kv}'"))?;
                cli.def.env.insert(k.to_string(), v.to_string());
                i += 2;
            }
            "--inherit-env" => {
                cli.def.inherit_env.push(value()?);
                i += 2;
            }
            "--catalog" => {
                cli.catalog = Some(PathBuf::from(value()?));
                i += 2;
            }
            "--no-project" => {
                cli.no_project = true;
                i += 1;
            }
            "--attach" => {
                cli.attach = true;
                i += 1;
            }
            "--restart" => {
                cli.restart = true;
                i += 1;
            }
            "--resume" => {
                cli.resume = Some(true);
                cli.continue_session = Some(false);
                i += 1;
            }
            "--clean" => {
                cli.resume = Some(false);
                cli.continue_session = Some(false);
                i += 1;
            }
            "--continue" => {
                cli.continue_session = Some(true);
                cli.resume = Some(false);
                i += 1;
            }
            "--last" => {
                cli.continue_last = Some(
                    value()?
                        .parse::<usize>()
                        .map_err(|e| anyhow::anyhow!("invalid --last: {e}"))?,
                );
                i += 2;
            }
            "--dry-run" => {
                cli.dry_run = true;
                i += 1;
            }
            other => {
                cli.passthrough.push(other.to_string());
                i += 1;
            }
        }
    }
    Ok(cli)
}

// ── Effective configuration ─────────────────────────────────────────────

#[derive(Clone)]
struct Effective {
    name: String,
    roaming: bool,
    description: Option<String>,
    cli: String,
    dir: String,
    /// `dir` came from the catalog or `--dir`, not the caller's CWD.
    dir_explicit: bool,
    catalog_dir: Option<String>,
    skills: Vec<AgentSkill>,
    skill_warnings: Vec<String>,
    window: String,
    session: Option<String>,
    terminal: Option<String>,
    terminal_command: Option<String>,
    tag: Option<String>,
    groups: Vec<String>,
    model: Option<String>,
    reasoning: Option<String>,
    reasoning_error: Option<String>,
    prompt: Option<String>,
    system_prompt: Option<String>,
    agent_dir: Option<String>,
    instructions: Option<String>,
    bundle_args: Vec<String>,
    bundle_access_error: Option<String>,
    resume: bool,
    continue_session: bool,
    continue_last: Option<usize>,
    /// Seconds; 0 = off.
    idle_kill: u64,
    idle_kill_agent_only: bool,
    env: BTreeMap<String, String>,
    inherit_env: Vec<String>,
    extra: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
struct AgentSkill {
    name: String,
    description: String,
    path: String,
}

/// `idle_kill` seconds: a non-negative integer, or false (= 0, disabled).
fn idle_kill_secs(value: &serde_json::Value) -> Option<u64> {
    match value {
        serde_json::Value::Bool(false) => Some(0),
        other => other.as_u64(),
    }
}

fn validate_idle_kill(def: &AgentDef, owner: &str, path: &Path) -> Result<()> {
    if let Some(value) = &def.idle_kill
        && idle_kill_secs(value).is_none()
    {
        bail!(
            "invalid idle_kill {value} in {owner} of {}: must be a non-negative integer (seconds) or false",
            path.display()
        );
    }
    Ok(())
}

fn reject_legacy_skills_dir(def: &AgentDef, owner: &str, path: &Path) -> Result<()> {
    if def.skills_dir.is_some() {
        bail!(
            "skills_dir in {owner} of {} was removed; move each skill to agents/<name>/skills/<skill>/SKILL.md",
            path.display()
        );
    }
    Ok(())
}

fn discover_agent_skills(bundle: &str) -> (Vec<AgentSkill>, Vec<String>) {
    let root = Path::new(bundle).join("skills");
    let Ok(entries) = std::fs::read_dir(&root) else {
        return (Vec::new(), Vec::new());
    };
    let mut paths = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    paths.sort();
    let mut skills = Vec::new();
    let mut warnings = Vec::new();
    let mut names = BTreeSet::new();
    for dir in paths {
        let skill_file = dir.join("SKILL.md");
        if !skill_file.is_file() {
            continue;
        }
        // Symlinked skills (skill-install) may resolve outside the bundle; keep
        // the in-bundle path so CLIs reach it through the bundle's --add-dir.
        let Ok(body) = std::fs::read_to_string(&skill_file) else {
            warnings.push(format!("cannot read skill {}", skill_file.display()));
            continue;
        };
        let basename = dir.file_name().and_then(|s| s.to_str()).unwrap_or("skill");
        let (name, description, metadata_ok) = parse_skill_metadata(&body, basename);
        if !metadata_ok {
            warnings.push(format!(
                "invalid or incomplete metadata in {}",
                skill_file.display()
            ));
        }
        if !names.insert(name.clone()) {
            warnings.push(format!(
                "duplicate skill name '{name}' at {}",
                skill_file.display()
            ));
        }
        skills.push(AgentSkill {
            name,
            description,
            path: skill_file.to_string_lossy().into_owned(),
        });
    }
    (skills, warnings)
}

fn parse_skill_metadata(body: &str, basename: &str) -> (String, String, bool) {
    let normalized = body.replace("\r\n", "\n");
    let body = normalized.as_str();
    let mut name = None;
    let mut description = None;
    let mut metadata_ok = false;
    let mut content = body;
    if let Some(rest) = body.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---")
    {
        metadata_ok = true;
        for line in rest[..end].lines() {
            if let Some(value) = line.strip_prefix("name:") {
                name = Some(value.trim().trim_matches(['\'', '"']).to_string());
            } else if let Some(value) = line.strip_prefix("description:") {
                description = Some(value.trim().trim_matches(['\'', '"']).to_string());
            }
        }
        content = &rest[end + 4..];
    }
    let fallback_description = content
        .lines()
        .find_map(|line| {
            let heading = line
                .trim()
                .strip_prefix('#')?
                .trim_start_matches('#')
                .trim();
            (!heading.is_empty()).then(|| heading.to_string())
        })
        .unwrap_or_else(|| "Agent-local skill; read SKILL.md for details.".into());
    let valid = metadata_ok
        && name.as_ref().is_some_and(|v| !v.is_empty())
        && description.as_ref().is_some_and(|v| !v.is_empty());
    (
        name.filter(|v| !v.is_empty())
            .unwrap_or_else(|| basename.to_string()),
        description
            .filter(|v| !v.is_empty())
            .unwrap_or(fallback_description),
        valid,
    )
}

fn build_agent_instructions(
    fixed: Option<String>,
    bundle_dir: Option<&str>,
    instruction_path: Option<String>,
    instruction_body: Option<String>,
    skills: &[AgentSkill],
    supports_system_prompt: bool,
) -> Option<String> {
    let mut sections = Vec::new();
    if let Some(fixed) = fixed {
        sections.push(fixed);
    }
    if let (Some(dir), Some(path), Some(body)) = (bundle_dir, instruction_path, instruction_body) {
        let body_section = if supports_system_prompt {
            body
        } else {
            format!(
                "At the start of every new session, before taking task action, read `{path}` completely in full to load your identity, rules, and procedures."
            )
        };
        sections.push(format!(
            "# Agent bundle instructions\n\nBundle directory: `{dir}`\nInstruction file: `{path}`\n\nResolve relative paths mentioned by these instructions from the bundle directory.\nThe bundle is editable when the selected CLI supports the granted workspace access.\n\n{body_section}"
        ));
    }
    if !skills.is_empty() {
        let mut manifest = String::from(
            "# Available agent skills\n\nThe following skills belong to this agent. When a task matches a description,\nread the referenced SKILL.md completely before using it. Resolve its relative\nreferences from that skill directory.",
        );
        for skill in skills {
            manifest.push_str(&format!(
                "\n\n## {}\n\nDescription: {}\nInstructions: `{}`",
                skill.name, skill.description, skill.path
            ));
        }
        sections.push(manifest);
    }
    (!sections.is_empty()).then(|| sections.join("\n\n"))
}

fn nonempty(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.trim().is_empty())
}

/// Collapse whitespace so a multi-line description stays on one output line.
fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name catalogs use for a CLI: the command users run, so Antigravity is
/// `agy`. Overrides resolve to it, and `tools` profiles are keyed by it.
fn catalog_cli_name(tool: crate::tool::Tool) -> String {
    match tool {
        crate::tool::Tool::Antigravity => "agy".to_string(),
        tool => tool.to_string(),
    }
}

/// The `tools` profile for `cli`: its exact key first, else a key naming the
/// same tool under another alias (`antigravity` for `agy`).
fn tool_profile(tools: &BTreeMap<String, ToolDef>, cli: &str) -> Option<ToolDef> {
    if let Some(profile) = tools.get(cli) {
        return Some(profile.clone());
    }
    let tool = cli.parse::<crate::tool::Tool>().ok()?;
    tools
        .iter()
        .find(|(key, _)| key.parse::<crate::tool::Tool>().ok() == Some(tool))
        .map(|(_, profile)| profile.clone())
}

fn effective(name: &str, mut def: AgentDef, cli: &Cli) -> Effective {
    let mut selected_cli = cli
        .def
        .cli
        .as_deref()
        .or(def.cli.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_CLI)
        .to_string();
    if cli.def.cli.is_none() {
        let source = selected_cli
            .parse::<crate::tool::Tool>()
            .map(catalog_cli_name)
            .unwrap_or_else(|_| selected_cli.clone());
        if let Some(target) = def.cli_overrides.get(&source) {
            selected_cli = target.clone();
        }
    }
    if let Some(profile) = tool_profile(&def.tools, &selected_cli) {
        if profile.model.is_some() {
            def.model = profile.model;
        }
        if profile.reasoning.is_some() {
            def.reasoning = profile.reasoning;
        }
        if profile.prompt.is_some() {
            def.prompt = profile.prompt;
        }
        if profile.system_prompt.is_some() {
            def.system_prompt = profile.system_prompt;
        }
        def.args.extend(profile.args);
    }
    let catalog_dir = nonempty(def.dir.clone());
    def.merge_from(&cli.def);
    let mut extra = std::mem::take(&mut def.args);
    extra.extend(cli.passthrough.iter().cloned());

    let (skills, skill_warnings) = def
        .agent_dir
        .as_deref()
        .map(discover_agent_skills)
        .unwrap_or_default();
    let supports_system_prompt = selected_cli
        .parse::<crate::tool::Tool>()
        .map(|tool| tool.supports_system_prompt())
        .unwrap_or(false);
    let system_prompt = build_agent_instructions(
        nonempty(def.system_prompt),
        def.agent_dir.as_deref(),
        nonempty(def.instructions.clone()),
        nonempty(def.instructions_content),
        if selected_cli == "claude" {
            &[]
        } else {
            &skills
        },
        supports_system_prompt,
    );

    let reasoning = nonempty(def.reasoning);
    let reasoning_error = reasoning.as_ref().and_then(|_| match selected_cli.as_str() {
        "claude" | "agy" | "antigravity" | "codex" => None,
        cli => Some(format!(
            "reasoning is not supported for cli '{cli}'; use tools.{cli}.args for a tool-specific setting"
        )),
    });
    let mut effective = Effective {
        name: name.to_string(),
        roaming: def.roaming.unwrap_or(false),
        description: nonempty(def.description).map(|text| single_line(&text)),
        cli: selected_cli,
        dir_explicit: def.dir.as_deref().is_some_and(|d| !d.is_empty()),
        dir: nonempty(def.dir).unwrap_or_else(|| {
            std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| ".".to_string())
        }),
        catalog_dir,
        skills,
        skill_warnings,
        window: nonempty(def.window).unwrap_or_else(|| name.to_string()),
        session: nonempty(def.session),
        terminal: nonempty(def.terminal),
        terminal_command: nonempty(def.terminal_command),
        tag: nonempty(def.tag),
        groups: def.groups,
        model: nonempty(def.model),
        reasoning,
        reasoning_error,
        prompt: nonempty(def.prompt),
        system_prompt,
        agent_dir: nonempty(def.agent_dir),
        instructions: nonempty(def.instructions),
        bundle_args: Vec::new(),
        bundle_access_error: None,
        resume: if cli
            .continue_session
            .or(def.continue_session)
            .unwrap_or(false)
        {
            false
        } else {
            cli.resume.or(def.resume).unwrap_or(false)
        },
        continue_session: cli
            .continue_session
            .or(def.continue_session)
            .unwrap_or(false),
        continue_last: cli.continue_last,
        idle_kill: def.idle_kill.as_ref().and_then(idle_kill_secs).unwrap_or(0),
        idle_kill_agent_only: def.idle_kill_agent_only.unwrap_or(false),
        env: {
            for key in &def.inherit_env {
                if !def.env.contains_key(key)
                    && let Ok(val) = std::env::var(key)
                    && !val.is_empty()
                {
                    def.env.insert(key.clone(), val);
                }
            }
            def.env
        },
        inherit_env: def.inherit_env,
        extra,
    };
    apply_bundle_access(&mut effective);
    effective
}

fn apply_bundle_access(eff: &mut Effective) {
    let Some(dir) = eff.agent_dir.clone() else {
        return;
    };
    // Claude loads .claude/skills in --add-dir directories even when the bundle
    // is already writable through the working directory. Pass it at every start
    // so nested project bundles have their skills available immediately.
    if eff.cli == "claude" {
        eff.bundle_args.extend(["--add-dir".into(), dir]);
        return;
    }
    let workspace =
        std::fs::canonicalize(&eff.dir).unwrap_or_else(|_| normalize(Path::new(&eff.dir)));
    let bundle = std::fs::canonicalize(&dir).unwrap_or_else(|_| normalize(Path::new(&dir)));
    if bundle.starts_with(&workspace) {
        return;
    }

    match eff.cli.as_str() {
        "codex" => {
            eff.bundle_args.extend(["--add-dir".into(), dir]);
        }
        // AGY (1.4.12) runs run_command in the lexicographically first workspace
        // dir, and ~/.hcom/agents/<x> sorts before most project dirs, so an added
        // bundle would become the command cwd. The bundle stays reachable as
        // files outside the workspace.
        "agy" | "antigravity" => {}
        "gemini" => {
            eff.bundle_args
                .extend(["--include-directories".into(), dir]);
        }
        "omp" | "copilot" => eff.bundle_args.push(format!("--add-dir={dir}")),
        "opencode" | "kilo" => {
            let key = if eff.cli == "opencode" {
                "OPENCODE_CONFIG_CONTENT"
            } else {
                "KILO_CONFIG_CONTENT"
            };
            let pattern = format!("{}/**", dir.trim_end_matches(['/', '\\']));
            merge_inline_json_env(
                &mut eff.env,
                key,
                serde_json::json!({
                    "permission": { "external_directory": { (pattern): "allow" } }
                }),
            );
        }
        _ => {
            eff.bundle_access_error = Some(format!(
                "{} cannot make external agent bundle {} writable; place the bundle inside the working directory or use a CLI with additional-directory support",
                eff.cli, dir
            ));
        }
    }
}

fn apply_agy_policy_cwd(eff: &mut Effective) -> Result<()> {
    if !matches!(eff.cli.as_str(), "agy" | "antigravity") {
        eff.env.remove(DIPPY_POLICY_CWD);
        return Ok(());
    }
    let policy_dir = eff.catalog_dir.as_deref().unwrap_or(&eff.dir);
    let workspace = std::fs::canonicalize(policy_dir)
        .with_context(|| format!("cannot resolve AGY agent directory {policy_dir}"))?;
    if !workspace.is_dir() {
        bail!("AGY agent directory is not a directory: {policy_dir}");
    }
    let workspace = workspace
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("AGY agent directory is not valid UTF-8"))?;
    eff.env
        .insert(DIPPY_POLICY_CWD.to_string(), workspace.to_string());
    Ok(())
}

fn ensure_claude_skill_link(eff: &Effective) -> Result<()> {
    if eff.cli != "claude" {
        return Ok(());
    }
    let Some(bundle) = eff.agent_dir.as_deref().map(Path::new) else {
        return Ok(());
    };

    let skills = bundle.join("skills");
    std::fs::create_dir_all(&skills)
        .with_context(|| format!("cannot create agent skills directory {}", skills.display()))?;
    let bundle_root = std::fs::canonicalize(bundle)?;
    let skills_root = std::fs::canonicalize(&skills)?;
    if !skills_root.starts_with(&bundle_root) {
        bail!(
            "agent skills directory {} escapes its bundle",
            skills.display()
        );
    }

    let claude_dir = bundle.join(".claude");
    if std::fs::symlink_metadata(&claude_dir)
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        bail!(
            "Claude configuration directory {} is a symlink",
            claude_dir.display()
        );
    }
    std::fs::create_dir_all(&claude_dir)
        .with_context(|| format!("cannot create Claude directory {}", claude_dir.display()))?;
    let native_skills = claude_dir.join("skills");
    match std::fs::symlink_metadata(&native_skills) {
        Ok(metadata) if metadata.is_dir() || metadata.file_type().is_symlink() => return Ok(()),
        Ok(_) => bail!(
            "Claude skills path {} is not a directory",
            native_skills.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot inspect {}", native_skills.display()));
        }
    }

    #[cfg(unix)]
    let result = std::os::unix::fs::symlink("../skills", &native_skills);
    #[cfg(windows)]
    let result = std::os::windows::fs::symlink_dir("../skills", &native_skills);
    match result {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            match std::fs::symlink_metadata(&native_skills) {
                Ok(metadata) if metadata.is_dir() || metadata.file_type().is_symlink() => Ok(()),
                _ => Err(error).with_context(|| {
                    format!("cannot link {} to ../skills", native_skills.display())
                }),
            }
        }
        Err(error) => Err(error)
            .with_context(|| format!("cannot link {} to ../skills", native_skills.display())),
    }
}

fn merge_inline_json_env(
    env: &mut BTreeMap<String, String>,
    key: &str,
    addition: serde_json::Value,
) {
    let existing = env.get(key).cloned().or_else(|| std::env::var(key).ok());
    let mut base = match existing {
        Some(raw) if !raw.trim().is_empty() => match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(_) => return,
        },
        _ => serde_json::json!({}),
    };
    merge_json(&mut base, addition);
    env.insert(key.to_string(), base.to_string());
}

fn merge_json(base: &mut serde_json::Value, addition: serde_json::Value) {
    match (base, addition) {
        (serde_json::Value::Object(base), serde_json::Value::Object(addition)) => {
            for (key, value) in addition {
                merge_json(base.entry(key).or_insert(serde_json::Value::Null), value);
            }
        }
        (serde_json::Value::Array(base), serde_json::Value::Array(addition)) => {
            base.extend(addition);
        }
        (base, addition) => *base = addition,
    }
}

// ── Terminal strategy ───────────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
enum Strategy {
    /// Raw terminal command handed to hcom through HCOM_TERMINAL.
    Custom(String),
    /// hcom opens the window itself.
    Direct(Option<String>),
}

fn choose_strategy(eff: &Effective, configured_terminal: Option<&str>) -> (Strategy, Vec<String>) {
    let mut warnings = Vec::new();

    if let Some(cmd) = &eff.terminal_command {
        if eff.session.is_some() {
            warnings.push("session ignored: terminal_command takes precedence".to_string());
        }
        return (Strategy::Custom(cmd.clone()), warnings);
    }

    if let Some(session) = &eff.session
        && eff.terminal.as_deref().or(configured_terminal) != Some("herdr")
    {
        let preset = eff.terminal.as_deref().unwrap_or("default");
        warnings.push(format!(
            "session '{session}' ignored: terminal preset '{preset}' is not herdr"
        ));
    }

    (Strategy::Direct(eff.terminal.clone()), warnings)
}

/// The configured terminal matters when an agent inherits hcom's default.
/// In particular, a Herdr default owns session/workspace placement even if the
/// catalog does not repeat `terminal = "herdr"`.
fn configured_terminal() -> Option<String> {
    Some(crate::config::HcomConfig::load(None).terminal)
}

// ── Command construction ────────────────────────────────────────────────

fn hcom_bin() -> String {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "hcom".to_string())
}

/// `hcom_argv` for a strategy. hcom runs a single launch from a human shell in
/// that terminal; a catalog agent with a terminal preset gets its own surface.
fn launch_argv(
    eff: &Effective,
    strategy: &Strategy,
    configured_terminal: Option<&str>,
    resume: bool,
) -> Vec<String> {
    let (terminal, preset) = match strategy {
        Strategy::Custom(cmd) => (None, Some(cmd.as_str())),
        Strategy::Direct(t) => (t.as_deref(), t.as_deref().or(configured_terminal)),
    };
    let separate = preset.is_some_and(|t| !t.is_empty() && t != "default" && t != "here");
    build_hcom_argv(eff, terminal, separate, resume)
}

#[cfg(test)]
fn hcom_argv(eff: &Effective, terminal: Option<&str>, resume: bool) -> Vec<String> {
    build_hcom_argv(eff, terminal, false, resume)
}

/// Arguments for a fresh launch (`resume = false`) or `hcom r` (`resume = true`).
fn build_hcom_argv(
    eff: &Effective,
    terminal: Option<&str>,
    no_run_here: bool,
    resume: bool,
) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if resume {
        v.push("r".into());
        v.push(eff.name.clone());
    } else {
        v.push(eff.cli.clone());
        v.push("--as".into());
        v.push(eff.name.clone());
    }
    v.push("--dir".into());
    v.push(eff.dir.clone());
    if let Some(t) = terminal {
        v.push("--terminal".into());
        v.push(t.to_string());
    }
    if no_run_here {
        v.push("--no-run-here".into());
    }
    if let Some(tag) = &eff.tag {
        v.push("--tag".into());
        v.push(tag.clone());
    }
    if let Some(p) = &eff.prompt {
        v.push("--hcom-prompt".into());
        v.push(p.clone());
    }
    if let Some(s) = &eff.system_prompt {
        v.push("--hcom-system-prompt".into());
        v.push(s.clone());
    }
    v.extend(eff.bundle_args.iter().cloned());
    v.push("--go".into());
    // Tool-level args last.
    if let Some(m) = &eff.model {
        v.push("--model".into());
        v.push(m.clone());
    }
    if let Some(reasoning) = &eff.reasoning {
        match eff.cli.as_str() {
            "claude" | "agy" | "antigravity" => {
                v.push("--effort".into());
                v.push(reasoning.clone());
            }
            "codex" => {
                v.push("-c".into());
                v.push(format!(
                    "model_reasoning_effort={}",
                    serde_json::to_string(reasoning).expect("string serialization cannot fail")
                ));
            }
            _ => {}
        }
    }
    v.extend(eff.extra.iter().cloned());
    v
}

// ── Live state ──────────────────────────────────────────────────────────

#[derive(Debug)]
struct LiveAgent {
    name: String,
    status: String,
    tool: String,
    directory: String,
    launch_context: serde_json::Value,
    pid: Option<u32>,
    /// A dead or failed row a new launch may take over (not running).
    replaceable: bool,
}

impl LiveAgent {
    fn from_instance(data: &crate::db::InstanceRow, status: String) -> Self {
        Self {
            replaceable: false,
            name: data.name.clone(),
            status,
            tool: data.tool.clone(),
            directory: data.directory.clone(),
            pid: data
                .pid
                .map(|pid| pid as u32)
                .filter(|pid| !data.pid_reused(*pid)),
            launch_context: data
                .launch_context
                .as_deref()
                .and_then(|value| serde_json::from_str(value).ok())
                .unwrap_or_else(|| serde_json::json!({})),
        }
    }
}

impl LiveAgent {
    fn pane_id(&self) -> Option<&str> {
        self.launch_context.get("pane_id")?.as_str()
    }

    fn location(&self) -> Option<String> {
        let terminal = self
            .launch_context
            .get("terminal_preset_effective")?
            .as_str()?;
        Some(match self.pane_id() {
            Some(pane) => format!(", {terminal} {pane}"),
            None => format!(", {terminal}"),
        })
    }
}

fn live_agents() -> Vec<LiveAgent> {
    let Ok(db) = HcomDb::open() else {
        return Vec::new();
    };
    db.iter_instances_full()
        .unwrap_or_default()
        .iter()
        .map(|data| {
            let computed = crate::instance_lifecycle::get_instance_status(data, &db);
            let replaceable = crate::launcher::instance_is_replaceable(data, &computed);
            LiveAgent {
                replaceable,
                ..LiveAgent::from_instance(data, computed.status)
            }
        })
        .collect()
}

/// How long `--restart` waits for the killed agent's process to exit.
const RESTART_EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

fn wait_for_exit(pid: u32, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while crate::sys::process::is_alive(pid) {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    true
}

fn find_live(name: &str) -> Option<LiveAgent> {
    let db = HcomDb::open().ok()?;
    let instance = db.get_instance_full(name).ok().flatten()?;
    let computed = crate::instance_lifecycle::get_instance_status(&instance, &db);
    if crate::launcher::instance_is_replaceable(&instance, &computed) {
        return None;
    }
    Some(LiveAgent::from_instance(&instance, computed.status))
}

fn focus_running(eff: &Effective, live: &LiveAgent) -> Result<()> {
    if live
        .launch_context
        .get("terminal_preset_effective")
        .and_then(|value| value.as_str())
        != Some("herdr")
    {
        bail!(
            "'{}' does not run in Herdr — only Herdr agents can be attached",
            eff.name
        );
    }
    // The recorded pane does not depend on Herdr's agent name, which can drift
    // from the hcom name (TASK-50); without it, fall back to the name.
    let target = live
        .launch_context
        .get("pane_id")
        .and_then(|value| value.as_str())
        .filter(|pane| !pane.is_empty())
        .unwrap_or(&eff.name);
    let status = Command::new("herdr")
        .args(["agent", "focus", target])
        .status()?;
    if !status.success() {
        bail!("could not focus Herdr agent '{}'", eff.name);
    }
    Ok(())
}

// ── Subcommand: launch ──────────────────────────────────────────────────

fn cmd_launch(name: &str, rest: &[String], by_agent: bool) -> Result<i32> {
    let mut cli = parse_cli(rest)?;
    cli.by_agent = by_agent;
    let catalogs = Catalogs::load(cli.no_project, cli.catalog.as_deref())?;
    launch_named(name, &cli, &catalogs)
}

fn launch_named(name: &str, cli: &Cli, catalogs: &Catalogs) -> Result<i32> {
    launch_named_with_roaming(name, cli, catalogs, None).map(|(code, _)| code)
}

/// A launch that starts a new session with an empty context: neither resume
/// nor continue, and not a dry run.
fn clean_start(eff: &Effective, cli: &Cli) -> bool {
    !cli.dry_run && !eff.resume && !eff.continue_session
}

/// Exit code, and whether this call itself launched a clean session
/// (`clean_start`); an already running agent returns false.
fn launch_named_with_roaming(
    name: &str,
    cli: &Cli,
    catalogs: &Catalogs,
    materialized: Option<(&str, &Path)>,
) -> Result<(i32, bool)> {
    let mut def = catalogs
        .resolve(name)
        .ok_or_else(|| unknown_agent_error(name, catalogs))?;
    let mut roaming_root = None;
    let default_instance = if def.roaming == Some(true) {
        validate_roaming_definition(name, &def)?;
        let (instance, root) = match materialized {
            Some((instance, root)) => (instance.to_string(), root.to_path_buf()),
            None => {
                let cwd = std::env::current_dir()
                    .map_err(|e| anyhow::anyhow!("cannot read CWD for roaming agent: {e}"))?;
                let db = HcomDb::open()?;
                materialize_roaming_definition(&db, name, &def, &cwd)?
                    .expect("roaming definition must materialize")
            }
        };
        // Send autostart passes the materialized instance and reports it itself.
        if materialized.is_none() && cli.as_name.is_none() {
            println!("Note: {name} is a roaming agent; in this project it runs as {instance}.");
        }
        def.dir = Some(root.to_string_lossy().into_owned());
        roaming_root = Some(root);
        instance
    } else {
        validate_roaming_definition(name, &def)?;
        name.to_string()
    };
    let instance_name = cli.as_name.as_deref().unwrap_or(&default_instance);
    let window_explicit = def.window.is_some() || cli.def.window.is_some();
    let mut eff = effective(instance_name, def, cli);
    eff.env.insert(AGENT_NAME_ENV.to_string(), name.to_string());
    let configured_terminal = configured_terminal();
    apply_herdr_placement(
        &mut eff,
        roaming_root.as_deref().or(catalogs.project_root.as_deref()),
        window_explicit,
        configured_terminal.as_deref(),
    );

    let live = find_live(instance_name);
    if let Some(live) = &live {
        if cli.restart {
            if cli.dry_run {
                println!("{} kill {}", hcom_bin(), instance_name);
            } else {
                let _ = Command::new(hcom_bin())
                    .args(["kill", instance_name])
                    .status();
                // The old session's SessionEnd hook still runs after the
                // kill; let it finish before the successor takes the name.
                if let Some(pid) = live.pid
                    && !wait_for_exit(pid, RESTART_EXIT_WAIT)
                {
                    eprintln!(
                        "warning: '{instance_name}' (pid {pid}) still running after {}s; relaunching anyway",
                        RESTART_EXIT_WAIT.as_secs()
                    );
                }
            }
        } else {
            let where_ = live.location().unwrap_or_default();
            println!(
                "agent '{instance_name}' already running ({}, {}, {}{where_})",
                live.tool,
                live.status,
                shorten_home(&live.directory)
            );
            if cli.attach {
                focus_running(&eff, live)?;
            }
            return Ok((0, false));
        }
    }

    if !cli.dry_run {
        ensure_claude_skill_link(&eff)?;
    }
    let clean = clean_start(&eff, cli);
    Ok((launch(&eff, cli, eff.resume)?, clean))
}

fn cmd_launch_group(group: &str, rest: &[String], by_agent: bool) -> Result<i32> {
    if group.is_empty() || !crate::identity::is_valid_base_name(group) {
        bail!(
            "invalid agent group '{group}': use @ followed by lowercase letters, numbers, and underscore"
        );
    }
    let mut cli = parse_cli(rest)?;
    cli.by_agent = by_agent;
    if cli.as_name.is_some() {
        bail!("--as cannot be used when launching an agent group");
    }
    if cli.attach {
        bail!("--attach cannot be used when launching an agent group");
    }

    let catalogs = Catalogs::load_for_groups(cli.no_project, cli.catalog.as_deref())?;
    let members = catalogs.group_members(group);
    if members.is_empty() {
        let groups = catalogs.group_names();
        let mut message = format!("unknown or empty agent group '@{group}'");
        if let Some(close) = closest(group, groups.iter()) {
            message.push_str(&format!(" (did you mean '@{close}'?)"));
        }
        if !groups.is_empty() {
            message.push_str(&format!(
                "\nAvailable groups: {}",
                groups
                    .into_iter()
                    .map(|name| format!("@{name}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        bail!(message);
    }

    for name in &members {
        let def = catalogs.resolve(name).unwrap_or_default();
        let mut eff = effective(name, def, &cli);
        let configured_terminal = configured_terminal();
        apply_herdr_placement(
            &mut eff,
            catalogs.project_root.as_deref(),
            false,
            configured_terminal.as_deref(),
        );
        let (strategy, _) = choose_strategy(&eff, configured_terminal.as_deref());
        if strategy == Strategy::Direct(Some("here".to_string())) {
            bail!(
                "agent '{name}' in group '@{group}' would launch in the current terminal; groups require separate terminal panes"
            );
        }
    }

    let mut succeeded = 0usize;
    let mut failed = 0usize;
    for name in &members {
        match launch_named(name, &cli, &catalogs) {
            Ok(0) => succeeded += 1,
            Ok(code) => {
                failed += 1;
                eprintln!("agent '{name}' failed with exit {code}");
            }
            Err(error) => {
                failed += 1;
                eprintln!("agent '{name}' failed: {error:#}");
            }
        }
    }
    println!(
        "group '@{group}': {succeeded} succeeded, {failed} failed ({} total)",
        members.len()
    );
    Ok(if failed == 0 { 0 } else { 1 })
}

fn apply_herdr_placement(
    eff: &mut Effective,
    project_root: Option<&Path>,
    window_explicit: bool,
    configured_terminal: Option<&str>,
) {
    if eff.terminal_command.is_some()
        || eff.terminal.as_deref().or(configured_terminal) != Some("herdr")
    {
        return;
    }
    if eff.session.is_none() {
        // An agent with its own directory is named after it; one without runs
        // in the caller's CWD, so the caller's project names the workspace.
        eff.session = eff
            .dir_explicit
            .then_some(Path::new(&eff.dir))
            .or(project_root)
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .map(str::to_string);
    }
    if !window_explicit {
        eff.window = eff.name.clone();
    }
    if let Some(workspace) = &eff.session {
        eff.env
            .insert(HERDR_WORKSPACE_ENV.to_string(), workspace.clone());
        eff.env
            .insert(HERDR_TAB_ENV.to_string(), eff.window.clone());
    }
}

fn build_continue_prompt(
    db: &HcomDb,
    agent_name: &str,
    last_n: usize,
    custom_prompt: Option<&str>,
) -> Result<String> {
    let resolved = crate::commands::transcript::resolve_instance_transcript(db, agent_name);
    let Some((_name, path, agent_type, session_id)) = resolved else {
        bail!("cannot continue '{agent_name}': no previous session found");
    };

    if !Path::new(&path).exists() {
        bail!("cannot continue '{agent_name}': transcript file '{path}' does not exist");
    }

    let backend = crate::transcript::backend_from_agent_or_path(&agent_type, &path)
        .map_err(|e| anyhow::anyhow!("cannot continue '{agent_name}': {e}"))?;
    let opts = crate::transcript::ReadOptions {
        last: usize::MAX,
        detailed: false,
        session_id,
        allow_codex_retry: true,
    };
    let exchanges = crate::transcript::read(Path::new(&path), backend, &opts)
        .map_err(|e| anyhow::anyhow!("failed to read transcript for '{agent_name}': {e}"))?
        .exchanges;
    if exchanges.is_empty() {
        bail!("cannot continue '{agent_name}': transcript has no conversation history");
    }

    let initial_prompt = exchanges.first().map(|e| e.user.trim()).unwrap_or("");
    let mut files: Vec<String> = exchanges
        .iter()
        .flat_map(|e| e.files.iter().cloned())
        .collect();
    files.sort();
    files.dedup();

    let n = last_n.max(1);
    let recent_exchanges: Vec<&crate::transcript::Exchange> = exchanges
        .iter()
        .rev()
        .take(n)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();

    let mut out =
        format!("# Continuation of session for `{agent_name}`\nPrevious tool: `{agent_type}`\n\n");
    if !initial_prompt.is_empty() {
        out.push_str(&format!(
            "## Initial Goal\n> {}\n\n",
            initial_prompt.replace('\n', "\n> ")
        ));
    }
    if !files.is_empty() {
        out.push_str("## Modified Files\n");
        for f in &files {
            out.push_str(&format!("- {f}\n"));
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "## Recent Activity (last {} exchanges)\n",
        recent_exchanges.len()
    ));
    for ex in recent_exchanges {
        out.push_str(&format!("### Step {}\n", ex.position));
        if !ex.user.trim().is_empty() {
            out.push_str(&format!("- **User:** {}\n", ex.user.trim()));
        }
        if !ex.action.trim().is_empty() {
            out.push_str(&format!(
                "- **Assistant ({}):** {}\n",
                agent_type,
                ex.action.trim()
            ));
        }
    }
    if let Some(cp) = custom_prompt.filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!("\n## Instructions\n{cp}\n"));
    } else {
        out.push_str("\n## Instructions\nContinue where the previous session left off.\n");
    }

    Ok(out)
}

fn launch(eff: &Effective, cli: &Cli, resume: bool) -> Result<i32> {
    if let Some(error) = &eff.reasoning_error {
        bail!("{error}");
    }
    if let Some(error) = &eff.bundle_access_error {
        bail!("{error}");
    }
    let mut eff_owned;
    let eff = if eff.continue_session {
        let db = HcomDb::open()?;
        let cfg = crate::commands::launch::load_hcom_config();
        let last_n = eff.continue_last.unwrap_or(cfg.continue_last as usize);
        let continue_prompt = build_continue_prompt(&db, &eff.name, last_n, eff.prompt.as_deref())?;
        eff_owned = eff.clone();
        eff_owned.prompt = Some(continue_prompt);
        &eff_owned
    } else {
        if resume {
            let db = HcomDb::open()?;
            crate::commands::resume::validate_tracked_resume(&db, &eff.name)?;
        }
        eff
    };
    let mut policy_eff = eff.clone();
    apply_agy_policy_cwd(&mut policy_eff)?;
    if policy_eff.idle_kill_agent_only && !cli.by_agent {
        // A user's own launch is not autokilled; this also clears a value
        // an earlier agent launch under this name left behind.
        policy_eff.idle_kill = 0;
    }
    let eff = &policy_eff;
    let configured_terminal = configured_terminal();
    let (strategy, warnings) = choose_strategy(eff, configured_terminal.as_deref());
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    if resume {
        println!("resuming '{}' ({})", eff.name, eff.cli);
    } else if eff.continue_session {
        println!("continuing '{}' ({})", eff.name, eff.cli);
    }

    let argv = launch_argv(eff, &strategy, configured_terminal.as_deref(), resume);
    match strategy {
        Strategy::Custom(term_cmd) => run_hcom(eff, &argv, Some(&term_cmd), cli.dry_run),
        Strategy::Direct(_) => run_hcom(eff, &argv, None, cli.dry_run),
    }
}

fn run_hcom(
    eff: &Effective,
    argv: &[String],
    terminal_command: Option<&str>,
    dry_run: bool,
) -> Result<i32> {
    if dry_run {
        let mut prefix: Vec<String> = eff
            .env
            .iter()
            .map(|(k, v)| format!("{k}={}", shell_words::quote(v)))
            .collect();
        if let Some(tc) = terminal_command {
            prefix.push(format!("HCOM_TERMINAL={}", shell_words::quote(tc)));
        }
        let mut shown = vec![hcom_bin()];
        shown.extend(argv.iter().cloned());
        let line = shell_words::join(shown.iter().map(String::as_str));
        println!(
            "{}{line}",
            if prefix.is_empty() {
                String::new()
            } else {
                format!("{} ", prefix.join(" "))
            }
        );
        return Ok(0);
    }

    // Before the launch so the instance has its value from its first loop;
    // also clears a value an earlier launch under this name left behind.
    crate::idle_kill::set(&HcomDb::open()?, &eff.name, eff.idle_kill)?;

    let mut cmd = Command::new(hcom_bin());
    cmd.args(argv);
    for (k, v) in &eff.env {
        cmd.env(k, v);
    }
    if !eff.env.is_empty() {
        cmd.env(
            CATALOG_LAUNCH_ENV,
            serde_json::to_string(&eff.env).expect("catalog env serialization cannot fail"),
        );
        cmd.env(CATALOG_LAUNCH_PARENT_ENV, std::process::id().to_string());
    }
    if let Some(tc) = terminal_command {
        cmd.env("HCOM_TERMINAL", tc);
    }
    let status = cmd.status()?;
    Ok(status.code().unwrap_or(1))
}

// ── Subcommand: list / show / attach / edit / completions ────────────────

fn cmd_list(rest: &[String]) -> Result<i32> {
    let cli = parse_cli(rest)?;
    let json = cli.passthrough.iter().any(|a| a == "--json");
    let names_only = cli.passthrough.iter().any(|a| a == "--names");
    let groups_only = cli.passthrough.iter().any(|a| a == "--groups");
    let all = cli.passthrough.iter().any(|a| a == "--all");
    let local = cli.passthrough.iter().any(|a| a == "--local");
    let for_agents = cli.passthrough.iter().any(|a| a == "--for-agents");
    let for_humans = cli.passthrough.iter().any(|a| a == "--for-humans");
    let with_status = cli.passthrough.iter().any(|a| a == "--status");
    let group_filters: Vec<&str> = cli
        .passthrough
        .iter()
        .filter_map(|arg| arg.strip_prefix('@'))
        .collect();
    if names_only && groups_only {
        bail!("--names and --groups cannot be used together");
    }
    if group_filters.len() > 1 {
        bail!("agent list accepts at most one @<group> filter");
    }
    if groups_only && !group_filters.is_empty() {
        bail!("@<group> and --groups cannot be used together");
    }
    if for_agents && for_humans {
        bail!("--for-agents and --for-humans cannot be used together");
    }
    if with_status && (names_only || groups_only) {
        bail!("--status cannot be used with --names or --groups");
    }
    // Without an explicit choice, an interactive terminal gets the full table and
    // everything else (an agent's shell, a pipe) gets the name/description view.
    let brief = for_agents || (!for_humans && !std::io::stdout().is_terminal());
    let catalogs = if groups_only || all || !group_filters.is_empty() {
        Catalogs::load_for_groups(cli.no_project, cli.catalog.as_deref())?
    } else {
        Catalogs::load(cli.no_project, cli.catalog.as_deref())?
    };
    // Only the full --all listing shows disabled entries; names, groups and
    // @group membership stay enabled-only for completions and group sends.
    let with_disabled = all && !names_only && !groups_only && group_filters.is_empty();
    let mut names = match (local, with_disabled) {
        (true, true) => catalogs.local_names_any(),
        (true, false) => catalogs.local_names(),
        (false, true) => catalogs.names_any(),
        (false, false) => catalogs.names(),
    };
    if groups_only {
        let groups = names
            .keys()
            .filter_map(|name| catalogs.resolve(name))
            .flat_map(|def| def.groups)
            .collect::<BTreeSet<_>>();
        for group in groups {
            println!("@{group}");
        }
        return Ok(0);
    }
    if let Some(group) = group_filters.first() {
        if group.is_empty() || !crate::identity::is_valid_base_name(group) {
            bail!(
                "invalid agent group '{group}': use @ followed by lowercase letters, numbers, and underscore"
            );
        }
        let members = names
            .keys()
            .filter(|name| {
                catalogs
                    .resolve(name)
                    .is_some_and(|def| def.groups.iter().any(|item| item == group))
            })
            .cloned()
            .collect::<Vec<_>>();
        if members.is_empty() {
            let groups = names
                .keys()
                .filter_map(|name| catalogs.resolve(name))
                .flat_map(|def| def.groups)
                .collect::<BTreeSet<_>>();
            let mut message = format!("unknown or empty agent group '@{group}'");
            if let Some(close) = closest(group, groups.iter()) {
                message.push_str(&format!(" (did you mean '@{close}'?)"));
            }
            if !groups.is_empty() {
                message.push_str(&format!(
                    "\nAvailable groups: {}",
                    groups
                        .into_iter()
                        .map(|name| format!("@{name}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            bail!(message);
        }
        names.retain(|name, _| members.contains(name));
    }

    if names_only {
        for name in names.keys() {
            println!("{name}");
        }
        return Ok(0);
    }

    if names.is_empty() {
        println!(
            "No {}agents defined. {}",
            if local { "project " } else { "" },
            if local {
                "Create .hcom/agents.json or run `hcom agent edit --project`.".to_string()
            } else {
                format!(
                    "Create {} or run `hcom agent edit`.",
                    global_catalog_path().display()
                )
            }
        );
        return Ok(0);
    }

    let status_columns = if with_status {
        AgentStatusColumns::load()
    } else {
        AgentStatusColumns::default()
    };

    if brief && !json {
        let width = names
            .keys()
            .map(|name| name.chars().count())
            .max()
            .unwrap_or(0);
        for name in names.keys() {
            let def = catalogs.resolve_any(name).unwrap_or_default();
            let marker = if def.disabled == Some(true) {
                "(disabled) "
            } else {
                ""
            };
            let allowed_dirs = roaming_dirs(&def);
            let mut description = effective(name, def, &Cli::default())
                .description
                .unwrap_or_else(|| "-".to_string());
            if !allowed_dirs.is_empty() {
                let dirs = allowed_dirs
                    .iter()
                    .map(|dir| shorten_home(&dir.to_string_lossy()))
                    .collect::<Vec<_>>();
                description.push_str(&format!(" (roaming_dirs: {})", dirs.join(", ")));
            }
            let values = status_columns
                .latest_cells(name)
                .into_iter()
                .zip(&status_columns.names)
                .filter(|(value, _)| value != "-")
                .map(|(value, column)| format!("{column}: {value}"))
                .collect::<Vec<_>>();
            if values.is_empty() {
                println!("{name:<width$}  {marker}{description}");
            } else {
                println!(
                    "{name:<width$}  {marker}{description}  [{}]",
                    values.join("; ")
                );
            }
        }
        return Ok(0);
    }

    let live: BTreeMap<String, LiveAgent> = live_agents()
        .into_iter()
        .map(|a| (a.name.clone(), a))
        .collect();

    if json {
        let mut out = Vec::new();
        for (name, source) in &names {
            let def = catalogs.resolve_any(name).unwrap_or_default();
            let disabled = def.disabled == Some(true);
            let allowed_dirs = roaming_dirs(&def);
            let eff = effective(name, def, &Cli::default());
            let mut entry = serde_json::json!({
                "name": name,
                "disabled": disabled,
                "roaming": eff.roaming,
                "description": eff.description,
                "source": source,
                "cli": eff.cli,
                "model": eff.model,
                "reasoning": eff.reasoning,
                "dir": (!eff.roaming).then_some(eff.dir),
                "agent_dir": eff.agent_dir,
                "instructions": eff.instructions,
                "skills": eff.skills,
                "session": eff.session,
                "window": eff.window,
                "terminal": eff.terminal,
                "groups": eff.groups,
                "status": live.get(name).map(|a| a.status.clone()),
            });
            if eff.roaming {
                entry["instances"] = serde_json::json!(roaming_instances(name, &live));
                entry["roaming_dirs"] = serde_json::json!(allowed_dirs);
            }
            if with_status {
                entry["status_columns"] = status_columns.json(name);
            }
            out.push(entry);
        }
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(0);
    }

    let rows: Vec<Vec<String>> = names
        .iter()
        .map(|(name, source)| {
            let def = catalogs.resolve_any(name).unwrap_or_default();
            let marker = if def.disabled == Some(true) {
                "  disabled"
            } else {
                ""
            };
            let allowed_dirs = roaming_dirs(&def);
            let eff = effective(name, def, &Cli::default());
            let where_ = match (&eff.session, &eff.terminal) {
                (Some(s), _) => format!("{s}:{}", eff.window),
                (None, Some(t)) => t.clone(),
                (None, None) => "-".to_string(),
            };
            let instances = if eff.roaming {
                roaming_instances(name, &live)
            } else {
                Vec::new()
            };
            let status = match live.get(name) {
                _ if !instances.is_empty() => {
                    format!("● {} roaming: {}", instances.len(), instances.join(", "))
                }
                Some(a) => format!("● {}", a.status),
                None => "○ -".to_string(),
            };
            let mut row = vec![
                name.clone(),
                eff.cli,
                eff.model.unwrap_or_else(|| "-".to_string()),
                where_,
                if eff.roaming && !allowed_dirs.is_empty() {
                    let dirs = allowed_dirs
                        .iter()
                        .map(|dir| shorten_home(&dir.to_string_lossy()))
                        .collect::<Vec<_>>();
                    format!("<project: {}>", dirs.join(", "))
                } else if eff.roaming {
                    "<project>".to_string()
                } else {
                    shorten_home(&eff.dir)
                },
                format!("{status}  [{source}]{marker}"),
            ];
            row.extend(status_columns.latest_cells(name));
            row
        })
        .collect();

    let mut headers: Vec<String> = ["NAME", "CLI", "MODEL", "WHERE", "DIR", "STATUS"]
        .map(String::from)
        .to_vec();
    headers.extend(status_columns.names.iter().cloned());
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in &rows {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(cell.chars().count());
        }
    }
    let render = |cells: &[String]| {
        let mut line = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i + 1 == cells.len() {
                line.push_str(cell);
            } else {
                line.push_str(&format!("{:<w$}  ", cell, w = widths[i]));
            }
        }
        line
    };
    println!("{}", render(&headers));
    for row in &rows {
        println!("{}", render(row));
    }
    Ok(0)
}

/// Stored status column values (`hcom agent list --status`), grouped by
/// catalog agent; only currently configured columns are shown.
#[derive(Default)]
struct AgentStatusColumns {
    /// Configured column names in config order.
    names: Vec<String>,
    /// Catalog agent -> (instance, column -> {value, updated_at}).
    by_agent: BTreeMap<String, Vec<(String, StoredColumns)>>,
}

impl AgentStatusColumns {
    fn load() -> Self {
        let names: Vec<String> = crate::status_columns::columns()
            .into_iter()
            .map(|c| c.name)
            .collect();
        let mut by_agent: BTreeMap<String, Vec<_>> = BTreeMap::new();
        if !names.is_empty()
            && let Ok(db) = HcomDb::open()
        {
            // An instance without a catalog agent is not covered, even under a catalog name.
            for (instance, agent, columns) in crate::status_columns::stored(&db) {
                if let Some(agent) = agent {
                    by_agent.entry(agent).or_default().push((instance, columns));
                }
            }
        }
        Self { names, by_agent }
    }

    fn updated_at(&self, columns: &StoredColumns) -> i64 {
        self.names
            .iter()
            .filter_map(|n| columns.get(n)?["updated_at"].as_i64())
            .max()
            .unwrap_or(0)
    }

    /// The agent's most recently updated instance that has a configured value.
    fn latest(&self, agent: &str) -> Option<&(String, StoredColumns)> {
        self.by_agent
            .get(agent)?
            .iter()
            .filter(|(_, columns)| self.updated_at(columns) > 0)
            .max_by_key(|(instance, columns)| (self.updated_at(columns), instance.clone()))
    }

    /// One table cell per configured column: the latest instance's value on
    /// one line, shortened; "-" when there is none.
    fn latest_cells(&self, agent: &str) -> Vec<String> {
        let latest = self.latest(agent);
        self.names
            .iter()
            .map(|n| {
                latest
                    .and_then(|(_, columns)| columns.get(n)?["value"].as_str())
                    .map(shorten_cell)
                    .unwrap_or_else(|| "-".to_string())
            })
            .collect()
    }

    /// `{"columns": [name], "latest": instance|null,
    /// "instances": {instance: [{name, value, updated_at}]}}`.
    fn json(&self, agent: &str) -> serde_json::Value {
        let mut instances = serde_json::Map::new();
        for (instance, columns) in self.by_agent.get(agent).into_iter().flatten() {
            if self.updated_at(columns) == 0 {
                continue;
            }
            let list: Vec<serde_json::Value> = self
                .names
                .iter()
                .map(|n| {
                    let stored = columns.get(n);
                    serde_json::json!({
                        "name": n,
                        "value": stored.map(|v| v["value"].clone()).unwrap_or(serde_json::Value::Null),
                        "updated_at": stored.map(|v| v["updated_at"].clone()).unwrap_or(serde_json::Value::Null),
                    })
                })
                .collect();
            instances.insert(instance.clone(), serde_json::Value::Array(list));
        }
        serde_json::json!({
            "columns": self.names,
            "latest": self.latest(agent).map(|(instance, _)| instance),
            "instances": instances,
        })
    }
}

const STATUS_CELL_MAX: usize = 40;

fn shorten_cell(value: &str) -> String {
    let line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= STATUS_CELL_MAX {
        return line;
    }
    let cut: String = line.chars().take(STATUS_CELL_MAX - 1).collect();
    format!("{cut}…")
}

fn shorten_home(path: &str) -> String {
    match home_dir() {
        Some(home) => {
            let home = home.to_string_lossy();
            match path.strip_prefix(home.as_ref()) {
                Some(rest) => format!("~{rest}"),
                None => path.to_string(),
            }
        }
        None => path.to_string(),
    }
}

fn cmd_show(rest: &[String]) -> Result<i32> {
    let Some(name) = rest.first().filter(|a| !a.starts_with('-')).cloned() else {
        bail!("Usage: hcom agent show <name>");
    };
    let cli = parse_cli(&rest[1..])?;
    let catalogs = Catalogs::load(cli.no_project, cli.catalog.as_deref())?;
    let mut def = catalogs
        .resolve(&name)
        .ok_or_else(|| unknown_agent_error(&name, &catalogs))?;
    let window_explicit = def.window.is_some() || cli.def.window.is_some();
    let mut roaming_root = None;
    let allowed_dirs = roaming_dirs(&def);
    let default_instance = if def.roaming == Some(true) {
        let cwd = std::env::current_dir()
            .map_err(|e| anyhow::anyhow!("cannot read CWD for roaming agent: {e}"))?;
        let db = HcomDb::open()?;
        // show only reports: a project outside roaming_dirs is marked, not refused.
        let (instance, root) = resolve_roaming_instance(&db, &name, &def, &cwd)?
            .expect("roaming definition must materialize");
        def.dir = Some(root.to_string_lossy().into_owned());
        roaming_root = Some(root);
        instance
    } else {
        validate_roaming_definition(&name, &def)?;
        name.clone()
    };
    let instance_name = cli.as_name.as_deref().unwrap_or(&default_instance);
    let mut eff = effective(instance_name, def, &cli);
    eff.env.insert(AGENT_NAME_ENV.to_string(), name.clone());
    apply_agy_policy_cwd(&mut eff)?;
    let configured_terminal = configured_terminal();
    apply_herdr_placement(
        &mut eff,
        roaming_root.as_deref().or(catalogs.project_root.as_deref()),
        window_explicit,
        configured_terminal.as_deref(),
    );
    let (strategy, mut warnings) = choose_strategy(&eff, configured_terminal.as_deref());
    warnings.extend(eff.skill_warnings.iter().cloned());
    if let Some(error) = &eff.bundle_access_error {
        warnings.push(error.clone());
    }
    if let Some(error) = &eff.reasoning_error {
        warnings.push(error.clone());
    }

    println!("name:      {}", eff.name);
    println!("roaming:   {}", eff.roaming);
    if let Some(description) = &eff.description {
        println!("description: {description}");
    }
    println!("cli:       {}", eff.cli);
    match &roaming_root {
        Some(root) if !roaming_root_allowed(root, &allowed_dirs) => {
            println!("dir:       {} (not allowed: see roaming_dirs)", eff.dir)
        }
        _ => println!("dir:       {}", eff.dir),
    }
    for dir in &allowed_dirs {
        println!("roaming_dirs: {}", dir.display());
    }
    if eff.idle_kill > 0 {
        let scope = if eff.idle_kill_agent_only {
            " (agent launches only)"
        } else {
            ""
        };
        println!("idle_kill: {}s{scope}", eff.idle_kill);
    }
    for skill in &eff.skills {
        println!(
            "skill:     {} — {} ({})",
            skill.name, skill.description, skill.path
        );
    }
    if let Some(dir) = &eff.agent_dir {
        println!("bundle:    {dir}");
    }
    if let Some(path) = &eff.instructions {
        println!("instructions: {path}");
    }
    if eff.continue_session
        && let Ok(db) = HcomDb::open()
    {
        let cfg = crate::commands::launch::load_hcom_config();
        let last_n = eff.continue_last.unwrap_or(cfg.continue_last as usize);
        if let Ok(continue_prompt) =
            build_continue_prompt(&db, &eff.name, last_n, eff.prompt.as_deref())
        {
            eff.prompt = Some(continue_prompt);
        }
    }
    println!(
        "start:     {}",
        if eff.continue_session {
            "continue"
        } else if eff.resume {
            "resume"
        } else {
            "clean"
        }
    );
    match &strategy {
        Strategy::Custom(c) => println!("terminal:  HCOM_TERMINAL={c}"),
        Strategy::Direct(Some(t)) => println!("terminal:  preset {t}"),
        Strategy::Direct(None) => match configured_terminal.as_deref() {
            Some(terminal) if terminal != "default" => {
                println!("terminal:  preset {terminal} (hcom config default)")
            }
            _ => println!("terminal:  hcom default (hcom config terminal)"),
        },
    }
    if let Some(tag) = &eff.tag {
        println!("tag:       {tag}");
    }
    if !eff.groups.is_empty() {
        println!("groups:    {}", eff.groups.join(", "));
    }
    if let Some(m) = &eff.model {
        println!("model:     {m}");
    }
    if let Some(reasoning) = &eff.reasoning {
        println!("reasoning: {reasoning}");
    }
    if !eff.env.is_empty() {
        println!(
            "env:       {}",
            eff.env
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    if !eff.inherit_env.is_empty() {
        println!("inherit_env: {}", eff.inherit_env.join(", "));
    }
    if !eff.extra.is_empty() {
        println!(
            "args:      {}",
            shell_words::join(eff.extra.iter().map(String::as_str))
        );
    }
    println!(
        "sources:   {}",
        catalogs
            .paths()
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    for w in warnings {
        println!("warning:   {w}");
    }
    println!();
    println!("command:");
    let mut shown = vec![hcom_bin()];
    shown.extend(launch_argv(
        &eff,
        &strategy,
        configured_terminal.as_deref(),
        eff.resume,
    ));
    println!("  {}", shell_words::join(shown.iter().map(String::as_str)));
    Ok(0)
}

fn cmd_attach(rest: &[String]) -> Result<i32> {
    let Some(name) = rest.first().filter(|a| !a.starts_with('-')).cloned() else {
        bail!("Usage: hcom agent attach <name>");
    };
    let cli = parse_cli(&rest[1..])?;
    let catalogs = Catalogs::load(cli.no_project, cli.catalog.as_deref())?;
    let mut def = catalogs.resolve(&name).unwrap_or_default();
    let instance_name = if def.roaming == Some(true) {
        let cwd = std::env::current_dir()
            .map_err(|e| anyhow::anyhow!("cannot read CWD for roaming agent: {e}"))?;
        let db = HcomDb::open()?;
        let (instance, root) = materialize_roaming_definition(&db, &name, &def, &cwd)?
            .expect("roaming definition must materialize");
        def.dir = Some(root.to_string_lossy().into_owned());
        instance
    } else {
        validate_roaming_definition(&name, &def)?;
        name.clone()
    };
    let eff = effective(&instance_name, def, &cli);
    match find_live(&instance_name) {
        Some(live) => {
            focus_running(&eff, &live)?;
            Ok(0)
        }
        None => {
            eprintln!("agent '{instance_name}' is not running");
            Ok(1)
        }
    }
}

const STARTER: &str = r#"{
  "version": 1,
  "defaults": {
    "cli": "claude"
  },
  "agents": {
    "example": {
      "description": "what this agent is for, shown to other agents",
      "dir": "~/projects/example",
      "cli": "codex",
      "session": "example"
    }
  }
}
"#;

fn cmd_edit(rest: &[String]) -> Result<i32> {
    let project = rest.iter().any(|a| a == "--project");
    let path = if project {
        let cwd = std::env::current_dir()?;
        find_project_hcom_dirs(&cwd)
            .pop()
            .unwrap_or_else(|| cwd.join(PROJECT_DIR))
            .join(PROJECT_FILE)
    } else {
        global_catalog_path()
    };
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, STARTER)?;
        println!("created {}", path.display());
    }
    let editor = std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .unwrap_or_else(|_| "vi".to_string());
    let parts = shell_words::split(&editor)?;
    let Some((bin, args)) = parts.split_first() else {
        bail!("empty $EDITOR");
    };
    let status = Command::new(bin).args(args).arg(&path).status()?;
    Ok(status.code().unwrap_or(1))
}

fn cmd_completions(rest: &[String]) -> Result<i32> {
    let shell = rest.first().map(String::as_str).unwrap_or("bash");
    let script = match shell {
        "bash" => {
            "_hcom_agent() {\n  local cur=${COMP_WORDS[COMP_CWORD]}\n  if [ \"$COMP_CWORD\" -eq 2 ]; then\n    COMPREPLY=( $(compgen -W \"$(hcom agent list --names 2>/dev/null) $(hcom agent list --groups 2>/dev/null) list show attach edit completions\" -- \"$cur\") )\n  fi\n}\ncomplete -F _hcom_agent hcom\n"
        }
        "zsh" => {
            "#compdef hcom\n_hcom_agent_names() {\n  local -a names groups\n  names=(${(f)\"$(hcom agent list --names 2>/dev/null)\"})\n  groups=(${(f)\"$(hcom agent list --groups 2>/dev/null)\"})\n  compadd -a names\n  compadd -a groups\n}\ncompdef _hcom_agent_names hcom-agent\n"
        }
        "fish" => {
            "complete -c hcom -n '__fish_seen_subcommand_from agent' -f -a \"(hcom agent list --names 2>/dev/null) (hcom agent list --groups 2>/dev/null)\"\n"
        }
        other => bail!("unsupported shell '{other}' (bash | zsh | fish)"),
    };
    print!("{script}");
    Ok(0)
}

// ── Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn def_from(json: &str) -> AgentDef {
        serde_json::from_str(json).unwrap()
    }

    /// Exit 2 is "readiness not observed yet", not "start failed". Sends must
    /// survive it, or the payload is lost while the agent comes up fine.
    #[test]
    fn still_launching_is_not_an_autostart_failure() {
        assert_eq!(classify_autostart_exit(0), AutostartOutcome::Started);
        assert_eq!(classify_autostart_exit(2), AutostartOutcome::StillLaunching);
        assert_eq!(classify_autostart_exit(1), AutostartOutcome::Failed);
        assert_eq!(classify_autostart_exit(127), AutostartOutcome::Failed);
    }

    #[test]
    fn roaming_context_uses_the_sender_directory_and_nearest_git_root() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("Weather App");
        let nested = project.join("services/api");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        let sender = SenderIdentity {
            kind: SenderKind::Instance,
            name: "developer".into(),
            instance_data: Some(serde_json::json!({"directory": nested})),
            session_id: None,
        };

        let context = roaming_context_directory(&sender, None).unwrap();
        let root = roaming_project_root(&context);
        assert_eq!(root, canonical_directory(&project));
        assert!(
            roaming_project_slug(&root)
                .unwrap()
                .starts_with("weather_app_")
        );
    }

    #[test]
    fn roaming_context_project_dir_overrides_the_sender_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let own = tmp.path().join("own");
        let other = tmp.path().join("other");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let sender = SenderIdentity {
            kind: SenderKind::Instance,
            name: "developer".into(),
            instance_data: Some(serde_json::json!({"directory": own})),
            session_id: None,
        };

        let context = roaming_context_directory(&sender, Some(&other)).unwrap();
        assert_eq!(context, canonical_directory(&other));
        assert!(roaming_context_directory(&sender, Some(&tmp.path().join("missing"))).is_err());
    }

    #[test]
    fn roaming_slug_appends_a_path_number_so_same_basenames_differ() {
        assert_eq!(
            roaming_project_slug(Path::new("/home/u/.hcom")).unwrap(),
            "hcom_807"
        );
        assert_eq!(
            roaming_project_slug(Path::new("/home/u/projects/hcom")).unwrap(),
            "hcom_518"
        );
    }

    #[test]
    fn roaming_slug_suffix_is_three_digits_from_100_to_999() {
        for index in 0..500 {
            let slug = roaming_project_slug(&PathBuf::from(format!("/p/{index}/app"))).unwrap();
            let suffix = slug.strip_prefix("app_").unwrap();
            assert_eq!(suffix.len(), 3, "{slug}");
            let number: u32 = suffix.parse().unwrap();
            assert!((100..=999).contains(&number), "{slug}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn roaming_slug_hashes_raw_bytes_of_non_utf8_parents() {
        use std::os::unix::ffi::OsStrExt;
        let first = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff/hcom"));
        let second = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xfe/hcom"));
        assert_ne!(
            roaming_project_slug(first).unwrap(),
            roaming_project_slug(second).unwrap()
        );
    }

    #[test]
    fn roaming_context_falls_back_to_the_nearest_project_catalog() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("docs");
        let nested = project.join("drafts");
        std::fs::create_dir_all(project.join(".hcom")).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(project.join(".hcom/agents.json"), "{}").unwrap();
        assert_eq!(roaming_project_root(&nested), canonical_directory(&project));
    }

    #[test]
    fn roaming_definition_rejects_static_placement() {
        let def = def_from(r#"{"roaming":true,"dir":"/tmp","session":"review"}"#);
        let error = validate_roaming_definition("reviewer", &def)
            .unwrap_err()
            .to_string();
        assert!(error.contains("dir, session"), "{error}");
    }

    #[test]
    fn roaming_root_allowed_matches_listed_dirs_and_their_subdirectories() {
        let allowed = [PathBuf::from("/w/pyznap"), PathBuf::from("/w/repos")];
        assert!(roaming_root_allowed(Path::new("/w/pyznap"), &allowed));
        assert!(roaming_root_allowed(
            Path::new("/w/repos/zfs-report"),
            &allowed
        ));
        assert!(!roaming_root_allowed(Path::new("/w/pyznap2"), &allowed));
        assert!(!roaming_root_allowed(Path::new("/w"), &allowed));
        assert!(roaming_root_allowed(Path::new("/anywhere"), &[]));
    }

    #[test]
    fn roaming_dirs_require_a_roaming_agent() {
        for raw in [
            r#"{"roaming_dirs":["/w/pyznap"]}"#,
            r#"{"roaming_dirs":[]}"#,
        ] {
            let error = validate_roaming_definition("reviewer", &def_from(raw))
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("requires \"roaming\": true"),
                "{raw}: {error}"
            );
        }
    }

    fn live_agent(name: &str, status: &str) -> LiveAgent {
        LiveAgent {
            name: name.to_string(),
            status: status.to_string(),
            tool: "codex".to_string(),
            directory: "/tmp/project".to_string(),
            launch_context: serde_json::json!({}),
            pid: None,
            replaceable: false,
        }
    }

    #[cfg(unix)]
    #[test]
    fn wait_for_exit_waits_until_the_process_is_gone() {
        use std::time::Duration;
        let mut running = Command::new("sleep").arg("5").spawn().unwrap();
        assert!(!wait_for_exit(running.id(), Duration::from_millis(100)));
        running.kill().unwrap();
        running.wait().unwrap();

        let mut exiting = Command::new("sleep").arg("0.2").spawn().unwrap();
        let pid = exiting.id();
        let reaper = std::thread::spawn(move || exiting.wait());
        assert!(wait_for_exit(pid, Duration::from_secs(5)));
        reaper.join().unwrap().unwrap();
    }

    #[test]
    fn live_location_uses_recorded_terminal_context() {
        let mut live = live_agent("milo", "listening");
        live.launch_context = serde_json::json!({
            "terminal_preset_effective": "herdr",
            "pane_id": "wM:p1"
        });
        assert_eq!(live.location().as_deref(), Some(", herdr wM:p1"));
    }

    #[test]
    fn catalog_autostart_waits_for_deliverable_registration() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("hcom.db");
        let db = HcomDb::open_at(&db_path).unwrap();
        db.conn()
            .execute(
                "INSERT INTO instances (name, status, status_context, created_at)
                 VALUES ('reviewer', 'stopped', '', 1.0)",
                [],
            )
            .unwrap();

        let writer_path = db_path.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let writer_db = HcomDb::open_at(&writer_path).unwrap();
            writer_db
                .conn()
                .execute(
                    "UPDATE instances
                     SET status = 'inactive', status_context = 'new'
                     WHERE name = 'reviewer'",
                    [],
                )
                .unwrap();
        });

        wait_for_catalog_agent_registration(&db, "reviewer", std::time::Duration::from_secs(1))
            .unwrap();
        writer.join().unwrap();
    }

    #[test]
    fn catalog_autostart_registration_timeout_rejects_stopped_row() {
        let tmp = tempfile::tempdir().unwrap();
        let db = HcomDb::open_at(&tmp.path().join("hcom.db")).unwrap();
        db.conn()
            .execute(
                "INSERT INTO instances (name, status, created_at)
                 VALUES ('reviewer', 'stopped', 1.0)",
                [],
            )
            .unwrap();

        let error = wait_for_catalog_agent_registration(&db, "reviewer", std::time::Duration::ZERO)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("did not register before timeout")
        );
    }

    #[test]
    fn merge_replaces_scalars_and_accumulates_env_and_args() {
        let mut base = def_from(r#"{"cli":"claude","env":{"A":"1"},"args":["--x"]}"#);
        let over = def_from(r#"{"cli":"codex","env":{"B":"2"},"args":["--y"]}"#);
        base.merge_from(&over);
        assert_eq!(base.cli.as_deref(), Some("codex"));
        assert_eq!(base.env.get("A").map(String::as_str), Some("1"));
        assert_eq!(base.env.get("B").map(String::as_str), Some("2"));
        assert_eq!(base.args, vec!["--x", "--y"]);
    }

    #[test]
    fn merge_accumulates_tool_args_and_replaces_tool_scalars() {
        let mut base = def_from(
            r#"{"tools":{"claude":{"model":"sonnet","reasoning":"low","args":["--a"]},"codex":{"model":"gpt-5"}}}"#,
        );
        let over =
            def_from(r#"{"tools":{"claude":{"model":"opus","reasoning":"high","args":["--b"]}}}"#);
        base.merge_from(&over);
        let claude = &base.tools["claude"];
        assert_eq!(claude.model.as_deref(), Some("opus"));
        assert_eq!(claude.reasoning.as_deref(), Some("high"));
        assert_eq!(claude.args, vec!["--a", "--b"]);
        assert_eq!(base.tools["codex"].model.as_deref(), Some("gpt-5"));
    }

    #[test]
    fn merge_replaces_system_prompt_and_empty_string_clears_it() {
        let mut def = def_from(r#"{"system_prompt":"global"}"#);
        def.merge_from(&def_from(r#"{"system_prompt":"project"}"#));
        assert_eq!(def.system_prompt.as_deref(), Some("project"));

        def.merge_from(&def_from(r#"{"system_prompt":""}"#));
        assert_eq!(effective("agent", def, &Cli::default()).system_prompt, None);
    }

    #[test]
    fn merge_accumulates_unique_groups() {
        let mut base = def_from(r#"{"groups":["all","review"]}"#);
        base.merge_from(&def_from(r#"{"groups":["review","backend"]}"#));
        assert_eq!(base.groups, vec!["all", "review", "backend"]);
    }

    #[test]
    fn merge_keeps_base_when_override_omits_field() {
        let mut base = def_from(r#"{"session":"ops","resume":true}"#);
        base.merge_from(&def_from(r#"{"cli":"codex"}"#));
        assert_eq!(base.session.as_deref(), Some("ops"));
        assert_eq!(base.resume, Some(true));
    }

    #[test]
    fn merge_replaces_resume_when_override_defines_it() {
        let mut base = def_from(r#"{"resume":true}"#);
        base.merge_from(&def_from(r#"{"resume":false}"#));
        assert_eq!(base.resume, Some(false));
    }

    #[test]
    fn merge_replaces_description_and_effective_collapses_it_to_one_line() {
        let mut base = def_from(r#"{"description":"old"}"#);
        base.merge_from(&def_from("{\"description\":\"new  desc\\n  second line\"}"));
        let eff = effective("a", base, &Cli::default());
        assert_eq!(eff.description.as_deref(), Some("new desc second line"));
    }

    #[test]
    fn blank_description_is_treated_as_unset() {
        let eff = effective("a", def_from(r#"{"description":"  "}"#), &Cli::default());
        assert_eq!(eff.description, None);
    }

    #[test]
    fn unknown_field_is_rejected() {
        let err = serde_json::from_str::<AgentDef>(r#"{"drr":"typo"}"#);
        assert!(err.is_err());
    }

    fn catalogs_from(pairs: &[(&str, &str, &str)]) -> Catalogs {
        // (label, base_dir, json)
        let files = pairs
            .iter()
            .map(|(label, base, json)| {
                let mut catalog: Catalog = serde_json::from_str(json).unwrap();
                let base = PathBuf::from(base);
                if let Some(dir) = catalog.defaults.dir.take() {
                    catalog.defaults.dir = Some(expand_path(&dir, &base));
                }
                for d in catalog.agents.values_mut() {
                    if let Some(dir) = d.dir.take() {
                        d.dir = Some(expand_path(&dir, &base));
                    }
                }
                CatalogFile {
                    path: base.join("catalog.json"),
                    label: label.to_string(),
                    defaults_apply_to: catalog.agents.keys().cloned().collect(),
                    catalog,
                    sidecar: None,
                }
            })
            .collect::<Vec<_>>();
        let (project_files, base_files) =
            files.into_iter().partition(|file| file.label == "project");
        Catalogs {
            base_files,
            project_files,
            project_root: None,
        }
    }

    #[test]
    fn project_layer_overrides_global_and_can_add_agents() {
        let c = catalogs_from(&[
            (
                "global",
                "/home/u",
                r#"{"defaults":{"cli":"claude","terminal":"herdr"},"agents":{"a":{"dir":"/g","model":"opus"}}}"#,
            ),
            (
                "project",
                "/repo",
                r#"{"defaults":{"cli":"codex"},"agents":{"a":{"model":"gpt-5"},"b":{"dir":"."}}}"#,
            ),
        ]);
        let a = c.resolve("a").unwrap();
        assert_eq!(a.cli.as_deref(), Some("codex"), "project defaults win");
        // An agent the project catalog never mentions keeps the global defaults.
        let c2 = catalogs_from(&[
            (
                "global",
                "/home/u",
                r#"{"defaults":{"cli":"claude"},"agents":{"only_global":{}}}"#,
            ),
            (
                "project",
                "/repo",
                r#"{"defaults":{"cli":"codex"},"agents":{"other":{}}}"#,
            ),
        ]);
        assert_eq!(
            c2.resolve("only_global").unwrap().cli.as_deref(),
            Some("claude")
        );
        assert_eq!(a.model.as_deref(), Some("gpt-5"));
        assert_eq!(a.dir, None, "project agent ignores same-named global entry");

        let b = c.resolve("b").unwrap();
        assert_eq!(
            b.dir.as_deref(),
            Some("/repo"),
            "project dir is relative to the catalog"
        );
        assert_eq!(
            b.terminal.as_deref(),
            Some("herdr"),
            "global defaults fill fields omitted by the project"
        );
        assert!(c.resolve("missing").is_none());
        assert_eq!(c.names().get("a").map(String::as_str), Some("project"));
    }

    #[test]
    fn disabled_merges_by_layer_and_hides_the_agent() {
        let c = catalogs_from(&[
            (
                "global",
                "/home/u",
                r#"{"defaults":{"disabled":true},"agents":{"off":{"groups":["g"]},"on":{"disabled":false,"groups":["g"]}}}"#,
            ),
            (
                "project",
                "/repo",
                r#"{"agents":{"local_off":{"disabled":true},"local_on":{}}}"#,
            ),
        ]);
        assert!(c.resolve("off").is_none(), "global defaults disable it");
        assert_eq!(c.resolve_any("off").unwrap().disabled, Some(true));
        assert_eq!(c.resolve("on").unwrap().disabled, Some(false));
        assert!(c.resolve("local_off").is_none());
        assert_eq!(
            c.names().keys().cloned().collect::<Vec<_>>(),
            ["on"],
            "global defaults also disable project agents, local_on included"
        );
        assert_eq!(c.names_any().len(), 4);
        assert!(c.local_names().is_empty());
        assert_eq!(
            c.local_names_any().keys().cloned().collect::<Vec<_>>(),
            ["local_off", "local_on"]
        );
        assert_eq!(c.group_members("g"), ["on"]);
    }

    #[test]
    fn relative_dir_resolves_against_its_own_catalog_base() {
        assert_eq!(expand_path("sub/x", Path::new("/base")), "/base/sub/x");
        assert_eq!(expand_path("/abs", Path::new("/base")), "/abs");
        assert_eq!(expand_path("./a/../b", Path::new("/base")), "/base/b");
    }

    #[test]
    fn bundle_instructions_follow_fixed_system_prompt() {
        let mut def = def_from(r#"{"dir":"/work","system_prompt":"fixed"}"#);
        def.agent_dir = Some("/work/.hcom/agents/reviewer".into());
        def.instructions = Some("/work/.hcom/agents/reviewer/SOUL.md".into());
        def.instructions_content = Some("learned".into());
        let eff = effective("reviewer", def, &Cli::default());
        let prompt = eff.system_prompt.unwrap();
        assert!(prompt.starts_with("fixed\n\n# Agent bundle instructions\n\nBundle directory: `/work/.hcom/agents/reviewer`\nInstruction file: `/work/.hcom/agents/reviewer/SOUL.md`"));
        assert!(prompt.ends_with("learned"));
        assert_eq!(
            eff.bundle_args,
            ["--add-dir", "/work/.hcom/agents/reviewer"],
            "Claude discovers nested bundle skills through --add-dir"
        );
    }

    #[test]
    fn skill_metadata_fallbacks_and_manifest_are_deterministic() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("reviewer");
        std::fs::create_dir_all(bundle.join("skills/zeta")).unwrap();
        std::fs::create_dir_all(bundle.join("skills/alpha")).unwrap();
        std::fs::write(
            bundle.join("skills/zeta/SKILL.md"),
            "---\nname: inspect\ndescription: Inspect releases\n---\n# Ignored",
        )
        .unwrap();
        std::fs::write(bundle.join("skills/alpha/SKILL.md"), "# Alpha fallback").unwrap();

        let (skills, warnings) = discover_agent_skills(bundle.to_str().unwrap());
        assert_eq!(
            skills.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["alpha", "inspect"]
        );
        assert_eq!(skills[0].description, "Alpha fallback");
        assert_eq!(warnings.len(), 1);

        let prompt = build_agent_instructions(None, None, None, None, &skills, true).unwrap();
        assert!(prompt.starts_with("# Available agent skills"));
        assert!(prompt.find("## alpha").unwrap() < prompt.find("## inspect").unwrap());
        assert!(prompt.contains(&skills[0].path));
    }

    #[test]
    fn unsupported_system_prompt_emits_startup_read_directive_instead_of_inlined_body() {
        let mut def = def_from(r#"{"cli":"antigravity","dir":"/work"}"#);
        def.agent_dir = Some("/work/.hcom/agents/dippy".into());
        def.instructions = Some("/work/.hcom/agents/dippy/SOUL.md".into());
        def.instructions_content = Some("MANDATORY SOUL CONTENT".into());
        let eff = effective("dippy", def, &Cli::default());
        let prompt = eff.system_prompt.unwrap();
        assert!(prompt.contains("Instruction file: `/work/.hcom/agents/dippy/SOUL.md`"));
        assert!(prompt.contains(
            "At the start of every new session, before taking task action, read `/work/.hcom/agents/dippy/SOUL.md` completely in full to load your identity, rules, and procedures."
        ));
        assert!(
            !prompt.contains("MANDATORY SOUL CONTENT"),
            "unsupported CLI must not inline instruction body"
        );
    }

    #[test]
    fn claude_uses_native_bundle_skills_while_codex_keeps_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("reviewer");
        std::fs::create_dir_all(bundle.join("skills/review")).unwrap();
        std::fs::write(
            bundle.join("skills/review/SKILL.md"),
            "---\nname: review\ndescription: Review changes\n---\n",
        )
        .unwrap();
        for (cli, should_have_manifest) in [("claude", false), ("codex", true)] {
            let mut def = def_from(&format!(r#"{{"cli":"{cli}","dir":"/work"}}"#));
            def.agent_dir = Some(bundle.to_string_lossy().into_owned());
            def.system_prompt = Some("fixed".into());
            let eff = effective("reviewer", def, &Cli::default());
            assert_eq!(eff.skills.len(), 1);
            assert_eq!(
                eff.system_prompt
                    .as_deref()
                    .unwrap()
                    .contains("# Available agent skills"),
                should_have_manifest,
                "cli={cli}"
            );
        }
    }

    #[test]
    fn skill_metadata_accepts_windows_crlf() {
        let (name, description, valid) = parse_skill_metadata(
            "---\r\nname: windows\r\ndescription: Works everywhere\r\n---\r\n# Heading\r\n",
            "fallback",
        );
        assert!(valid);
        assert_eq!(name, "windows");
        assert_eq!(description, "Works everywhere");
    }

    #[test]
    fn duplicate_skill_names_warn_without_dropping_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("reviewer");
        for dir in ["one", "two"] {
            std::fs::create_dir_all(bundle.join("skills").join(dir)).unwrap();
            std::fs::write(
                bundle.join("skills").join(dir).join("SKILL.md"),
                "---\nname: same\ndescription: Shared\n---\n",
            )
            .unwrap();
        }
        let (skills, warnings) = discover_agent_skills(bundle.to_str().unwrap());
        assert_eq!(skills.len(), 2);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("duplicate skill name"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn skill_symlink_outside_bundle_loads_through_bundle_path() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("reviewer");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(bundle.join("skills")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(
            outside.join("SKILL.md"),
            "---\nname: linked\ndescription: Linked skill\n---\n",
        )
        .unwrap();
        symlink(&outside, bundle.join("skills/linked")).unwrap();
        let (skills, warnings) = discover_agent_skills(bundle.to_str().unwrap());
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].name, "linked");
        assert_eq!(
            skills[0].path,
            bundle.join("skills/linked/SKILL.md").to_string_lossy()
        );
    }

    #[test]
    fn external_bundle_uses_cli_access_or_reports_unsupported_tool() {
        for (cli, expected) in [
            ("claude", vec!["--add-dir", "/agent/reviewer"]),
            ("codex", vec!["--add-dir", "/agent/reviewer"]),
            ("agy", vec![]),
            ("antigravity", vec![]),
            ("gemini", vec!["--include-directories", "/agent/reviewer"]),
            ("omp", vec!["--add-dir=/agent/reviewer"]),
            ("copilot", vec!["--add-dir=/agent/reviewer"]),
        ] {
            let mut def = def_from(&format!(r#"{{"dir":"/work","cli":"{cli}"}}"#));
            def.agent_dir = Some("/agent/reviewer".into());
            let eff = effective("reviewer", def, &Cli::default());
            assert_eq!(eff.bundle_args, expected, "cli={cli}");
            assert!(eff.bundle_access_error.is_none(), "cli={cli}");
        }

        for (cli, key) in [
            ("opencode", "OPENCODE_CONFIG_CONTENT"),
            ("kilo", "KILO_CONFIG_CONTENT"),
        ] {
            let mut def = def_from(&format!(r#"{{"dir":"/work","cli":"{cli}"}}"#));
            def.agent_dir = Some("/agent/reviewer".into());
            let eff = effective("reviewer", def, &Cli::default());
            let config: serde_json::Value = serde_json::from_str(&eff.env[key]).unwrap();
            assert_eq!(
                config["permission"]["external_directory"]["/agent/reviewer/**"],
                "allow"
            );
        }

        let mut pi_def = def_from(r#"{"dir":"/work","cli":"pi"}"#);
        pi_def.agent_dir = Some("/agent/reviewer".into());
        let pi = effective("reviewer", pi_def, &Cli::default());
        assert!(
            pi.bundle_access_error
                .as_deref()
                .is_some_and(|e| e.contains("pi"))
        );
    }

    #[test]
    fn bundle_discovery_rejects_invalid_agent_directory_name() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("agents/Bad-Name");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("SOUL.md"), "instructions").unwrap();
        let error = load_catalog_file(&tmp.path().join("agents.json"), tmp.path(), "test".into())
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("invalid agent bundle name 'Bad-Name'"),
            "{error}"
        );
    }

    #[test]
    fn bundle_discovery_rejects_unreadable_declared_soul_md() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("agents/broken");
        std::fs::create_dir_all(&bundle).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(bundle.join("nonexistent.md"), bundle.join("SOUL.md")).unwrap();
        #[cfg(windows)]
        let _ = std::os::windows::fs::symlink_file(
            bundle.join("nonexistent.md"),
            bundle.join("SOUL.md"),
        );

        let error = load_catalog_file(&tmp.path().join("agents.json"), tmp.path(), "test".into())
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("cannot read agent bundle instructions"),
            "{error}"
        );
    }

    #[test]
    fn bundle_discovery_allows_optional_bundle_without_soul_md() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("agents/declared");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("NOTES.md"), "# Notes").unwrap();

        std::fs::write(
            tmp.path().join("agents.json"),
            r#"{"agents":{"declared":{"dir":"/work"}}}"#,
        )
        .unwrap();

        let catalog_file =
            load_catalog_file(&tmp.path().join("agents.json"), tmp.path(), "test".into()).unwrap();
        let def = catalog_file.catalog.agents.get("declared").unwrap();
        assert_eq!(def.instructions, None);
        assert_eq!(def.instructions_content, None);
        assert!(def.agent_dir.is_some());
    }

    #[test]
    fn imports_selected_agents_and_keeps_source_relative_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("project");
        let overlay = tmp.path().join("overlay");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&overlay).unwrap();
        std::fs::write(
            project.join(PROJECT_FILE),
            r#"{"defaults":{"cli":"codex"},"agents":{
                "ops_main":{"dir":"work","model":"base"},
                "private":{"dir":"private"}}}"#,
        )
        .unwrap();
        std::fs::write(
            overlay.join("hermes.json"),
            r#"{"imports":[{"from":"../project/agents.json","agents":["ops_main"]}],
                "agents":{"ops_main":{"model":"overlay"},"hermes_local":{"dir":"."}}}"#,
        )
        .unwrap();

        let files = load_catalog_tree(
            &overlay.join("hermes.json"),
            &overlay,
            "extra".to_string(),
            &mut Vec::new(),
        )
        .unwrap();
        let catalogs = Catalogs {
            base_files: files,
            project_files: Vec::new(),
            project_root: None,
        };
        let ops = catalogs.resolve("ops_main").unwrap();
        assert_eq!(ops.cli.as_deref(), Some("codex"));
        assert_eq!(ops.model.as_deref(), Some("overlay"));
        assert_eq!(
            ops.dir.as_deref(),
            Some(project.join("work").to_string_lossy().as_ref())
        );
        assert!(catalogs.resolve("private").is_none());
        assert_eq!(
            catalogs.resolve("hermes_local").unwrap().dir.as_deref(),
            Some(overlay.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn importing_catalog_defaults_reach_agents_it_only_imports() {
        let tmp = tempfile::tempdir().unwrap();
        let inner = tmp.path().join("inner");
        let outer = tmp.path().join("outer");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir_all(&outer).unwrap();
        std::fs::write(
            inner.join("agents.json"),
            r#"{"agents":{"nested":{"dir":"."}}}"#,
        )
        .unwrap();
        std::fs::write(
            outer.join("agents.json"),
            r#"{"imports":[{"from":"../inner/agents.json"}],
                "defaults":{"cli":"claude","session":"shared"},
                "agents":{"local":{}}}"#,
        )
        .unwrap();

        let files = load_catalog_tree(
            &outer.join("agents.json"),
            &outer,
            "extra".to_string(),
            &mut Vec::new(),
        )
        .unwrap();
        let catalogs = Catalogs {
            base_files: files,
            project_files: Vec::new(),
            project_root: None,
        };
        let nested = catalogs.resolve("nested").unwrap();
        assert_eq!(nested.cli.as_deref(), Some("claude"));
        assert_eq!(nested.session.as_deref(), Some("shared"));
    }

    #[test]
    fn group_loading_sees_agents_hidden_by_selective_imports() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source.json");
        let root = tmp.path().join("root.json");
        std::fs::write(
            &source,
            r#"{"agents":{"public":{"groups":["crew"]},"private":{"groups":["crew"]}}}"#,
        )
        .unwrap();
        std::fs::write(
            &root,
            r#"{"imports":[{"from":"source.json","agents":["public"]}]}"#,
        )
        .unwrap();

        let visible = load_catalog_tree(&root, tmp.path(), "root".into(), &mut Vec::new()).unwrap();
        let all =
            load_catalog_tree_with_mode(&root, tmp.path(), "root".into(), &mut Vec::new(), true)
                .unwrap();
        let visible = Catalogs {
            base_files: visible,
            project_files: Vec::new(),
            project_root: None,
        };
        let all = Catalogs {
            base_files: all,
            project_files: Vec::new(),
            project_root: None,
        };

        assert_eq!(visible.group_members("crew"), vec!["public"]);
        assert_eq!(all.group_members("crew"), vec!["private", "public"]);
    }

    #[test]
    fn invalid_group_name_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("agents.json");
        std::fs::write(&path, r#"{"agents":{"a":{"groups":["Bad-Group"]}}}"#).unwrap();
        let error = load_catalog_file(&path, tmp.path(), "test".into())
            .unwrap_err()
            .to_string();
        assert!(error.contains("invalid agent group 'Bad-Group'"), "{error}");
    }

    #[test]
    fn imported_project_catalog_resolves_dirs_from_parent_of_hcom() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("project");
        let project_hcom = project.join(PROJECT_DIR);
        let overlay = tmp.path().join("overlay");
        std::fs::create_dir_all(&project_hcom).unwrap();
        std::fs::create_dir_all(&overlay).unwrap();
        std::fs::write(
            project_hcom.join(PROJECT_FILE),
            r#"{"agents":{"ops_main":{"dir":"."}}}"#,
        )
        .unwrap();
        std::fs::write(
            overlay.join("agents.json"),
            format!(
                r#"{{"imports":[{{"from":{}}}]}}"#,
                serde_json::to_string(&project_hcom.join(PROJECT_FILE)).unwrap()
            ),
        )
        .unwrap();

        let files = load_catalog_tree(
            &overlay.join("agents.json"),
            &overlay,
            "global".to_string(),
            &mut Vec::new(),
        )
        .unwrap();
        let catalogs = Catalogs {
            base_files: files,
            project_files: Vec::new(),
            project_root: None,
        };
        assert_eq!(
            catalogs.resolve("ops_main").unwrap().dir.as_deref(),
            Some(project.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn imports_are_transitive_and_cycles_are_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a.json");
        let b = tmp.path().join("b.json");
        let c = tmp.path().join("c.json");
        std::fs::write(&a, r#"{"imports":[{"from":"b.json"}],"agents":{"a":{}}}"#).unwrap();
        std::fs::write(&b, r#"{"imports":[{"from":"c.json"}],"agents":{"b":{}}}"#).unwrap();
        std::fs::write(&c, r#"{"agents":{"c":{}}}"#).unwrap();

        let files = load_catalog_tree(&a, tmp.path(), "root".to_string(), &mut Vec::new()).unwrap();
        let catalogs = Catalogs {
            base_files: files,
            project_files: Vec::new(),
            project_root: None,
        };
        assert_eq!(
            catalogs.names().keys().cloned().collect::<Vec<_>>(),
            ["a", "b", "c"]
        );

        std::fs::write(&c, r#"{"imports":[{"from":"a.json"}],"agents":{"c":{}}}"#).unwrap();
        let error = load_catalog_tree(&a, tmp.path(), "root".to_string(), &mut Vec::new())
            .unwrap_err()
            .to_string();
        assert!(error.contains("catalog import cycle"), "{error}");
        assert!(error.contains("a.json"), "{error}");
    }

    #[test]
    fn selected_import_rejects_unknown_agents() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source.json");
        let root = tmp.path().join("root.json");
        std::fs::write(&source, r#"{"agents":{"known":{}}}"#).unwrap();
        std::fs::write(
            &root,
            r#"{"imports":[{"from":"source.json","agents":["missing"]}]}"#,
        )
        .unwrap();
        let error = load_catalog_tree(&root, tmp.path(), "root".to_string(), &mut Vec::new())
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("requests unknown agent(s): missing"),
            "{error}"
        );
    }

    #[test]
    fn idle_kill_defaults_apply_and_agents_override() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("base.json");
        let root = tmp.path().join("root.json");
        std::fs::write(
            &base,
            r#"{"defaults":{"idle_kill":600},"agents":{"plain":{},"off":{"idle_kill":0},"no":{"idle_kill":false}}}"#,
        )
        .unwrap();
        std::fs::write(
            &root,
            r#"{"imports":[{"from":"base.json"}],"agents":{"short":{"idle_kill":30}}}"#,
        )
        .unwrap();
        let files =
            load_catalog_tree(&root, tmp.path(), "root".to_string(), &mut Vec::new()).unwrap();
        let catalogs = Catalogs {
            base_files: files,
            project_files: Vec::new(),
            project_root: None,
        };
        let secs = |name: &str| {
            let cli = parse_cli(&[]).unwrap();
            effective(name, catalogs.resolve(name).unwrap(), &cli).idle_kill
        };
        assert_eq!(secs("plain"), 600);
        assert_eq!(secs("off"), 0);
        assert_eq!(secs("no"), 0);
        assert_eq!(secs("short"), 30);
        assert_eq!(eff_of("{}", &[]).idle_kill, 0);
    }

    #[test]
    fn idle_kill_rejects_invalid_values_naming_the_agent() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("agents.json");
        for bad in ["-5", "1.5", "\"60\"", "true"] {
            std::fs::write(
                &path,
                format!(r#"{{"agents":{{"reviewer":{{"idle_kill":{bad}}}}}}}"#),
            )
            .unwrap();
            let error = load_catalog_tree(&path, tmp.path(), "root".to_string(), &mut Vec::new())
                .unwrap_err()
                .to_string();
            assert!(error.contains("agent 'reviewer'"), "{bad}: {error}");
            assert!(error.contains("idle_kill"), "{bad}: {error}");
        }
        std::fs::write(&path, r#"{"defaults":{"idle_kill":-1}}"#).unwrap();
        let error = load_catalog_tree(&path, tmp.path(), "root".to_string(), &mut Vec::new())
            .unwrap_err()
            .to_string();
        assert!(error.contains("in defaults"), "{error}");
    }

    #[test]
    fn expand_vars_substitutes_known_and_drops_unknown() {
        unsafe { std::env::set_var("HCOM_TEST_VAR", "val") };
        assert_eq!(expand_vars("x/$HCOM_TEST_VAR/y"), "x/val/y");
        assert_eq!(expand_vars("x/${HCOM_TEST_VAR}/y"), "x/val/y");
        assert_eq!(expand_vars("$HCOM_TEST_MISSING_VAR/y"), "/y");
        assert_eq!(expand_vars("100% $"), "100% $");
    }

    fn eff_of(json: &str, cli_args: &[&str]) -> Effective {
        let cli = parse_cli(&cli_args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        effective("ops_main", def_from(json), &cli)
    }

    #[test]
    fn cli_flags_win_over_catalog_and_unknown_flags_pass_through() {
        let eff = eff_of(
            r#"{"cli":"claude","dir":"/w","args":["--from-catalog"]}"#,
            &[
                "--cli",
                "codex",
                "--model",
                "gpt-5",
                "--dangerously-skip-permissions",
            ],
        );
        assert_eq!(eff.cli, "codex");
        assert_eq!(eff.model.as_deref(), Some("gpt-5"));
        assert_eq!(
            eff.extra,
            vec!["--from-catalog", "--dangerously-skip-permissions"]
        );
    }

    #[test]
    fn effective_cli_selects_matching_tool_profile() {
        let json = r#"{
            "cli":"claude",
            "model":"legacy",
            "reasoning":"low",
            "prompt":"shared",
            "args":["--common"],
            "tools":{
                "claude":{"model":"sonnet","reasoning":"high","prompt":"claude prompt","args":["--agent","reviewer"]},
                "codex":{"model":"gpt-5","reasoning":"xhigh","system_prompt":"codex system","args":["--sandbox","workspace-write"]}
            }
        }"#;

        let claude = eff_of(json, &[]);
        assert_eq!(claude.cli, "claude");
        assert_eq!(claude.model.as_deref(), Some("sonnet"));
        assert_eq!(claude.reasoning.as_deref(), Some("high"));
        assert_eq!(claude.prompt.as_deref(), Some("claude prompt"));
        assert_eq!(claude.extra, vec!["--common", "--agent", "reviewer"]);

        let codex = eff_of(json, &["--cli", "codex"]);
        assert_eq!(codex.cli, "codex");
        assert_eq!(codex.model.as_deref(), Some("gpt-5"));
        assert_eq!(codex.reasoning.as_deref(), Some("xhigh"));
        assert_eq!(codex.prompt.as_deref(), Some("shared"));
        assert_eq!(codex.system_prompt.as_deref(), Some("codex system"));
        assert_eq!(
            codex.extra,
            vec!["--common", "--sandbox", "workspace-write"]
        );
    }

    #[test]
    fn command_line_overrides_selected_tool_profile() {
        let eff = eff_of(
            r#"{"cli":"claude","tools":{"codex":{"model":"profile","reasoning":"high","prompt":"profile prompt","args":["--profile"]}}}"#,
            &[
                "--cli",
                "codex",
                "--model",
                "cli",
                "--reasoning",
                "xhigh",
                "--hcom-prompt",
                "cli prompt",
                "--extra",
            ],
        );
        assert_eq!(eff.model.as_deref(), Some("cli"));
        assert_eq!(eff.reasoning.as_deref(), Some("xhigh"));
        assert_eq!(eff.prompt.as_deref(), Some("cli prompt"));
        assert_eq!(eff.extra, vec!["--profile", "--extra"]);
    }

    #[test]
    fn double_dash_forwards_everything_verbatim() {
        let eff = eff_of(r#"{"dir":"/w"}"#, &["--", "--cli", "not-consumed"]);
        assert_eq!(eff.cli, DEFAULT_CLI);
        assert_eq!(eff.extra, vec!["--cli", "not-consumed"]);
    }

    #[test]
    fn window_defaults_to_agent_name_and_empty_session_disables_placement() {
        let eff = eff_of(r#"{"dir":"/w","session":"ops","terminal":"herdr"}"#, &[]);
        assert_eq!(eff.window, "ops_main");
        assert_eq!(eff.session.as_deref(), Some("ops"));

        let eff = eff_of(r#"{"dir":"/w","session":"ops"}"#, &["--session", ""]);
        assert!(eff.session.is_none());
    }

    #[test]
    fn strategy_prefers_terminal_command_then_preset() {
        let eff = eff_of(r#"{"dir":"/w","terminal_command":"myterm {script}"}"#, &[]);
        let (s, _) = choose_strategy(&eff, None);
        assert_eq!(s, Strategy::Custom("myterm {script}".into()));

        let eff = eff_of(r#"{"dir":"/w","terminal":"wezterm-tab"}"#, &[]);
        let (s, _) = choose_strategy(&eff, None);
        assert_eq!(s, Strategy::Direct(Some("wezterm-tab".into())));

        let eff = eff_of(r#"{"dir":"/w"}"#, &[]);
        let (s, _) = choose_strategy(&eff, None);
        assert_eq!(s, Strategy::Direct(None));
    }

    #[test]
    fn session_with_non_herdr_preset_warns_and_falls_back() {
        for terminal in ["kitty-tab", "tmux"] {
            let eff = eff_of(
                &format!(r#"{{"dir":"/w","session":"ops","terminal":"{terminal}"}}"#),
                &[],
            );
            let (s, warnings) = choose_strategy(&eff, None);
            assert_eq!(s, Strategy::Direct(Some(terminal.into())));
            assert!(warnings[0].contains("is not herdr"));
        }
    }

    #[test]
    fn herdr_uses_session_as_workspace_and_window_as_tab() {
        let mut eff = eff_of(
            r#"{"dir":"/work/repo","session":"repo","window":"review","terminal":"herdr"}"#,
            &[],
        );
        apply_herdr_placement(&mut eff, Some(Path::new("/work/repo")), true, None);
        assert_eq!(
            eff.env.get("HCOM_HERDR_WORKSPACE").map(String::as_str),
            Some("repo")
        );
        assert_eq!(
            eff.env.get("HCOM_HERDR_TAB").map(String::as_str),
            Some("review")
        );
        let (strategy, warnings) = choose_strategy(&eff, None);
        assert_eq!(strategy, Strategy::Direct(Some("herdr".into())));
        assert!(warnings.is_empty());
    }

    #[test]
    fn herdr_defaults_to_project_space_and_agent_tab() {
        let mut eff = eff_of(r#"{"dir":"/work/repo","terminal":"herdr"}"#, &[]);
        apply_herdr_placement(&mut eff, Some(Path::new("/work/repo")), false, None);
        assert_eq!(eff.session.as_deref(), Some("repo"));
        assert_eq!(eff.window, eff.name);
    }

    #[test]
    fn herdr_default_space_is_the_agent_directory_not_the_caller_project() {
        let caller = Some(Path::new("/work/ops-repo"));
        let mut eff = eff_of(r#"{"dir":"/home/u/projects/hcom","terminal":"herdr"}"#, &[]);
        apply_herdr_placement(&mut eff, caller, false, None);
        assert_eq!(eff.session.as_deref(), Some("hcom"));

        let mut eff = eff_of(r#"{"terminal":"herdr"}"#, &["--dir", "/srv/wiki"]);
        apply_herdr_placement(&mut eff, caller, false, None);
        assert_eq!(eff.session.as_deref(), Some("wiki"));

        let mut eff = eff_of(r#"{"dir":"/work/ops-repo/roles","terminal":"herdr"}"#, &[]);
        apply_herdr_placement(&mut eff, caller, false, None);
        assert_eq!(eff.session.as_deref(), Some("roles"));

        let mut eff = eff_of(
            r#"{"dir":"/srv/wiki","session":"x","terminal":"herdr"}"#,
            &[],
        );
        apply_herdr_placement(&mut eff, caller, false, None);
        assert_eq!(eff.session.as_deref(), Some("x"));
    }

    #[test]
    fn herdr_default_space_without_dir_is_the_caller_project() {
        // No dir: the agent runs in the caller's CWD (possibly a project
        // subdirectory), so the caller's project names the workspace.
        let mut eff = eff_of(r#"{"terminal":"herdr"}"#, &[]);
        assert!(!eff.dir_explicit);
        apply_herdr_placement(&mut eff, Some(Path::new("/work/ops-repo")), false, None);
        assert_eq!(eff.session.as_deref(), Some("ops-repo"));
    }

    #[test]
    fn configured_herdr_overrides_parent_placement() {
        let mut eff = eff_of(
            r#"{"dir":"/work/repo","session":"child-space","env":{"HCOM_HERDR_WORKSPACE":"parent-space","HCOM_HERDR_TAB":"parent-tab"}}"#,
            &[],
        );
        apply_herdr_placement(
            &mut eff,
            Some(Path::new("/work/repo")),
            false,
            Some("herdr"),
        );
        assert_eq!(
            eff.env.get("HCOM_HERDR_WORKSPACE").map(String::as_str),
            Some("child-space")
        );
        assert_eq!(
            eff.env.get("HCOM_HERDR_TAB").map(String::as_str),
            Some("ops_main")
        );
    }

    #[test]
    fn session_without_herdr_terminal_warns() {
        let eff = eff_of(r#"{"dir":"/w","session":"ops"}"#, &[]);
        let (s, warnings) = choose_strategy(&eff, None);
        assert_eq!(s, Strategy::Direct(None));
        assert!(warnings[0].contains("terminal preset 'default'"));
    }

    #[test]
    fn session_uses_configured_herdr_without_catalog_terminal() {
        let eff = eff_of(r#"{"dir":"/w","session":"ops"}"#, &[]);
        let (strategy, warnings) = choose_strategy(&eff, Some("herdr"));
        assert_eq!(strategy, Strategy::Direct(None));
        assert!(warnings.is_empty());
    }

    #[test]
    fn hcom_argv_puts_hcom_flags_before_tool_args() {
        let eff = eff_of(
            r#"{"dir":"/w","cli":"codex","tag":"ops","prompt":"hi","args":["--foo"]}"#,
            &["--model", "gpt-5"],
        );
        let argv = hcom_argv(&eff, Some("here"), false);
        assert_eq!(
            argv,
            vec![
                "codex",
                "--as",
                "ops_main",
                "--dir",
                "/w",
                "--terminal",
                "here",
                "--tag",
                "ops",
                "--hcom-prompt",
                "hi",
                "--go",
                "--model",
                "gpt-5",
                "--foo",
            ]
        );
    }

    #[test]
    fn hcom_argv_translates_reasoning_for_supported_clis() {
        let claude = eff_of(r#"{"cli":"claude","reasoning":"high"}"#, &[]);
        assert!(
            hcom_argv(&claude, None, false)
                .ends_with(&["--effort".to_string(), "high".to_string(),])
        );

        let agy = eff_of(r#"{"cli":"agy","reasoning":"medium"}"#, &[]);
        assert!(
            hcom_argv(&agy, None, false)
                .ends_with(&["--effort".to_string(), "medium".to_string(),])
        );

        let codex = eff_of(r#"{"cli":"codex","reasoning":"xhigh"}"#, &[]);
        assert!(hcom_argv(&codex, None, false).ends_with(&[
            "-c".to_string(),
            "model_reasoning_effort=\"xhigh\"".to_string(),
        ]));
    }

    #[test]
    fn unsupported_cli_reports_reasoning_error() {
        let eff = eff_of(r#"{"cli":"gemini","reasoning":"high"}"#, &[]);
        assert_eq!(
            eff.reasoning_error.as_deref(),
            Some(
                "reasoning is not supported for cli 'gemini'; use tools.gemini.args for a tool-specific setting"
            )
        );
    }

    #[test]
    fn skills_dir_has_targeted_migration_error() {
        let error = parse_cli(&["--skills-dir".into(), "/old".into()])
            .err()
            .expect("legacy flag rejected");
        assert!(
            error
                .to_string()
                .contains("agents/<name>/skills/<skill>/SKILL.md")
        );
    }

    #[test]
    fn start_mode_defaults_clean_and_cli_flags_override() {
        let parse = |args: &[&str]| {
            parse_cli(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
        };
        assert_eq!(parse(&[]).resume, None);
        assert_eq!(parse(&["--resume"]).resume, Some(true));
        assert_eq!(parse(&["--clean"]).resume, Some(false));
        assert_eq!(parse(&["--resume", "--clean"]).resume, Some(false));
        assert_eq!(parse(&["--clean", "--resume"]).resume, Some(true));
        // Start-mode flags are ours, not something the tool should see.
        assert!(parse(&["--resume"]).passthrough.is_empty());
        assert!(parse(&["--clean"]).passthrough.is_empty());
    }

    #[test]
    fn tool_profile_prefers_exact_key_then_alias() {
        let both = def_from(
            r#"{"tools":{"agy":{"model":"agy-model"},"antigravity":{"model":"long-model"}}}"#,
        );
        let profile =
            |def: &AgentDef, cli: &str| tool_profile(&def.tools, cli).and_then(|p| p.model);
        assert_eq!(profile(&both, "agy").as_deref(), Some("agy-model"));
        assert_eq!(profile(&both, "antigravity").as_deref(), Some("long-model"));

        let agy_only = def_from(r#"{"tools":{"agy":{"model":"agy-model"}}}"#);
        assert_eq!(
            profile(&agy_only, "antigravity").as_deref(),
            Some("agy-model")
        );
        assert_eq!(profile(&agy_only, "codex"), None);
    }

    #[test]
    fn effective_start_mode_uses_catalog_then_cli_override() {
        assert!(!eff_of(r#"{}"#, &[]).resume, "default must stay clean");
        assert!(eff_of(r#"{"resume":true}"#, &[]).resume);
        assert!(!eff_of(r#"{"resume":true}"#, &["--clean"]).resume);
        assert!(eff_of(r#"{"resume":false}"#, &["--resume"]).resume);
    }

    #[test]
    fn clean_start_excludes_resume_continue_and_dry_run() {
        let clean = |json: &str, args: &[&str]| {
            let cli = parse_cli(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
                .expect("parse cli");
            clean_start(&eff_of(json, args), &cli)
        };
        assert!(clean(r#"{}"#, &[]));
        assert!(!clean(r#"{"resume":true}"#, &[]));
        assert!(!clean(r#"{"continue":true}"#, &[]));
        assert!(!clean(r#"{}"#, &["--dry-run"]));
    }

    #[test]
    fn resume_argv_uses_r_and_go() {
        let eff = eff_of(r#"{"dir":"/w","cli":"codex","reasoning":"xhigh"}"#, &[]);
        let argv = hcom_argv(&eff, Some("here"), true);
        assert_eq!(argv[0], "r");
        assert_eq!(argv[1], "ops_main");
        assert!(argv.contains(&"--go".to_string()));
        assert!(!argv.contains(&"--as".to_string()));
        assert!(argv.ends_with(&[
            "-c".to_string(),
            "model_reasoning_effort=\"xhigh\"".to_string(),
        ]));

        let mut claude = eff_of(r#"{"dir":"/w","cli":"claude"}"#, &[]);
        claude.agent_dir = Some("/bundle".into());
        apply_bundle_access(&mut claude);
        let argv = hcom_argv(&claude, Some("here"), true);
        assert!(argv.windows(2).any(|args| args == ["--add-dir", "/bundle"]));
    }

    #[test]
    fn fresh_argv_uses_go() {
        let eff = eff_of(r#"{"dir":"/w","cli":"codex"}"#, &[]);
        let argv = hcom_argv(&eff, Some("here"), false);
        assert!(argv.contains(&"--go".to_string()));
    }

    #[test]
    fn launch_argv_requests_own_surface_for_any_terminal_preset() {
        // Startup text equal to "--go" must stay intact.
        let eff = eff_of(
            r#"{"dir":"/w","cli":"codex","prompt":"--go","system_prompt":"--go"}"#,
            &[],
        );
        let has = |argv: &[String]| argv.iter().any(|a| a == "--no-run-here");
        let value_of = |argv: &[String], flag: &str| {
            argv.iter()
                .position(|a| a == flag)
                .map(|i| argv[i + 1].clone())
        };

        for (strategy, configured, resume) in [
            (Strategy::Direct(Some("herdr".into())), None, false),
            (Strategy::Direct(None), Some("herdr"), false),
            (Strategy::Custom("myterm {script}".into()), None, false),
            (Strategy::Direct(Some("herdr".into())), None, true),
        ] {
            let argv = launch_argv(&eff, &strategy, configured, resume);
            assert!(has(&argv), "{strategy:?} {configured:?}: {argv:?}");
            assert_eq!(
                value_of(&argv, "--hcom-prompt").as_deref(),
                Some("--go"),
                "{argv:?}"
            );
            assert_eq!(
                value_of(&argv, "--hcom-system-prompt").as_deref(),
                Some("--go"),
                "{argv:?}"
            );
        }

        for (strategy, configured) in [
            (Strategy::Direct(Some("here".into())), None),
            (Strategy::Direct(None), Some("default")),
            (Strategy::Direct(None), None),
        ] {
            let argv = launch_argv(&eff, &strategy, configured, false);
            assert!(!has(&argv), "{strategy:?} {configured:?}: {argv:?}");
        }
    }

    #[test]
    fn closest_suggests_near_miss_only() {
        let names = ["ops_main".to_string(), "api_cli".to_string()];
        assert_eq!(
            closest("ops_mian", names.iter()).as_deref(),
            Some("ops_main")
        );
        assert_eq!(closest("zzzzzzzzzz", names.iter()), None);
    }

    #[test]
    fn inherit_env_copies_caller_vars_when_set() {
        let test_key = "HCOM_TEST_INHERIT_VAR_1";
        let test_key_missing = "HCOM_TEST_INHERIT_VAR_MISSING";
        let test_key_override = "HCOM_TEST_INHERIT_VAR_OVERRIDE";
        unsafe {
            std::env::set_var(test_key, "inherited_val_1");
            std::env::set_var(test_key_override, "parent_val");
        }

        let json = format!(
            r#"{{"dir":"/w","inherit_env":["{test_key}","{test_key_missing}","{test_key_override}"],"env":{{"{test_key_override}":"explicit_val"}}}}"#
        );
        let eff = eff_of(&json, &[]);

        assert_eq!(
            eff.env.get(test_key).map(String::as_str),
            Some("inherited_val_1")
        );
        assert_eq!(eff.env.get(test_key_missing), None);
        assert_eq!(
            eff.env.get(test_key_override).map(String::as_str),
            Some("explicit_val")
        );
        assert_eq!(
            eff.inherit_env,
            vec![test_key, test_key_missing, test_key_override]
        );

        unsafe {
            std::env::remove_var(test_key);
            std::env::remove_var(test_key_override);
        }
    }

    #[test]
    fn inherit_env_merges_from_defaults() {
        let mut def = AgentDef {
            inherit_env: vec!["VAR_A".to_string(), "VAR_B".to_string()],
            ..Default::default()
        };
        let over = AgentDef {
            inherit_env: vec!["VAR_B".to_string(), "VAR_C".to_string()],
            ..Default::default()
        };
        def.merge_from(&over);
        assert_eq!(def.inherit_env, vec!["VAR_A", "VAR_B", "VAR_C"]);
    }

    #[test]
    fn help_starts_with_usage() {
        let help = help_text();
        assert!(help.starts_with("Usage:"));
        assert!(help.contains("--reasoning <val>"));
        assert!(help.contains("model_reasoning_effort for Codex"));
        assert!(help.contains("not a parent agent's location"));
        assert!(help.contains("`hcom r` returns an agent to its recorded workspace and tab"));
        assert!(help.contains("No launch inherits its caller's placement."));
        assert!(help.contains("an agent without dir uses the caller's project name."));
        assert!(help.contains("HCOM_AGENT_NAME (the catalog name it started from"));
    }
}
