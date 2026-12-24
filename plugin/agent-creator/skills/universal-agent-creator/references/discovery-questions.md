# Discovery question banks (inspiration, not scripts)

Pick the 3–6 most decision-relevant questions per round. Skip anything already answered or inferable. For professions not listed, imagine their typical week: inputs they receive, systems they open, documents they produce, decisions they sign off.

## Universal (every user)
- Where does the work live? (files/folders, repo, email, spreadsheets, ERP, ticketing, chat)
- What should the agent produce? (reports, code, emails drafts, schedules, checklists) In what format?
- What may it do alone, and what must you approve first?
- How often: on demand, daily, on an event?
- What does a great result look like? Example of a past good output?
- Anything confidential it must never touch or send out?

## Software / web developer
Frontend/backend stack · database · repo host (GitHub/GitLab) · branching & PR rules · test frameworks · CI/CD · should agents design UI, implement APIs, write tests, security-review, deploy (which envs)?

## Embedded / firmware engineer
Languages · MCUs/boards (ESP32, STM32, nRF…) · RTOS / Embedded Linux (Yocto, device tree) / bare-metal · toolchain & build command (ESP-IDF, CMake, PlatformIO, make) · can agents build, flash, read serial logs? · unit/HIL tests · release packaging/signing/OTA · Git branches & PRs · Jira?

## QA / tester
Manual vs automated · frameworks (pytest, Playwright, Selenium, Cypress) · test management tool · bug tracker · what counts as release-ready · regression scope · coverage targets.

## DevOps
Cloud(s) · IaC (Terraform, CloudFormation) · containers/K8s · CI system · monitoring/alerting · which environments may agents change; production always approval-gated.

## HR manager
Job descriptions? resume screening (format: PDF/ATS export)? shortlisting criteria? interview scheduling (calendar: Outlook/Google)? interview question sets? onboarding docs? employee records — privacy rules, who can see what? email to candidates — draft only or send?

## Plant head / utility manager
Which utilities (compressors, chillers, boilers, HVAC, DG sets, transformers, water/ETP)? Where do readings come from (log sheets, Excel, SCADA/BMS/PLC exports, historian)? Daily reports — format and recipients? Preventive maintenance schedules (CMMS?)? Breakdown/RCA reports? Energy KPIs (kWh/ton, SEC, PF)? Safety/permit-to-work rules? Agents must never change setpoints — confirm advisory-only.

## Electrical / mechanical engineer
Equipment types · standards followed (IEC/IS/ASME) · calculations needed (load, cable sizing, heat load) · drawings/BOM formats · inspection checklists · maintenance logs.

## Production manager
Lines/products · OEE/downtime data source · shift reports · planning tool/ERP · quality defects data · what decisions agents may suggest vs. take.

## Finance manager
Accounting system (Tally, SAP, QuickBooks, Excel) · reports (MIS, cash flow, variance) · reconciliations · compliance (GST, audit) · approval for anything touching payments — agents never move money.

## Project manager
Tool (Jira, MS Project, Asana, Excel) · status report cadence/format · risk/issue logs · stakeholder comms — draft vs send.

## Business owner
Which functions hurt most (sales, ops, finance, hiring, support)? Systems in use · daily/weekly decisions · reports you wish you had · budget for tools.

## Sales / marketing
CRM · lead sources · proposals/quotes templates · content channels · campaign analytics · brand voice · approval before anything is posted or sent.

## Customer support
Ticket system · knowledge base · SLAs · escalation rules · tone · which replies may be auto-sent vs. drafted.

## Research analyst
Domains · trusted sources/databases · citation style · output (memo, deck, spreadsheet) · fact-check rigor.
