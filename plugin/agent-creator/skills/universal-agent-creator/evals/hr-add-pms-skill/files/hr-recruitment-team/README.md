# HR Recruitment Team: your AI hiring assistants

An AI team that helps you, the HR manager, with each monthly hiring round (about 10 hires: machine operators, quality inspectors, design engineers). It writes JDs, screens resumes, suggests a shortlist, prepares interview questions, drafts candidate emails and builds onboarding checklists.

**Your rule is built in: nothing goes to a candidate until you have seen it and pressed Send yourself.** The AI can only create *drafts*.

```
                    YOU (HR Manager): decide, approve, send
                                   |
                 Team Lead (main Claude session + hr-recruitment-lead playbook)
          plans the work, hands it out, checks every result, asks you for decisions
        /                  |                        |                         \
 resume-screener     hr-docs-writer      candidate-email-drafter     hiring-fairness-reviewer
 reads resumes,      JDs, interview      email DRAFTS only           independent check: bias,
 scores, shortlist,  kits, onboarding    (Outlook Drafts / files)    privacy, accuracy (read-only)
 tracker rows        checklists
```

A word on terms: a **subagent** is one AI specialist with its own instructions and a limited set of tools. A **skill** is a how-to guide the AI reads (templates, scoring rules). **MCP** is the connector that lets Claude reach Outlook.

## Folder layout (one folder on the HR PC, e.g. `D:\HR-AI`)
| Folder | What it is | Who changes it |
|---|---|---|
| `criteria\` | What you look for in each role, plus company details | **You** (the AI only reads it) |
| `resumes\<role>\` | Put (or sync) the PDFs here, one sub-folder per role | You / the shared folder |
| `tracker\Recruitment-Tracker.xlsx` | Your Excel tracker (replace the template with yours) | You; the AI only adds rows, after asking, and makes a backup |
| `work\` | Everything the AI produces: JDs, shortlists, interview kits, email drafts, onboarding | AI writes, you review |
| `.claude\` | The team's instructions and safety settings | Leave as is (or use `/agents`) |

## Install (one time, about 30 minutes; ask IT for help if needed)
1. Install **Claude Code** (desktop app or terminal) and **Python 3**. Then run `pip install openpyxl` (for the Excel tracker).
2. Copy this whole folder to the HR PC, e.g. `D:\HR-AI`. Open Claude Code in that folder.
3. Fill in `criteria\company-profile.md`. **Review the three criteria files.** They are sensible starting points, but they are assumptions until you edit them.
4. Replace `tracker\Recruitment-Tracker.xlsx` with your tracker, or add the template's column headers to row 1 of a sheet named `Candidates` in yours. The column order does not matter.
5. Shared resume folder: if it lives elsewhere (e.g. `\\fileserver\HR\Resumes`), type `/add-dir \\fileserver\HR\Resumes` in Claude Code. Or have IT add it under `permissions.additionalDirectories` in `.claude\settings.json`.
6. Recommended: install Anthropic's official document skills (they help with Word and Excel files). In Claude Code, type `/plugin marketplace add anthropics/skills`, then install `document-skills`.
7. Optional, Outlook drafts: needs Node.js. Run `npx @softeria/ms-365-mcp-server@0.203.1 --login` once and sign in with your work account. Your IT admin may need to approve the app for your Microsoft 365 tenant. When Claude Code asks whether to use the `ms365` server, choose **Yes**. Without this, drafts are saved as text files in `work\email-drafts\` for you to paste into Outlook.

## How to use (just type in plain English)
- "Write a JD for a CNC machine operator, 3 openings, rotational shifts."
- "Screen the resumes in resumes\quality-inspector and give me a shortlist."
- "Prepare interview questions for the 4 shortlisted QI candidates, interviews on 18 Dec at 11 am, plant conference room."
- "Draft interview invitations for them." (Then open Outlook > **Drafts**, check each one, and press Send.)
- "I've selected QI-2612-002. Draft the documents email and build an onboarding checklist."

Change the team any time: type `/agents` to see or edit the specialists, and `/permissions` to see what is allowed. To change a rule, just tell Claude ("make regret emails shorter", "add a Stores Assistant role").

Other docs: `architecture.md` (design and assumptions), `permissions.md` (who may do what), `research.md` (sources), `validation-report.md` (test results and setup still needed).
