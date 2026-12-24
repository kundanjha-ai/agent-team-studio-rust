---
name: hr-document-formats
description: Templates and rules for job descriptions, structured interview kits (questions plus a 1-to-5 scoring guide) and onboarding checklists for an Indian auto-parts manufacturing plant (machine operators, quality inspectors, design engineers). Use when writing or reviewing a JD, interview questions or an onboarding checklist.
---

<!-- Adapted from https://github.com/wshobson/agents/blob/main/plugins/hr-legal-compliance/agents/hr-pro.md (MIT), retrieved 2026-12-10. Ideas reused: must-have vs nice-to-have split, structured interview kit with 1-5 anchors, scorecard, 30/60/90 onboarding, inclusive language. Text rewritten for an Indian manufacturing plant. -->

# HR document formats

General rules for every document. Readers include shop-floor staff, so use short sentences and plain words. Every fact you were not given becomes `[HR TO FILL]`. Requirements come only from `criteria\<role>.md`. Not legal advice: statutory points (Factories Act, Standing Orders, ESIC/PF, DPDP Act 2023) are marked "HR/legal to confirm".

## 1. Job description: `work\jds\<role>-<date>.md`
```
# <Job title>, <Department>, <Plant location>
**About us**: 2 lines from criteria\company-profile.md
**Role in one line**: what this person makes, checks or designs, and why it matters to the customer
**What you will do**: 5-7 bullets, verbs first, real tasks (e.g. "Set up and run CNC turning centres (Fanuc/Siemens) to the control plan")
**Must have**: the must-have gates from the criteria file, in plain words
**Good to have**: nice-to-haves
**Shift & location**: [HR TO FILL] (general / rotational shifts, plant address)
**Salary**: [HR TO FILL] (omit the line if HR prefers)
**Safety**: we provide PPE and training; you follow safety rules, LOTO and machine guarding
**How to apply**: [HR TO FILL]
We hire on skills and merit. We welcome applicants of every gender, background and ability.
```
Avoid: age limits, "male/female only", "young", "native speaker", "smart-looking", "from <community/region>".

## 2. Interview kit: `work\interview-kits\<role>-<date>[-<candidate-id>].md`
- 8 to 12 questions: about 40% technical or practical, 40% behavioural/situational ("Tell me about a time…", "What would you do if…"), and 20% safety and quality mindset.
- For each question: **what it checks**, plus a **1-to-5 guide** with anchors for 1, 3 and 5. A 3 means "meets the job requirement".
- Shop-floor roles: include one **practical test**. Operators: read a simple drawing and measure a part with a vernier/micrometer. Inspectors: measure a sample and fill a checksheet or decide on a nonconforming part.
- Candidate-specific kits: add 2 or 3 questions that probe the "Gaps / ask in interview" from the shortlist.
- End with a **scorecard** table (question · score 1-5 · note) and a **debrief checklist**: each interviewer scores alone before the discussion; decide on evidence, not "gut feel".
- Never ask about: marriage, pregnancy or family plans, religion, caste, native place, age, health history, salary history used to cap an offer. It is fine to ask "Can you work rotational shifts?" and "Can you safely perform tasks X/Y, with or without support?"

Example anchor (CNC operator: "Your part's OD is 0.05 mm over tolerance mid-batch. What do you do?"):
1 = keeps running · 3 = stops, informs the supervisor, segregates suspect parts · 5 = also checks tool wear/offset, re-verifies the last good part, and records it on the checksheet/red-tag.

## 3. Onboarding checklist: `work\onboarding\<role>-<date>[-<name>].md`
Columns: ☐ · task · owner (HR / supervisor / IT / safety / admin) · due · note.
- **Before day 1**: offer acceptance recorded, joining documents list (ID and address proof, education certificates, bank details for payroll, photo), PF/ESIC enrolment [HR/legal to confirm], uniform/PPE sizes, locker, canteen card, shift roster, IT login (engineers).
- **Day 1**: welcome, plant tour, **safety induction** (PPE, emergency exits, fire points, first aid, LOTO, near-miss reporting), HR policies, introduction to the buddy.
- **Week 1**: machine/station training with sign-off, quality basics (5S, control plan, checksheets, red-tag/NC handling; for inspectors IATF 16949 awareness, SPC and instrument calibration status), and for engineers CAD/PLM access, the drawing standards, and an introduction to the customer PPAP/APQP process.
- **Day 30**: supervisor check-in, skill-matrix update, feedback from the new joiner.
- **Day 60/90**: independent operation sign-off / first project review, end of probation reminder [HR TO FILL: probation period].
