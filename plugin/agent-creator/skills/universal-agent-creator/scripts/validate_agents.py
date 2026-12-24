"""Validate generated Claude Code agent configs. Usage: python validate_agents.py <root>
<root> is the folder that contains .claude/ (and optionally .mcp.json). Exit code 1 if any FAIL."""
import json, re, sys
from pathlib import Path

TOOLS = {"Agent", "Task", "AskUserQuestion", "Bash", "PowerShell", "Edit", "Write", "Read", "Glob", "Grep",
         "NotebookEdit", "WebFetch", "WebSearch", "Skill", "TodoWrite", "TaskCreate", "TaskGet", "TaskList",
         "TaskUpdate", "TaskStop", "SendMessage", "Monitor", "LSP", "EnterPlanMode", "ExitPlanMode",
         "EnterWorktree", "CronCreate", "CronDelete", "CronList", "ToolSearch", "ListMcpResourcesTool",
         "ReadMcpResourceTool"}
AGENT_KEYS = {"name", "description", "tools", "disallowedTools", "model", "permissionMode", "skills", "mcpServers",
              "hooks", "memory", "maxTurns", "effort", "isolation", "background", "color", "initialPrompt",
              "omitClaudeMd", "autoCompactWindow", "experimental"}
NAME = re.compile(r"^[a-z0-9][a-z0-9-]*$")

def frontmatter(path):
    # ponytail: flat key: value parser (lists as "a, b" or "- a"); add PyYAML if nested frontmatter is generated
    text = path.read_text(encoding="utf-8")
    if not text.startswith("---"):
        return None, text
    head, _, body = text[3:].partition("\n---")
    fm, key = {}, None
    for line in head.splitlines():
        if re.match(r"^\s+-\s+", line) and key:
            fm[key] = (fm[key] + ", " if fm[key] else "") + line.split("-", 1)[1].strip()
        elif ":" in line and not line.startswith((" ", "\t")):
            key, val = line.split(":", 1)
            key = key.strip(); fm[key] = val.strip().strip("[]")
    return fm, body

def split(v):
    return [x.strip().strip("'\"") for x in re.split(r",(?![^()]*\))", v or "") if x.strip()]

def validate(root):
    root = Path(root); res = []
    ok = lambda m: res.append(("PASS", m)); bad = lambda m: res.append(("FAIL", m)); warn = lambda m: res.append(("WARN", m))
    skills = {p.parent.name for p in (root / ".claude/skills").glob("*/SKILL.md")}
    for p in (root / ".claude/skills").glob("*/SKILL.md"):
        fm, body = frontmatter(p)
        if fm is None: bad(f"skill {p.parent.name}: no frontmatter")
        elif not fm.get("description"): bad(f"skill {p.parent.name}: missing description")
        elif len(body.splitlines()) > 500: warn(f"skill {p.parent.name}: body >500 lines")
        else: ok(f"skill {p.parent.name}")
    names = {}
    for p in sorted((root / ".claude/agents").rglob("*.md")):
        fm, body = frontmatter(p); tag = f"agent {p.name}"
        if fm is None: bad(f"{tag}: no frontmatter"); continue
        errs = []
        n = fm.get("name", "")
        if not NAME.match(n): errs.append(f"bad/missing name '{n}'")
        if n in names: errs.append(f"duplicate name with {names[n]}")
        names[n] = p.name
        if len(fm.get("description", "")) < 20: errs.append("description missing or too short to drive delegation")
        for k in fm:
            if k not in AGENT_KEYS: warn(f"{tag}: unknown key '{k}' (ignored by Claude Code)")
        for t in split(fm.get("tools")) + split(fm.get("disallowedTools")):
            base = t.split("(")[0]
            if base not in TOOLS and not base.startswith("mcp__"): errs.append(f"unknown tool '{t}'")
        for s in split(fm.get("skills")):
            if s not in skills and not Path.home().joinpath(".claude/skills", s, "SKILL.md").exists():
                errs.append(f"skill '{s}' not found")
        if fm.get("permissionMode") == "bypassPermissions": errs.append("permissionMode bypassPermissions not allowed")
        if len(body.strip()) < 200: errs.append("system prompt too short")
        if not fm.get("tools"): warn(f"{tag}: no tools list - inherits ALL tools (least privilege?)")
        (bad(f"{tag}: " + "; ".join(errs)) if errs else ok(tag))
    if not names: warn("no agents found in .claude/agents")
    ref = root / "reference-docs"
    uses_ref = any("reference-docs" in p.read_text(encoding="utf-8") for p in (root / ".claude/agents").rglob("*.md"))
    if uses_ref or ref.exists():
        idx = ref / "README.md"
        if not idx.exists():
            bad("reference-docs/README.md index missing (agents refer to reference-docs)")
        else:
            listed = {c.strip().strip("`") for line in idx.read_text(encoding="utf-8").splitlines()
                      if line.startswith("|") and (c := line.split("|")[1]) and "/" in c and "<" not in c}
            for f in sorted(listed):
                (ok if (ref / f).exists() else bad)(f"reference-docs index entry '{f}'" + ("" if (ref / f).exists() else " - file not found"))
            for p in ref.rglob("*"):
                rel = p.relative_to(ref).as_posix()
                if p.is_file() and p.name != "README.md" and rel not in listed:
                    warn(f"reference-docs/{rel} not listed in README index")
    for f in (".mcp.json", ".claude/settings.json"):
        p = root / f
        if p.exists():
            try:
                d = json.loads(p.read_text(encoding="utf-8")); ok(f"{f} valid JSON")
                if re.search(r"(sk-|ghp_|xox[bp]-|AKIA)[A-Za-z0-9]{8,}", p.read_text(encoding="utf-8")):
                    bad(f"{f}: looks like an inline secret - use ${{ENV_VAR}}")
                for name, s in d.get("mcpServers", {}).items():
                    if "url" in s and "type" not in s: bad(f"{f}: server '{name}' has url but no type")
            except json.JSONDecodeError as e:
                bad(f"{f}: invalid JSON ({e})")
    return res

def demo():
    import tempfile
    with tempfile.TemporaryDirectory() as d:
        a = Path(d, ".claude/agents"); a.mkdir(parents=True)
        a.joinpath("good.md").write_text("---\nname: good\ndescription: Reviews code for bugs when asked to review.\ntools: Read, Grep, mcp__github__get_pr\n---\n" + "x" * 250)
        a.joinpath("bad.md").write_text("---\nname: Bad_Name\ndescription: short\ntools: Read, Hack\nskills: nope\n---\nhi")
        Path(d, ".mcp.json").write_text('{"mcpServers":{"x":{"url":"http://a"}}}')
        r = {m.split(":")[0]: s for s, m in validate(d)}
        assert r["agent good.md"] == "PASS", r
        assert r["agent bad.md"] == "FAIL", r
        assert any(s == "FAIL" and "no type" in m for s, m in validate(d))
        a.joinpath("writer.md").write_text("---\nname: writer\ndescription: Writes reports using reference-docs templates.\ntools: Read, Glob, Write\n---\n" + "y" * 250)
        assert any(s == "FAIL" and "index missing" in m for s, m in validate(d))
        r = Path(d, "reference-docs/templates"); r.mkdir(parents=True)
        r.joinpath("jd.md").write_text("x"); r.joinpath("extra.md").write_text("x")
        Path(d, "reference-docs/README.md").write_text("| File | T |\n|---|---|\n| templates/jd.md | JD |\n| templates/gone.md | X |\n| templates/<file> | placeholder |\n")
        out = validate(d)
        assert ("PASS", "reference-docs index entry 'templates/jd.md'") in out, out
        assert any(s == "FAIL" and "gone.md" in m for s, m in out)
        assert any(s == "WARN" and "extra.md" in m for s, m in out)
    print("self-check ok")

if __name__ == "__main__":
    if len(sys.argv) != 2: sys.exit(__doc__)
    if sys.argv[1] == "--self-check": demo(); sys.exit()
    results = validate(sys.argv[1])
    for s, m in results: print(f"[{s}] {m}")
    sys.exit(1 if any(s == "FAIL" for s, _ in results) else 0)
