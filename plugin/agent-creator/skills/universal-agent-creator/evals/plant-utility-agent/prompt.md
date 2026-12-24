---
tags: [skill-creator]
max_turns: 60
timeout_seconds: 1800
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit, Bash, WebFetch, WebSearch, Agent]
---

I'm the plant head at a pharma plant. Every morning my utility team fills Excel log sheets for 3 air compressors, 2 chillers, 2 DG sets and a boiler (hourly readings: pressure, temps, kWh, running hours, fuel). I want one AI assistant that reads yesterday's sheets, writes a one-page daily utility performance report with energy KPIs, flags abnormal readings, and keeps a preventive maintenance schedule based on running hours. Files are in D:\Utility\Logs. It should only advise — nobody wants AI touching equipment.

I won't be around to answer follow-up questions, so make sensible assumptions, write them down, treat your proposed design as approved, and go all the way to the finished files.
