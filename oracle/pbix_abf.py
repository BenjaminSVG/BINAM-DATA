"""Herramienta de desarrollo: extrae de un .pbix (oraculo pbixray/xpress9, solo para verificar) el ABF descomprimido y la parte DataModel cruda.
Uso: python oracle/pbix_abf.py archivo.pbix carpeta_salida   ->  <nombre>.abf, <nombre>.datamodel"""
import sys, zipfile, pathlib
from pbixray.loader import DataModelLoader
src = pathlib.Path(sys.argv[1]); out = pathlib.Path(sys.argv[2]); out.mkdir(parents=True, exist_ok=True)
DM = DataModelLoader(str(src)).data_model
(out / (src.stem + ".abf")).write_bytes(bytes(DM.decompressed_data))
with zipfile.ZipFile(src) as z:
    (out / (src.stem + ".datamodel")).write_bytes(z.read("DataModel"))
print("ok", src.stem)
