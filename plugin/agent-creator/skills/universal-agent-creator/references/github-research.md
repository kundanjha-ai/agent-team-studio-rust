# GitHub skill research

## Seed sources (verified 2026-12-10 — re-verify with `scripts/repo_stats.py` every time)

| Repo | Stars | License | Use for |
|---|---|---|---|
| obra/superpowers | 335,628 | MIT | Engineering workflow skills: brainstorming, planning, TDD, systematic debugging, code review, subagent-driven development |
| anthropics/skills | 206,480 | per-skill (check each folder) | Official skills: docx/xlsx/pptx/pdf, skill-creator, MCP builder, brand/docs writing |
| anthropics/claude-code | 158,724 | proprietary (read-only reference) | Official plugins/agents examples, hooks, settings conventions |
| addyosmani/agent-skills | 123,844 | MIT | Software engineering skills (frontend, perf, testing, review) |
| modelcontextprotocol/servers | 92,701 | per-server | Reference MCP servers: filesystem, git, fetch, memory, etc. |
| hesreallyhim/awesome-claude-code | 59,749 | see repo | Curated index of skills, agents, hooks, MCPs — good for discovery, then verify each target |
| wshobson/agents | 43,396 | MIT | Large library of ready subagents across dev, ops, business, data |
| VoltAgent/awesome-claude-code-subagents | 27,070 | MIT | Subagent definitions by category incl. business/product roles |
| microsoft/skills | 3,328 | MIT | **Exception (<20K)**: Azure/Microsoft SDK skills — use only for Microsoft-stack users |

These are starting points. Always search for domain-specific sources too.

## Discovery

- Search: GitHub search (`https://github.com/search?q=<terms>&type=repositories&s=stars`), WebSearch, awesome-lists above. Terms: `"SKILL.md" <domain>`, `claude agents <role>`, `mcp server <system>` (e.g. jira, sap, modbus, opc-ua, gmail, postgres).
- Non-software domains (HR, plant, finance) rarely have 20K-star skill repos. Then: reuse generic skills (xlsx, docx, pdf, report writing) from high-star repos and write custom domain skills. Say so explicitly rather than stretching the star rule.

## Rate limits

Unauthenticated GitHub API = 60 requests/hour, easily hit mid-research. So: shortlist first, then verify all candidates in **one** `repo_stats.py` call (results are cached 24 h). If `GITHUB_TOKEN`/`GH_TOKEN` or a signed-in `gh` exists, the script uses it automatically. If still rate-limited, open `https://github.com/<owner>/<repo>` with WebFetch, read the star count from the page, and mark it "verified via web page, <date>". Never leave a source you actually use as "unverified".

## Per-source checklist (record results in research.md)

1. URL resolves, repo not archived.
2. Stars, last push (active ≈ pushed within 180 days), license — from `repo_stats.py`, with date.
3. README/docs read; real-world usage signs (issues, forks, dependents).
4. Open the specific skill/agent files. Note what they do and what they'd need to change.
5. Dependencies (scripts, packages, MCP servers) and platform compatibility (Claude Code vs others).
6. Security read: scripts that touch network, credentials, `curl | sh`, broad shell use, prompt text telling the agent to ignore user instructions. Reject if suspicious.
7. License: MIT/Apache/BSD → copy & adapt with attribution line at top of the copied SKILL.md (`Adapted from <url> (<license>), retrieved <date>`). No license / proprietary → reference ideas only, write original text.
8. Verdict: reuse as-is / adapt / custom.

## research.md table format

| Source | Stars (date) | Active | License | Items used | Verdict | Notes |
|---|---|---|---|---|---|---|
