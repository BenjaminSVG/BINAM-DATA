"""Expressions for the M oracle: evaluated by the real engine (m_probe.ps1).

  uv run python oracle/m_cases.py            oracle/m/*.txt (one expression per line)   -> corpus/eval/m_cases.json
  uv run python oracle/m_cases.py tipos       oracle/m/14_inferencia_tipos.txt only -> corpus/eval/m_tipos.json
  uv run python oracle/m_cases.py examples   private/m_examples.json (the engine's own documentation examples) -> corpus/eval/m_examples.json
Needs Power BI Desktop installed; neither output is versioned.
"""
import json, pathlib, subprocess, sys, tempfile

root = pathlib.Path(__file__).resolve().parent.parent
CONN = len(sys.argv) > 1 and sys.argv[1] in ("conn", "formats", "odbc")
ODBC_PATHS = []
if len(sys.argv) > 1 and sys.argv[1] == "odbc":
    # oracle/m_odbc.txt: "#ODBC <normalised path>" lines register an implicit credential for that source; the rest are expressions (only read-only statements: the engine runs anything)
    lines = (root / "oracle" / "m_odbc.txt").read_text(encoding="utf-8").splitlines()
    ODBC_PATHS = [l[6:].strip() for l in lines if l.startswith("#ODBC ")]
    exprs = [l.strip() for l in lines if l.strip() and not l.startswith("#")]
    out = root / "corpus" / "eval" / "m_odbc.json"
elif len(sys.argv) > 1 and sys.argv[1] == "cov":
    # coverage batch (notes/06): oracle/m_cov.txt -> corpus/eval/m_cov.json
    exprs = [l.strip() for l in (root / "oracle" / "m_cov.txt").read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")]
    out = root / "corpus" / "eval" / "m_cov.json"
elif len(sys.argv) > 1 and sys.argv[1] == "formats":
    exprs = [l.strip() for l in (root / "oracle" / "m_formats.txt").read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")]
    out = root / "corpus" / "eval" / "m_formats.json"
elif CONN and sys.argv[1] == "conn":
    exprs = [l.strip() for l in (root / "oracle" / "m_conn.txt").read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")]
    out = root / "corpus" / "eval" / "m_conn.json"
elif len(sys.argv) > 1 and sys.argv[1] == "tipos":
    # only oracle/m/14_inferencia_tipos.txt -> corpus/eval/m_tipos.json (text -> type conversions per culture; notes/13-inferencia-tipos.md)
    exprs = [l.strip() for l in (root / "oracle" / "m" / "14_inferencia_tipos.txt").read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")]
    out = root / "corpus" / "eval" / "m_tipos.json"
elif len(sys.argv) > 1 and sys.argv[1] == "examples":
    ex = json.loads((root / "private" / "m_examples.json").read_text(encoding="utf-8"))
    # skip functions that touch the network, the clock, randomness, files, actions or external sources
    bad = ("Web.", "Odbc.", "Sql.", "File.", "Folder.", "Excel.", "Action.", "Random", "Now", "Guid", "Cube.", "AzureStorage", "SharePoint", "Pdf.", "Html.", "Xml.", "OData", "Parquet", "Cdm", "Salesforce", "Diagnostics.", "Value.Native", "Table.View", "Embedded.")
    exprs = []
    for n, c, _ in ex:
        if any(b in n or b in c for b in bad):
            continue
        exprs.append(" ".join(c.split()))
    out = root / "corpus" / "eval" / "m_examples.json"
else:
    exprs = []
    for f in sorted((root / "oracle" / "m").glob("*.txt")):
        exprs += [l.strip() for l in f.read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")]
    out = root / "corpus" / "eval" / "m_cases.json"
exprs = list(dict.fromkeys(exprs))
out.parent.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory() as d:
    src = pathlib.Path(d) / "in.json"
    dst = pathlib.Path(d) / "out.json"
    rootw = str(root)  # backslashes: ODBC connection strings (@ROOTW@)
    run_exprs = [e.replace("@ROOT@", str(root).replace(chr(92), "/")).replace("@ROOTW@", rootw) for e in exprs] if CONN else exprs
    if ODBC_PATHS:
        import os
        os.environ["PROBE_ODBC"] = chr(10).join(p.replace("@ROOTW@", rootw) for p in ODBC_PATHS)
    src.write_text(json.dumps(run_exprs), encoding="utf-8")
    r = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(root / "oracle" / "m_probe.ps1"), str(src), str(dst)], capture_output=True, text=True)
    print(r.stdout.strip(), r.stderr.strip()[:300])
    res = json.loads(dst.read_text(encoding="utf-8-sig"))
cases = [{"expr": x["expr"].replace(str(root).replace(chr(92), "/"), "@ROOT@").replace(str(root), "@ROOTW@"), **({"json": json.loads(x["json"])["v"]} if "json" in x else {"error": x["error"], "message": x.get("message", "")})} for x in res]
txt = json.dumps({"engine": "Power BI Desktop 2.158 mashup (Microsoft.Data.Mashup)", "cases": cases}, ensure_ascii=False, indent=1)
txt = txt.replace(json.dumps(str(root))[1:-1], "@ROOTW@")  # results that carry the path (navigation names, catalogs)
out.write_text(txt, encoding="utf-8")
print(len(cases), "cases,", sum("error" in c for c in cases), "errors")
