import os
"""Observa las partes del zip de cada pbix del corpus (sin interpretar contenido propietario)."""
import csv, zipfile, collections, sys
ROOT = os.path.join(os.environ["BINAM_SAMPLE_DIR"], "")
common = collections.Counter(); rows = []
for r in csv.DictReader(open("corpus/manifest.csv")):
    z = zipfile.ZipFile(ROOT + r["file"]); names = [i.filename for i in z.infolist()]
    top = sorted({n.split("/")[0] for n in names})
    methods = sorted({i.compress_type for i in z.infolist()})
    common.update(set(top))
    dm = next((i for i in z.infolist() if i.filename == "DataModel"), None)
    rows.append((r["file"], len(names), "PBIR" if any(n.startswith("Report/definition/") for n in names) else "legacy" if "Report/Layout" in names else "?", dm and dm.file_size, dm and dm.compress_type, methods))
for r in rows: print(r)
print({k: v for k, v in common.most_common()})
