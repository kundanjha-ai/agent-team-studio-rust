"""Append screened candidates (CSV) to the Excel recruitment tracker. Append-only, backup first.
Usage: python tracker_append.py <tracker.xlsx> <rows.csv>     |     python tracker_append.py --self-check
Columns are matched by header name (row 1, case-insensitive) on sheet 'Candidates' (else the first sheet).
Existing rows are never changed; Candidate IDs already present are skipped."""
import csv, datetime, shutil, sys
from pathlib import Path
from openpyxl import load_workbook

def append(tracker, rows_csv):
    tracker, rows_csv = Path(tracker), Path(rows_csv)
    if not tracker.exists():
        return f"ERROR: tracker not found: {tracker}"
    if tracker.with_name("~$" + tracker.name).exists():
        return "ERROR: tracker is open in Excel - close it and run again (nothing changed)"
    wb = load_workbook(tracker)
    ws = wb["Candidates"] if "Candidates" in wb.sheetnames else wb.worksheets[0]
    cols = {str(c.value).strip().lower(): c.column for c in ws[1] if c.value}
    if "candidate id" not in cols:
        return f"ERROR: no 'Candidate ID' header in row 1 of sheet '{ws.title}' (nothing changed)"
    existing = {str(r[0]).strip() for r in ws.iter_rows(min_row=2, min_col=cols["candidate id"],
                                                         max_col=cols["candidate id"], values_only=True) if r[0]}
    with open(rows_csv, newline="", encoding="utf-8-sig") as f:
        rows = list(csv.DictReader(f))
    unknown = sorted({k for r in rows for k in r if k and k.strip().lower() not in cols})
    added, skipped = 0, []
    # ponytail: next empty row = max_row+1; formatted-but-empty rows at the bottom push rows lower, harmless
    for r in rows:
        cid = (r.get("Candidate ID") or "").strip()
        if not cid or cid in existing:
            skipped.append(cid or "(blank id)"); continue
        row = ws.max_row + 1
        for k, v in r.items():
            if k and k.strip().lower() in cols:
                ws.cell(row=row, column=cols[k.strip().lower()], value=int(v) if v and v.strip().isdigit() else v)
        existing.add(cid); added += 1
    if added:
        bdir = tracker.parent / "backups"; bdir.mkdir(exist_ok=True)
        backup = bdir / f"{tracker.stem}-{datetime.datetime.now():%Y%m%d-%H%M%S}{tracker.suffix}"
        shutil.copy2(tracker, backup)
        wb.save(tracker)
    msg = f"OK: added {added} row(s) to '{ws.title}'"
    if added: msg += f"; backup: {backup}"
    if skipped: msg += f"; skipped (already in tracker or no ID): {', '.join(skipped)}"
    if unknown: msg += f"; columns not in tracker, ignored: {', '.join(unknown)}"
    return msg

def demo():
    import tempfile
    from openpyxl import Workbook
    with tempfile.TemporaryDirectory() as d:
        t, c = Path(d, "T.xlsx"), Path(d, "r.csv")
        wb = Workbook(); ws = wb.active; ws.title = "Candidates"
        ws.append(["Name", "Candidate ID", "Score"]); ws.append(["Old", "MO-1", 50]); wb.save(t)
        c.write_text("Candidate ID,Name,Score,Extra\nMO-1,Dup,1,x\nMO-2,New,80,y\n", encoding="utf-8")
        out = append(t, c)
        assert out.startswith("OK: added 1") and "MO-1" in out and "Extra" in out, out
        ws = load_workbook(t)["Candidates"]
        assert [c.value for c in ws[2]] == ["Old", "MO-1", 50]          # existing row untouched
        assert [c.value for c in ws[3]] == ["New", "MO-2", 80]          # mapped by header; digits stored as numbers
        assert len(list(Path(d, "backups").iterdir())) == 1
        Path(d, "~$T.xlsx").write_text("")
        assert append(t, c).startswith("ERROR: tracker is open")
    print("self-check ok")

if __name__ == "__main__":
    if sys.argv[1:] == ["--self-check"]: demo(); sys.exit()
    if len(sys.argv) != 3: sys.exit(__doc__)
    out = append(sys.argv[1], sys.argv[2]); print(out)
    sys.exit(1 if out.startswith("ERROR") else 0)
