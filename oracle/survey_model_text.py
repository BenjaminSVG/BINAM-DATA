import os
import csv, zipfile, json
ROOT=os.path.join(os.environ["BINAM_SAMPLE_DIR"], "")
for r in csv.DictReader(open("corpus/manifest.csv")):
    z=zipfile.ZipFile(ROOT+r["file"]); ns=z.namelist()
    extra=[n for n in ns if n.startswith(("TMDLScripts","DAXQueries")) or n in("DataModelSchema","DataMashup")]
    if extra: print(r["file"],extra[:6])
z=zipfile.ZipFile(os.environ["BINAM_SAMPLE_D_PBIT"])
b=z.read("DataModelSchema"); print(b[:4])
d=json.loads(b.decode("utf-16"))
m=d["model"]; print(list(d), list(m))
print(len(m["tables"]),sum(len(t.get("measures",[])) for t in m["tables"]),len(m.get("relationships",[])))
