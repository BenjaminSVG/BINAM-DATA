import os
import csv, zipfile, collections
ROOT=os.path.join(os.environ["BINAM_SAMPLE_DIR"], "")
c=collections.defaultdict(collections.Counter)
for r in csv.DictReader(open("corpus/manifest.csv")):
    z=zipfile.ZipFile(ROOT+r["file"])
    for n in ("Version","Metadata","Settings","[Content_Types].xml","Report/Layout","DiagramLayout","Connections","SecurityBindings"):
        if n in z.namelist():
            b=z.read(n)[:4]
            c[n]["utf16le-bom" if b[:2]==b"\xff\xfe" else "utf8-bom" if b[:3]==b"\xef\xbb\xbf" else "utf16le-nobom" if b[1:2]==b"\x00" else "ascii/utf8" if b else "empty"]+=1
for k,v in c.items(): print(k,dict(v))
