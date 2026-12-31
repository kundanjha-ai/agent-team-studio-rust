# Agent Team Studio: user guide

To install it, see the [README](../README.md).

## 1. Start the app

Double-click **Agent Team Studio (Rust)** on your desktop, or `start.bat` in the app folder. The Agent Team Studio window opens.
Closing the window closes the app.

**Linux and Mac:** run `bash start.sh`. The app opens in your browser at http://127.0.0.1:8090. Press Ctrl+C in the terminal to stop it.
For a desktop window instead: `bash setup.sh --window` and `bash start.sh --window`.

If the window doesn't appear, run `start.bat --browser` from PowerShell and open http://127.0.0.1:8090 in your browser.

## 2. Create your first AI team

**The quick way:** click **New team**, choose **Use a ready-made team** and press **Look at this team** on a card. There are teams for software (web, mobile,
Flutter, React, Angular, backend, firmware, QA, DevOps, data, AI, security, design, requirements) and for business (HR, plant, sales, support, finance,
research, marketing).

- The page shows the whole team before anything is created: what it solves, what you give and get, every agent with its tools, skills and model, how they work
  together, what it may do without asking, and what the reviewer checks.
- You can change it there: who is in it, each AI model, extra instructions, and if you approve every task yourself. The lead, the reviewer and the reviewer's
  read-only rights always stay. So do the rules against pushing, merging and reading `.env` files.
- **Create team** makes it in seconds and uses no tokens. Its **Tests** tab already has one sample job: press **Run tests** to see how well the team does it
  (this uses tokens).
- Start small. Each extra teammate who takes part in a job adds about two AI runs: the work and its review.

**A team designed for you:**

1. Click **New team** in the left menu. **Create a new team** is already chosen.
   No idea what to ask for? **Suggest a team** reads your Studio work, Claude Code messages and memory, and proposes teams.
2. **Step 1, the folder:** type a short name, for example `HR_Team`.
   The team is created in `data/teams` (older installs: `teams`).
3. **Step 2, how:** first choose the **Team size**. More teammates use more tokens on every task, so start small:
   - **Solo:** one worker. Good for reports, emails and small fixes.
   - **Small** (already chosen): one worker and one reviewer. Right for most daily work.
   - **Full:** 3 to 5 specialists, for big jobs that need different skills.

   Then choose one of three ways:
   - **Describe it:** write in your own words what the team should do and what it must never do without you.
   - **Templates:** pick a starting point (Firmware, QA, HR, Plant, Sales, Support, Finance and more), edit the text if you like.
   - **Guided:** the Agent Creator asks you questions in a chat, like a short interview.
4. **Review the design:** you see the proposed members, their models and tools, and what must ask you first.
   - Change anything directly, or type a change in the chat box and it redesigns.
   - Too many members? Press **Make it smaller**: it merges roles that overlap and shows you the new design.
   - Each member has a **Skills** line with suggestions. Remove any, or press **Add skill** to choose from your library, a GitHub link
     or a skill folder on this PC.
5. Press **Build this team**. It takes a few minutes. A card under **New team** shows its progress on every page;
   click it to look in, or to open the team when it is ready.

The design suggests useful skills for each role. For example, developers get test-first skills and writers get PDF skills.
Online skills only come from GitHub projects with 20,000+ stars (you can change the number in Studio settings). Under each skill, **Team** (tab) shows where it came from.
Before any skill is added, the app scans it with NVIDIA SkillSpector. A risk score over 50 or a CRITICAL finding means
it is not installed, and the app tells you why. Skills the Agent Creator writes are scanned too.

## Work on more than one source code

Some products have more than one code, for example a device with a main board and a sensor board. A task, a project
or a solo task can use up to 5 source folders:

1. Choose the first folder, then press **Add source**. For each source, write what it is: which board, what it does, and how it talks to the others.
2. Tick **Read only** for a code that only helps to understand. File edits there are blocked. **Same as last time** fills in the sources of your last request.
3. For work on both boards, use **New project**. The lead finds what the boards exchange, writes it in the plan, and makes one task per source.
   Each agent can edit files only in its own source, but it sees the new changes in the others.
4. Each Git project gets its own copy and branch, starting from the branch your folder is on. The task page shows the changes of each source.
5. Test both boards together, then press **Merge all**. All sources are checked first: if one can't be merged, none is. Nothing is pushed.

- A source that is not a Git project has no copy: files change in your folder itself.
- More sources use more tokens. If the change is only in one code, choose only that one.
- AI can't prove that real boards work together. Test on the hardware, and also one board with new firmware and the other with old firmware,
  because an update can stop half-way.
- In a solo task a new source starts as read only, because nobody else checks the result. Untick it if the agent should change it too.
- Tasks made by a schedule or from Jira use one source.

## My tasks: what you asked for, and your own list

A team's **Workspace** opens on **My tasks**. **All team tasks** beside it is the board with every task.

- **I gave to the team:** your requests, with the tasks the lead made folded inside. Each one shows how far it is, what happens now, and when it was
  given, started, last changed and finished. It stays there until you press **Checked, close it**. In a team where you give the final approval, closing also
  approves it. Closed requests are at the end of the list; if work on one starts again, it comes back by itself.
- **Only for me:** things you do yourself. Agents never see them and they use no tokens. Tick one when it is done, or use its menu to edit it, set a
  due date, or **Give to the team**.
- To add one, write it in the box: **Keep for me** (or Enter) puts it in your own list, **Give to the team** lets the lead plan it. **New task** has all options.
- **Times** are saved by themselves. A task's page has all of them under **When it happened**. For tasks from before this version only the time they
  were added is known, so the finished ones are shown as closed.

## Solo tasks: small jobs without a team

- Press **Solo task** on Home, or open **Solo tasks** in the left menu. Write what should be done, add details or a folder if needed, and press **Start**.
- One agent does it alone, usually in one AI run. It has no lead, no teammates and no reviewer, and it never asks for a team. You check the result and
  press **Approve**, or reply to have it changed.
- It still asks you before risky steps, and it counts towards the daily token limit. In a Git project it works in a separate copy until you merge.
- **Skills (optional):** choose up to 3 skills from your Skill library for this task only. Only skills that passed the safety scan are listed, and they are
  checked again when the task starts. Each one uses more tokens, so leave it empty for simple jobs.
- Use a team for bigger work, or when a mistake would be costly. If a solo task turns out too big, give the work to a team yourself.

## 3. Work with your team

On the team screen:

- **Messages (left).** Use the **Group chat** with the whole team, or a direct chat with one agent.
  Choose a mode under the message box:
  - **Ask:** the agent just answers. It doesn't change anything.
  - **Do:** the agent does the work now, as a task.
  - **Delegate:** the Team Lead splits your request into tasks for the team.

  Start with a name (`Hi Leo, …`) or type `@name` anywhere to choose who replies.
- **Switch "Running" on** at the top, so agents start working on tasks.
- **Task board (middle):** To do → In progress → Review → Needs you → Done → Approved.
- **Needs you:** anything waiting for you appears at the top, on Home and on the **Needs you** page in the side menu. This could be a permission an agent
  asks for, a question, or a decision. Click it, read it, then allow it or reply.
- **Tasks:** press **+ Task** (or **Add task** in To do) to create one: subject, assignee (or Unassigned),
  priority, due date, description, "done when", labels, Jira key, and which tasks it waits for.
  Each card's **⋮** menu lets you edit it, move it to any column, or cancel it.
  Above the board: search (`#12` or any text), filter by owner or priority, sort (newest, priority, due date),
  and switch between **Board** and **List** views. Agents start the highest-priority, soonest-due tasks first;
  a task left on **Anyone** is claimed by a free teammate whose role fits it best (the reviewer doesn't claim).
- **Jira:** open the **Jira tickets** tab (or the **Jira** button). Connect once with **your own** account: your Jira
  address, email and an API token from id.atlassian.com → Security → API tokens. It lists your open tickets
  (or any JQL), with counts, search and the full description. Tick tickets, choose who gets them and the source
  code folder, then press **Add as tasks**.
  On a Jira task's page you can **post a comment** (optionally with the agent's report) or **move the issue** to another status.
  Nothing is sent to Jira unless you press those buttons. The token is kept in your system's credential store
  (Windows Credential Manager, or the Keychain on a Mac), never in the app folder, so it is never shared along with the app.
  Environment variables `JIRA_URL`, `JIRA_EMAIL` and `JIRA_API_TOKEN` also work.
- **Projects and planning:** press **New project** and describe what to build. The lead plans it like a senior
  engineer: acceptance criteria, risks, test cases, then tasks and subtasks assigned to teammates (code → test,
  one person per folder at a time). A **New task** is planned by the lead too (default "Lead plans and assigns it"):
  it gives it to one teammate or splits it. If a request is too vague, the lead asks you first and plans after
  your answer. A task with subtasks finishes when they do; then the lead checks everything together.
- **Plan approval:** nothing starts until you approve the lead's plan. The task shows the tasks it would make, who does
  each and in which order: **Approve**, **Request changes** (write what should change; up to 3 times) or **Reject**.
  Typing "ok" in the reply box approves; anything else is sent back as a change. Teams with auto-approval skip this.
- **Where tokens go:** the team's Usage window splits tokens by phase (planning, work, review, sign-off, chat…), by model and by agent, lists the costliest requests, and shows cached reads apart (cheap, never counted in budgets). Home has a pipeline strip (To do → Planning → Plan review → Working → Review → Needs you → Done) with how many agents are busy, and a request page shows what is happening now and what it has cost so far. Runs from before this version have no phase or model.
- **Run review and lessons:** a finished request can get a short review (what went well, problems) from the cheapest model, with up to 3 suggested rules. Apply writes a rule under "Lessons learned" in the agent's file (or the team's CLAUDE.md) and keeps the old file, so Undo puts it back; Mark done and Dismiss change nothing. Press Review this run on a finished request, or turn on "Review every finished request" in team Settings (off by default; about one small call per request). All lessons are on the Team tab → Lessons.
- **Schedules** (sidebar): repeat a request for a team's lead, or the team's tests, on chosen days between a start and a stop time. At the start time a paused team is started and the request made; at the stop time the team is paused again (only if the schedule started it) or the tests are stopped. Each has Run now / Stop now, Pause and a weekly token estimate, plus Pause all. They run only while the Studio is open; a time missed while it was closed runs once. A new run is skipped while the last one is unfinished or the team is over budget.
  The list is a table (schedule, when, next run, last run, actions, on/off) with filter chips (All · Running · Active · Paused). Every start, skip, stop and failure is kept: the Last run column counts the last 7 days and Recent runs opens the history.
  The **Job catalog** tab has 8 ready-made jobs (Jira bugs, team tests, nightly build, code review, test gaps, release notes, security check, stale branches): Add schedule opens the form filled in, to change before saving.
  **Options** per schedule (form step 3, task schedules): the lead's plan (team setting, approve automatically, or always ask you), the lead's model for planning, a token limit per run (the request and its tasks are paused when they pass it), and wait for budget (if a budget is reached at the start time, it starts once there is budget again, until the stop time). Set options show as chips in the table.
- **Stopping work**: **Pause** on a task (its page or card menu) stops its agent now, with the tasks made from it, and keeps them in To do as paused until you press **Resume** (the agent starts the task again; commits already made stay). **Stop all now** on the team page pauses the team and every working task at once; Pause team only stops new work from starting. **Cancel task** asks first.
- **Activity** (team tab): each agent's state right now (working or idle), what it is doing with a link to the task, the last thing it did, time in the run, live tokens, model and a context-fill bar (grey under 60%, amber under 85%, red above). Idle agents show their last task. Updates every 3 s and uses no tokens.
- **Parallel review** (team Settings, off by default): each finished task is reviewed by the reviewer, a tester and a security check at the same time (a teammate named for it, else the reviewer agent with that brief; the security check can only read). All must approve; any change asked sends it back. About 2-3x the review tokens.
- **Team tabs:** Workspace · Tasks · Pipeline (Lanes, Map) · Activity (with Usage & cost) · Jira tickets · Tests · Team (members, skills, security, Meetings) · Settings. Task chips look the same everywhere: one badge (working Nm, in review, needs you, paused, approved).
- **Looks stuck:** a task that has shown no activity (no log line, no token use) for 20 minutes gets a warning on
  Home, its team page and the task, with **Restart** (stops the agent and starts the task again; commits on its branch
  stay). A long build or flash prints nothing until it ends, so check the last step before restarting.
- **A branch per request:** when the source code folder is a Git project, the team never edits your folder. Each request
  gets its own copy next to it (`<project>.studio\<id>`) on branch `studio/task-<id>`, made from your last commit, and
  every agent run is saved there as a commit (CMake/ESP-IDF build output is left out). The request shows **Code changes**: the
  commits, the changed files and the full diff, with **Merge into <branch>** (in your folder, needs it clean and on that
  branch; never pushes), **Push branch** (for a pull request on GitHub or AWS CodeCommit) and **Discard**. Each asks first.
  Merge refuses while files in the copy are in no commit, because removing the copy would lose them.
  Push asks for the branch name on the server: type (feature, bugfix, hotfix) and a name made from the Jira issue
  if the task has one by then (`feature/APP-123-export-report`; a Jira Bug suggests bugfix), else from the title.
  The name must be new on the server and not main/master; after the first push it stays the same.
- **More teammates, only with your OK:** if the team is too small, the lead can ask to add someone (a copy of an
  existing role, e.g. a second developer). It appears in **Needs you** as "Add teammate?". Press **Add** or
  **Decline** (then the existing teammate does that work).
- **Teammates talk to each other:** every agent sees who is on the team and the team's open tasks. When an agent
  needs something from a teammate, it asks them; the app gives the teammate a task, and the first agent continues
  once the answer is back. You can follow these exchanges in the team's **Group chat**.
- **Give your agents names:** click an agent (or open the Team tab) and type a name, e.g. *Asha*. The
  designation (fw-developer) stays the same; you can write @Asha in chat, and teammates use the name too.
- **Auto-approval (team Settings):** switch it on and the lead approves in your place: answers questions, allows
  permissions the task needs, decides on extra teammates and gives the final OK. Never auto-allowed: deleting files,
  git push/force, anything with passwords or tokens, sudo/system changes, and trusting a folder. After 3 lead
  decisions on one task, it comes back to you.
- **Studio assistant** (top right of Home): one chat for the whole app. Ask "how are my teams doing?" or tell it to create a
  team, add or rename teammates, give a task or project, start/pause a team, switch auto-approval, or answer a
  waiting item. It can't delete anything or trust folders. Before it creates a team, answers for you, allows a
  permission or turns auto-approval on, it shows exactly what it will do and waits for **Do it**.
- **Chat window:** drag the bar on its right edge to resize it. The float button turns it into a movable window
  (drag its top bar, resize from its corner); the open-in-new button opens it in its own browser window.
- **Pipeline** (team tab): stage counts, what each teammate is doing now and next, and live
  activity.
- **Change the Studio with AI:** in the Studio assistant, ask for a feature or UI change ("add a button that…").
  It shows a plan; press **Apply change**. The app backs up its code to `data/backups`, makes the change, runs the
  self-test, and puts everything back automatically if it fails. **Undo last Studio change** restores the backup.
  Restart the Studio to see a change. Your data (studio.db, teams) is never touched.
- **Run several tasks together:** on the board or the Tasks tab, tick waiting tasks (Ctrl+click adds one, Shift+click takes all
  in between), then **Assign to** or **Run together**. Only those tasks run, even if the team is paused. **Check overlap first**
  finds tasks that share work and does them in one run; you see the groups before anything starts.
- **Home:** what waits for you comes first, then **Working now** (every agent's current step, time and tokens), all work by stage, and your teams by group.
- **Search:** type in the search box above a list to see only what has your words: ready-made teams (also by teammate, e.g. "tester"), Studio settings,
  your teams on Home and **All teams**, and schedules with the job catalog.
- **Themes:** Aurora (dark), Ocean, Honey and Canvas, in **Studio settings**. The Studio remembers your choice. On Windows 11 the title bar has the theme's colour too. In every theme amber means it waits for you,
  green means done or running, and each team keeps its own colour.
- **Live tokens:** the sidebar, the cards, the Tasks tab and the task page count up while agents work. The count is exact at the end
  of every Claude message and an estimate in between. Cached text that Claude reads again is not counted.
- **Skill library** (in the sidebar): skills already downloaded and security-checked on this PC, each with its shield and score.
  Add more with a GitHub link (for a whole repo you tick the skills you want), a search, Claude, a folder on this PC, or from one of your teams, then press **Add to team** and tick the teammates.
  Failed skills stay visible in red, but can't be added. **Trending on GitHub** lists popular projects with skills; press
  **Choose skills** and tick the ones you want.
- **Team tab:** click a teammate on the left to change its name, model, skills and tools on the right; changes save
  by themselves. One teammate can have several skills. The security check is one line at the top: click it for the details.
  **Add skill** lets you paste a GitHub link, search GitHub, have Claude create one (with any web page as reference), or
  take one from the library. The ⇄ beside a skill changes it the same way. The old skill goes to the **Skill bin**, where
  **Restore** gives it back to the same agents.
  **Check skills** scans the skills the team already has and shows each one's risk score (0 is safest) and findings.
  It uses no Claude tokens and changes nothing.
  The **shield beside each agent** (team screen and here) shows the same for that agent. On Home, the shields on a team
  and on a group show the highest risk score and what is required. Open a skill to
  change it, or press **Keep it** if it failed and you accept that. A new skill is scanned first and you can read it; the
  team only changes when you press **Replace**.
- **Health check** (Team tab, at the top): looks at the team's files and shows what is unsafe, costly or weak, and what to do about it. For example:
  nobody checks the work, two teammates do the same job, or agents may run any command. It is free and changes nothing.
- **Settings:** the lead's model (Sonnet is a good balance), who gives final approval, and a token budget.
- **Tests** (team tab): prove the team does its job before you trust it. Write what good work means, the critical mistakes and
  a pass mark, then add 5 to 10 real past jobs with the right result (or press **Save as test** on a finished task).
  **Run tests** shows the rough cost first, then marks every answer and gives a score. One critical mistake fails the run.
  During tests agents can only read files. If you change an agent, a skill or a test, it asks you to run them again.
  Turning on auto-approval without passed tests shows a warning.
- **Meetings:** stand-up, kickoff, review or retro. The agents talk, the lead writes minutes, and the action items become tasks.

**Tasks tab: what you asked for and how far it is.** Every task or project you give the team is one row, with its overall state (Lead is planning, In progress, Needs you, Done, Not started), a progress bar over all the tasks the lead made from it, and a one-line result. Click a row to see its details and subtasks. Pick Today, This week, Last 30 days or All, then use **Export report** to copy a ready-made message for Teams or to download it as .md or .csv.

## 4. Good to know

- **Safety:** agents ask you before risky actions. Nothing is sent, merged or deleted without your OK.
  You can always click **Cancel task**.
- **Permissions:** you allow one exact command, file or website, for one task. Tools of connected apps can only be allowed
  as a whole; the task says so, and auto-approval never allows those.
- **Replies:** a reply closes a task only when it says nothing else ("done", "skip"). Anything longer goes to the agent.
- **Cancelled tasks:** a task that waited for a cancelled one asks you whether to go on without it.
- **Closing the Studio** stops all agents (it asks first when some are working). Their tasks start again the next time.
- **Usage:** the app uses your Claude account's usage allowance. Approximate costs:
  - building a team: about 100–200K tokens
  - a chat question: about 5–20K tokens
  - a GitHub skill search: about 30–50K tokens

  To save usage, set the lead's model to Sonnet, and use Haiku for simple agents.
- **Other AIs:** **Settings → AI accounts** adds Codex, Google Antigravity and others, and each team can use its own.
  Only Claude asks you for permission. Antigravity changes files in the team's work folders, runs commands only in its own
  sandbox, and skips what it isn't allowed to do. Its plan mode is an instruction, not a lock. Gemini CLI needs a paid API
  key or a company licence: Google ended it for personal accounts in June 2026.
- **At most 2 agents work at the same time**, to stay within usage limits.
- **Teams already made elsewhere** (any folder with a `.claude\agents` folder) can be added with
  **New team → Import an existing team**.
- **Code from Git:** next to a source code folder box, press **Clone from Git link** to copy a project to this PC. GitHub and
  AWS CodeCommit links both work, also the address of the project's AWS page. AWS asks for CodeCommit **Git credentials**
  (IAM → your user → Security credentials), not the console password. It uses the
  sign-in Git already has (never put a password in the link) and sends nothing back. Under the box you then see the project's
  branches and last commit: pick another branch to switch, and press **Get latest** for everyone's new commits. Switching is
  refused while files are not committed or a task is working in that folder.
- **Your data is saved on your PC.** Tasks and chats are saved in `data/studio.db`, which is created on first start.
- **Backup:** Studio settings → **Back up now** saves the database and each team's agents, skills and rules in `data/backups/studio-<date>`. The documents
  your teams made are not in it. To go back: close the Studio, copy `studio.db` from the backup into `data`, and copy the files of a team from
  `teams` into that team's folder.
- **Pictures:** paste one with Ctrl+V or press **Add image** in chats, replies, and task, project and team descriptions (PNG, JPG, GIF, WebP, up to 20 MB). They are kept in `data/uploads`, which Git ignores.

## Troubleshooting

| Problem | Fix |
|---|---|
| `setup.bat` says this PC has no winget | Install the program from the link it shows, then run `setup.bat` again |
| Linux and Mac: the skill scanner was not installed | Check the internet connection, then run `bash setup.sh` again |
| Linux: the browser doesn't open by itself | Open http://127.0.0.1:8090 yourself |
| The address is not 8090 | Another program (such as the Python Studio) has that port, so the app took the next free one. `data/studio.log` shows the address |
| `setup.bat` says you are not signed in to Claude | Run it again and finish the sign-in in the browser |
| A task says "Asked for permission" | Click it and read exactly what it wants. Press **Allow and retry** only if you agree |
| Nothing happens on the board | Press **Start team** at the top of the team screen |
| A task says Claude Code "doesn't trust this folder" | Open it and press **Trust this folder and retry**. This is the same as accepting Claude Code's trust dialog. When you build a team, the **Trust this folder** box does this for you |
| The creator says it can't write to `.claude` or asks you to copy files | Not needed any more: press **Build this team**. The app installs the files into `.claude/` itself and checks them |
| A skill "was not installed: risk score…" | It failed the security check. This can be a false alarm: Anthropic's own `docx` and `pptx` skills score over 50 because their scripts delete old output files and start other programs |
| GitHub skill search finds nothing | Check your internet. Or choose a lower number of stars in Studio settings |
