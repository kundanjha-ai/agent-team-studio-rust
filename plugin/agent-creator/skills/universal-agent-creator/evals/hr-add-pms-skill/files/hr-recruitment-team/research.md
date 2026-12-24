# GitHub research: sources used

Verified on **2026-12-10** with `scripts/repo_stats.py` (public GitHub API). Files were opened and read before use.

| Source | Stars (2026-12-10) | Active (last push) | License | Items used | Verdict | Notes |
|---|---|---|---|---|---|---|
| [anthropics/skills](https://github.com/anthropics/skills) | 206,481 | yes (2026-12-04) | per-skill; `pdf`, `xlsx` folders: Apache-2.0 (LICENSE.txt read) | `pdf`, `xlsx`, `docx` skills | **Reuse as-is** via the plugin (`document-skills`), not copied | Official. Optional: Claude Code reads PDFs natively, and the tracker uses our small script. They help with .docx resumes and Word/Excel output. |
| [wshobson/agents](https://github.com/wshobson/agents) | 43,397 | yes (2026-12-08) | MIT | `plugins/hr-legal-compliance/agents/hr-pro.md` | **Adapt** (ideas, with attribution) into `hr-document-formats` | Good structure: must-have vs nice-to-have, interview kit with 1-5 anchors, scorecard, 30/60/90 onboarding. Generic/US-leaning and asks clarifying questions, so it was rewritten for an Indian plant. Not installed whole. |
| [VoltAgent/awesome-claude-code-subagents](https://github.com/VoltAgent/awesome-claude-code-subagents) | 27,070 | yes (2026-11-02) | MIT | none | Reviewed, not used | `08-business-product` has no HR/recruiting agent. |
| [hesreallyhim/awesome-claude-code](https://github.com/hesreallyhim/awesome-claude-code) | 59,750 | yes | NOASSERTION | discovery only | Index | Used to look for HR skills; found none with ≥20K stars. |
| [modelcontextprotocol/servers](https://github.com/modelcontextprotocol/servers) | 92,701 | yes | NOASSERTION | none | Not needed | Claude Code reads local files itself; no filesystem server needed. |
| [Softeria/ms-365-mcp-server](https://github.com/Softeria/ms-365-mcp-server) | 1,206 | yes (2026-12-09) | MIT | Outlook draft creation (`create-draft-email`) | **Exception (<20K)**, optional | The most capable Outlook/Graph MCP found. It supports `--enabled-tools` to expose only draft creation, which fits the "never send" rule. Version pinned to 0.203.1 (npm). Not executed during this build. Review it with IT before use. |
| [microsoft/mcp](https://github.com/microsoft/mcp) | 3,927 | yes | MIT | none | Considered | Azure-focused; no simple Outlook-draft-only server. |

## Conclusion
No HR-recruiting skill on GitHub meets the 20K-star bar (expected for a non-software domain). So the team reuses Anthropic's official document skills, adapts one MIT HR agent's structure, and uses **custom** domain skills:
- `resume-screening`: rubric, shortlist format, append-only tracker script (`tracker_append.py`, with a self-check)
- `hr-document-formats`: JD, interview kit and onboarding templates for an Indian auto-parts plant
- `candidate-email-templates`: draft-only templates and tone
- `hr-recruitment-lead`: Team Lead playbook

Security read: hr-pro.md is plain prompt text with no scripts. Softeria's server runs via npx and talks to Microsoft Graph with the user's delegated sign-in. Tool exposure is restricted to drafts, and send tools are also denied in settings.
