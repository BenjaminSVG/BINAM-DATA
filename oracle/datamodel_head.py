import os
import zipfile, struct, sys
ROOT=os.path.join(os.environ["BINAM_SAMPLE_DIR"], "")
for f in ("pbix/Revenue Opportunities.pbix","new/Supply Chain Sample.pbix"):
    b=zipfile.ZipFile(ROOT+f).read("DataModel")
    sig=b[:102].decode("utf-16le",errors="replace")
    print(f,len(b),repr(sig))
    print(b[102:102+48].hex())
