# Architecture: HR Recruitment Team

## 1. Requirement summary
| # | Item | Summary |
|---|---|---|
| 1 | Profession & industry | HR manager, auto-parts manufacturing, about 300 people, Pune |
| 2 | Main objective | Cut the HR manager's time per hiring round while keeping control and fairness |
| 3 | Tasks | JDs · resume screening · shortlisting · interview questions · candidate emails · onboarding checklists |
| 4 | Responsibilities | AI drafts and recommends; HR decides and sends |
| 5 | Domain knowledge | CNC/VMC operation, metrology, IATF 16949 / PPAP / SPC / 8D, CAD and GD&T, Indian hiring norms, DPDP Act 2023 privacy |
| 6 | Tools & systems | Outlook (Microsoft 365, assumed), Excel tracker, shared resume folder (mostly PDFs) |
| 7 | Input / output formats | PDF/.docx resumes → Markdown reports, CSV + Excel rows, .txt / Outlook draft emails |
| 8 | Dependencies | JD → resumes → screen → review → HR shortlist → interview kits + invites → HR decision → regret/welcome + onboarding |
| 9 | Human approval | **Every candidate email (HR sends personally)**, every shortlist/reject/offer decision, tracker appends, criteria changes |
| 10 | Security limits | Resumes stay local; no web tools for resume readers; no protected traits in scoring; send/reply/forward blocked |
| 11 | Deliverables | Files in `work\`, tracker rows, Outlook drafts |
| 12 | Success | HR agrees with ≥8/10 shortlist calls; every score explained; zero unsent-by-HR emails; JDs/kits need only light edits; about half a day saved per week |

All assumptions are listed in `../../conversation.md` (the outputs folder). Key ones: criteria files are starting points HR must edit; tracker headers as in the template; Outlook is Microsoft 365.

## 2. Pattern chosen: Team (Lead + 4 specialists), Lead = main session with a playbook skill
Why a team and not one agent: the jobs differ in **data access**. The screener reads personal data, the drafter is the only one that touches Outlook, and the reviewer is read-only. Fairness also needs an **independent checker** who did not do the scoring. Why not more agents: JD, interview-kit and onboarding writing share the same tools and inputs, so they are merged into one writer. Shortlisting is part of screening (the same evidence). Why not experimental Agent Teams: the specialists never need to talk to each other. The Lead passes the work along, which is cheaper and more stable.

## 3. Responsibility matrix
| Responsibility | Lead | screener | docs-writer | email-drafter | fairness-reviewer | HR |
|---|---|---|---|---|---|---|
| Plan the round, assign, consolidate | **R** | | | | | A |
| Job description | C | | **R** | | C (check) | A |
| Read & score resumes, shortlist | C | **R** | | | C (check) | A (decides) |
| Tracker append (backup, ask first) | | **R** | | | | A |
| Interview kits | C | I (gaps) | **R** | | C | A |
| Candidate email drafts | C | | | **R** | C | **Sends** |
| Onboarding checklist | C | | **R** | | | A |
| Edit criteria | | | | | | **R** |
R = does it · A = approves · C = consulted/checks · I = provides input

## 4. Agents
| Agent | Tools (least privilege) | Skills | Model |
|---|---|---|---|
| resume-screener | Read, Glob, Grep, Write, Bash (only the tracker script; every run asks) | resume-screening | sonnet |
| hr-docs-writer | Read, Glob, Write, Edit | hr-document-formats | sonnet |
| candidate-email-drafter | Read, Glob, Write, mcp__ms365__create-draft-email | candidate-email-templates | sonnet |
| hiring-fairness-reviewer | Read, Glob, Grep (read-only) | resume-screening, candidate-email-templates | sonnet |
| Team Lead (main session) | session tools, governed by settings.json | hr-recruitment-lead | your default |

Full prompts: `.claude/agents/*.md`. Each prompt has role, scope, workflow, output format, quality checklist, escalation rules and security rules.

## 5. Collaboration workflow
```mermaid
flowchart LR
  HR([HR request]) --> L[Team Lead]
  L --> W1[docs-writer: JD] --> R1[reviewer] --> HR1([HR posts JD])
  HR1 --> S[screener: score + shortlist + tracker rows] --> R2[reviewer] --> HR2([HR picks shortlist])
  HR2 --> W2[docs-writer: interview kits]
  HR2 --> D1[email-drafter: invites]
  W2 --> R3[reviewer]
  D1 --> R3 --> HR3([HR reviews + SENDS])
  HR3 --> HR4([HR decides after interviews])
  HR4 --> D2[email-drafter: regret / documents / welcome]
  HR4 --> W3[docs-writer: onboarding]
  D2 --> R4[reviewer] --> HR5([HR SENDS])
```
Handoff format for every agent: Status · Deliverables (paths) · Summary · Issues/risks · Next step. Correction loop: at most 2 rounds, then the issue goes to HR.

## 6. Lead-only vs delegable
Lead-only: planning, passing context between agents, checking deliverables exist, routing to the reviewer, asking HR for decisions, the final summary. Delegable: everything in the matrix marked R for a specialist.
