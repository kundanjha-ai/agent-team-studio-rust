# Claude Code formats (verified against code.claude.com docs, 2026-12-10)

Docs move fast. If something here fails validation or looks off, re-check: sub-agents, agent-teams, skills, mcp, permissions pages under https://code.claude.com/docs/en/ (or ask the `claude-code-guide` agent).

## Subagents — `.claude/agents/<name>.md`

Locations (higher wins on same `name`): managed settings > `--agents` flag > project `.claude/agents/` > user `~/.claude/agents/` > plugin `agents/`.

Frontmatter (only `name`, `description` required; unknown keys silently ignored — so typos fail quietly):

| Field | Values / notes |
|---|---|
| name | kebab-case, ≤256 chars, no `:` |
| description | when to delegate; drives auto-delegation |
| tools | comma list or YAML list; omit = inherit all. Least privilege! |
| disallowedTools | removes tools from the inherited set |
| model | sonnet · opus · haiku · fable · full model ID · inherit |
| permissionMode | default · acceptEdits · auto · dontAsk · plan. Never generate `bypassPermissions`. |
| skills | list of skills preloaded into the agent's context |
| mcpServers | server names or inline defs |
| hooks | scoped lifecycle hooks |
| memory | user · project · local (persistent agent memory) |
| maxTurns | integer cap |
| effort | low · medium · high · xhigh · max |
| isolation | worktree (own git worktree) |
| background | true = always runs in background |
| color | red · blue · green · yellow · purple · orange · pink · cyan |

Nesting: subagents may spawn subagents (default depth limit 3 below main; `CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH`). Remove `Agent` from a specialist's `tools` unless it genuinely needs to delegate — keeps teams predictable.

The subagent tool is `Agent` (old name `Task` still accepted).

UI: `/agents` lets users view, create, edit tool access and delete agents without touching files.

## Teams

**Option A — Lead playbook (default, stable).** Main session = Team Lead, loaded with a `<team>-lead` skill (`assets/team-lead-skill-template.md`); specialists = subagents. Optionally make the lead itself an agent file and start with `claude --agent <team>-lead`; then `tools: Agent(agent-a, agent-b), Read, ...` restricts which specialists it may call.

**Option B — Agent Teams (experimental).** Enable with env `CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS=1` (shell, or `"env"` in settings.json). Interactive sessions only (not `-p`/SDK). Lead = main session; teammates = separate Claude instances with a shared task list (dependencies auto-unblock) and messaging between teammates. Teammates can reuse `.claude/agents` definitions — name the agent type in the spawn prompt; tools/model/body apply, `skills` does not (they load project/user skills). Limits: one team per session, no nested teams, no resume of in-process teammates, permission mode inherited from lead, token cost scales with teammate count. Hooks: TeammateIdle, TaskCreated, TaskCompleted. Use only when teammates must talk to each other / self-claim work.

## Skills — `.claude/skills/<name>/SKILL.md`

Locations: project `.claude/skills/`, personal `~/.claude/skills/`, plugin `skills/`. Reserved folder names: `synced`, `anthropic-skills`.
Frontmatter (all optional, `description` strongly recommended, combined with `when_to_use` truncated at 1,536 chars): name, description, when_to_use, argument-hint, disable-model-invocation, user-invocable, allowed-tools, disallowed-tools, model, effort, context (`fork`), agent, paths (globs that activate it), hooks, shell, metadata.

## MCP — `.mcp.json` (project root)

```json
{
  "mcpServers": {
    "github": { "type": "http", "url": "https://api.githubcopilot.com/mcp/",
                "headers": { "Authorization": "Bearer ${GITHUB_TOKEN}" } },
    "files":  { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "${CLAUDE_PROJECT_DIR:-.}"] }
  }
}
```
Types: http · sse · ws · stdio (omit `type` = stdio; a `url` without `type` is an error). Env expansion `${VAR}` / `${VAR:-default}`. Project servers need user approval on first use. CLI: `claude mcp add --transport http --scope project <name> <url>` or `claude mcp add --scope project -e KEY=${KEY} <name> -- <command> <args>`. Never write secrets inline — reference env vars and list them for the user.

For each integration document: purpose, operations used, responsible agents, auth (env vars / OAuth), restrictions. Verify MCP servers from official vendor or modelcontextprotocol sources (same checks as github-research.md).

## Permissions — `.claude/settings.json`

Order: deny → ask → allow; first match wins. Example:

```json
{
  "permissions": {
    "allow": ["Read", "Grep", "Glob", "Bash(idf.py build)", "Bash(pytest *)", "Bash(git checkout -b *)", "WebFetch(domain:docs.espressif.com)"],
    "ask":   ["Bash(git commit *)", "Bash(git push *)", "mcp__github__create_pull_request"],
    "deny":  ["Read(./.env)", "Read(./secrets/**)", "Bash(rm -rf *)", "Bash(git push --force *)", "mcp__github__merge_pull_request"]
  }
}
```
Syntax: `Bash(cmd *)` prefix wildcard; `Edit(/src/**)` project-anchored (covers Write); `Read(//abs/**)` absolute; `WebFetch(domain:x.com)`; `mcp__<server>__*` or `mcp__<server>__<tool>`; `Agent(<type>)`; `Skill(<name> *)`.

Built-in tool names: Agent, AskUserQuestion, Bash, PowerShell (Windows), Edit, Write, Read, Glob, Grep, NotebookEdit, WebFetch, WebSearch, Skill, TodoWrite, TaskCreate/TaskGet/TaskList/TaskUpdate/TaskStop, SendMessage, Monitor, LSP, EnterPlanMode, ExitPlanMode, EnterWorktree, CronCreate/CronDelete/CronList, ToolSearch. MCP tools: `mcp__<server>__<tool>`.

Settings files merge: never overwrite a user's existing settings.json/.mcp.json — read, merge keys, show the diff.

## Other platforms

- **Claude.ai / Claude Desktop chat**: no subagent files. Deliver as Projects (instructions = agent prompt, knowledge = reference docs) plus uploaded skills (zip of the skill folder). Teams → one Project per role, user is the coordinator.
- **Cowork / Claude Agent SDK**: SDK supports `agents` definitions in code (same fields: description, prompt, tools, model) and filesystem `.claude/` loading; generate a small Python/TS launcher if asked.
- **Other frameworks** (OpenAI Agents SDK, CrewAI, LangGraph, AutoGen): map role → agent, prompt → instructions, tools → functions/tools; say clearly which features (skills, permissions, MCP) are native, need adapters, or are unavailable.
