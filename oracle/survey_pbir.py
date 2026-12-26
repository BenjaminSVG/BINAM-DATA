import os
"""Observa la estructura PBIR (Report/definition/**) del corpus: tipos de archivo y claves de nivel superior."""
import csv, zipfile, json, collections, re
ROOT=os.path.join(os.environ["BINAM_SAMPLE_DIR"], "")
kinds=collections.Counter(); keys=collections.defaultdict(collections.Counter)
for r in csv.DictReader(open("corpus/manifest.csv")):
    z=zipfile.ZipFile(ROOT+r["file"])
    for n in z.namelist():
        if not n.startswith("Report/definition/") or n.endswith("/"): continue
        k=re.sub(r"/[^/]+(?=/)","/*",n.split("Report/definition/")[1]) if "/" in n.split("Report/definition/")[1] else n.split("Report/definition/")[1]
        kinds[k]+=1
        if n.endswith(".json"):
            d=json.loads(z.read(n).decode("utf-8-sig"))
            keys[k].update(d.keys())
for k,v in kinds.most_common(): print(v,k, dict(keys[k].most_common(8)))
