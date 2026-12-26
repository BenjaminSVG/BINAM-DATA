"""Catalog of Power Query M library function names found as string literals in the installed mashup engine (static; names only).
  uv run python oracle/m_catalog.py "<Power BI Desktop bin dir>"  ->  private/m_functions.txt
"""
import re, sys, pathlib
bin_dir = pathlib.Path(sys.argv[1])
pat16 = re.compile(rb"(?:[A-Z][A-Za-z0-9]{1,24}\x00\.\x00(?:[A-Z][A-Za-z0-9]{1,40}\x00)+)")
pat8 = re.compile(rb"[A-Z][A-Za-z0-9]{1,24}\.[A-Z][A-Za-z0-9.]{1,40}")
names = set()
for f in ["Microsoft.MashupEngine.Library45.dll", "Microsoft.MashupEngine.dll"]:
    d = (bin_dir / f).read_bytes()
    for m in pat16.finditer(d):
        names.add(m.group().decode("utf-16-le", "ignore") if False else m.group().replace(b"\x00", b"").decode())
    for m in pat8.finditer(d):
        names.add(m.group().decode())
GROUPS = "Table List Text Number Date DateTime DateTimeZone Duration Time Record Binary Json Xml Csv Excel Web Sql Odbc OleDb Value Type Logical Expression Function Splitter Combiner Comparer Replacer Uri Lines Character Currency Int8 Int16 Int32 Int64 Single Double Decimal Percentage Guid Action Diagnostics Culture Variable Access Folder File Embedded Json Cube Odata SharePoint AzureStorage Parquet Pdf Html Tables Graph Fabric Facebook".split()
keep = sorted(n for n in names if n.split(".")[0] in GROUPS and not n.endswith(".") and n.count(".") == 1)
pathlib.Path("private/m_functions.txt").write_text("\n".join(keep), encoding="utf-8")
from collections import Counter
print(len(keep), Counter(n.split(".")[0] for n in keep).most_common(15))
