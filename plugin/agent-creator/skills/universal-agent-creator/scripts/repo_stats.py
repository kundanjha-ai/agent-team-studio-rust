"""Verify GitHub repos: stars, last push, license, archived. Usage: python repo_stats.py owner/repo [owner/repo ...]
Auth (raises the limit from 60 to 5,000 requests/hour): GITHUB_TOKEN or GH_TOKEN env var, else `gh auth token` if gh is installed.
Results are cached for 24 h in the temp folder, so re-checking the same repos costs nothing."""
import datetime, json, os, shutil, subprocess, sys, tempfile, time, urllib.error, urllib.request
from pathlib import Path

CACHE = Path(tempfile.gettempdir()) / "repo_stats_cache.json"
DAY = 86400

def token():
    t = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if not t and shutil.which("gh"):
        r = subprocess.run(["gh", "auth", "token"], capture_output=True, text=True)
        t = r.stdout.strip() if r.returncode == 0 else None
    return t

def fetch(repo, tok):
    req = urllib.request.Request(f"https://api.github.com/repos/{repo}", headers={"User-Agent": "repo-stats"})
    if tok:
        req.add_header("Authorization", f"Bearer {tok}")
    try:
        return json.load(urllib.request.urlopen(req, timeout=20))
    except urllib.error.HTTPError as e:
        if e.code in (403, 429) and e.headers.get("X-RateLimit-Remaining") == "0":
            reset = datetime.datetime.fromtimestamp(int(e.headers.get("X-RateLimit-Reset", 0))).strftime("%H:%M")
            raise RuntimeError(f"rate limited until {reset}; set GITHUB_TOKEN, or read the star count from https://github.com/{repo} with WebFetch and mark it 'verified via web page'")
        raise RuntimeError(f"HTTP {e.code}")

def summarize(d):
    pushed = datetime.datetime.fromisoformat(d["pushed_at"].replace("Z", "+00:00"))
    age = (datetime.datetime.now(datetime.timezone.utc) - pushed).days
    return {"repo": d["full_name"], "stars": d["stargazers_count"], "last_push": d["pushed_at"][:10],
            "license": (d.get("license") or {}).get("spdx_id") or "none", "archived": d["archived"],
            "meets_20k": d["stargazers_count"] >= 20000, "active": age <= 180 and not d["archived"]}

def stats(repos):
    try:
        cache = json.loads(CACHE.read_text())
    except (OSError, ValueError):
        cache = {}
    tok, out = None, []
    for r in repos:
        hit = cache.get(r.lower())
        if hit and time.time() - hit["at"] < DAY:
            out.append(hit["s"]); continue
        tok = tok if tok is not None else (token() or "")
        try:
            s = summarize(fetch(r, tok))
            cache[r.lower()] = {"at": time.time(), "s": s}; out.append(s)
        except Exception as e:
            out.append({"repo": r, "error": str(e)})
    CACHE.write_text(json.dumps(cache))
    return out

if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    print(f"verified: {datetime.date.today()}")
    print("repo\tstars\tlast_push\tlicense\tarchived\t>=20k\tactive")
    for s in stats(sys.argv[1:]):
        print(f"{s['repo']}\tERROR: {s['error']}" if "error" in s else
              "\t".join(str(s[k]) for k in ("repo", "stars", "last_push", "license", "archived", "meets_20k", "active")))
