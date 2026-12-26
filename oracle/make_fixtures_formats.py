"""Builds the file-format fixtures in oracle/formats_fixtures (own data): Parquet (PLAIN/dictionary/RLE, snappy/gzip/zstd, logical types),
.xls (BIFF8), .ods, fixed-width text, html, odd CSVs. Dev-only tools (not shipped):
  uv run --with pyarrow --with openpyxl python oracle/make_fixtures_formats.py"""
import datetime as dt, decimal, pathlib
import pyarrow as pa, pyarrow.parquet as pq
d = pathlib.Path(__file__).resolve().parent / "formats_fixtures"
d.mkdir(parents=True, exist_ok=True)

D = decimal.Decimal
t = pa.table({
    "i32": pa.array([1, -2, None, 40000], pa.int32()),
    "i64": pa.array([10**12, -5, 0, None], pa.int64()),
    "f64": pa.array([1.5, None, -0.25, 1e10], pa.float64()),
    "f32": pa.array([0.5, 2.0, None, -1.25], pa.float32()),
    "b": pa.array([True, False, None, True]),
    "s": pa.array(["alpha", "beta", None, "ñandú"]),
    "d": pa.array([dt.date(2024, 1, 15), None, dt.date(1970, 1, 1), dt.date(2030, 12, 31)], pa.date32()),
    "ts": pa.array([dt.datetime(2024, 1, 15, 10, 30, 5), None, dt.datetime(1970, 1, 1), dt.datetime(2030, 12, 31, 23, 59, 59, 123000)], pa.timestamp("ms")),
    "ts_us": pa.array([dt.datetime(2024, 1, 15, 10, 30, 5, 123456), None, dt.datetime(1970, 1, 1), dt.datetime(2000, 2, 29, 1, 2, 3)], pa.timestamp("us")),
    "dec": pa.array([D("12.34"), D("-0.01"), None, D("99999.99")], pa.decimal128(9, 2)),
    "tm": pa.array([dt.time(1, 2, 3), None, dt.time(23, 59, 59), dt.time(0, 0)], pa.time32("s")),
    "i8": pa.array([1, -1, None, 127], pa.int8()),
    "u16": pa.array([1, 65535, None, 0], pa.uint16()),
    "bin": pa.array([b"ab", None, b"", b"\x00\xff"], pa.binary()),
})
for name, kw in {
    "plain": dict(compression="none", use_dictionary=False),
    "dict_snappy": dict(compression="snappy", use_dictionary=True),
    "gzip": dict(compression="gzip", use_dictionary=False),
    "zstd": dict(compression="zstd", use_dictionary=True),
    "v2": dict(compression="snappy", data_page_version="2.0", use_dictionary=True),
    "delta": dict(compression="none", use_dictionary=False, column_encoding={"i32": "DELTA_BINARY_PACKED", "i64": "DELTA_BINARY_PACKED", "s": "DELTA_LENGTH_BYTE_ARRAY"}),
}.items():
    pq.write_table(t, d / f"{name}.parquet", **kw)
# many rows: dictionary + RLE runs + several row groups/pages
n = 5000
big = pa.table({"k": pa.array([i % 7 for i in range(n)], pa.int32()), "v": pa.array([i * 0.5 for i in range(n)]), "s": pa.array([("x%d" % (i % 3)) if i % 11 else None for i in range(n)])})
pq.write_table(big, d / "big.parquet", compression="snappy", row_group_size=2000, data_page_size=4096)
pq.write_table(pa.table({"a": pa.array([1, 2]), "l": pa.array([[1, 2], [3]], pa.list_(pa.int64()))}), d / "nested.parquet")
pq.write_table(pa.table({"a": pa.array([], pa.int64())}), d / "empty.parquet")
pq.write_table(t, d / "lz4.parquet", compression="lz4")

# less common physical/logical types, one file each so a failure in one does not hide the others
more = {
    "i16": pa.array([1, -300, None], pa.int16()),
    "u8": pa.array([1, 255, None], pa.uint8()),
    "u32": pa.array([1, 4000000000, None], pa.uint32()),
    "u64": pa.array([1, 2**63 + 5, None], pa.uint64()),
    "ts_tz": pa.array([dt.datetime(2024, 1, 15, 10, 30, tzinfo=dt.timezone.utc), None, dt.datetime(1970, 1, 1, tzinfo=dt.timezone.utc)], pa.timestamp("us", tz="UTC")),
    "ts_ns": pa.array([1705314605123456789, None, 0], pa.timestamp("ns")),
    "ts_s": pa.array([1705314605, None, 0], pa.timestamp("s")),
    "tm_us": pa.array([3723000000, None, 0], pa.time64("us")),
    "tm_ns": pa.array([3723000000000, None, 0], pa.time64("ns")),
    "d64": pa.array([1705276800000, None, 0], pa.date64()),
    "dec_big": pa.array([D("123456789012345678901234567890.12345"), None, D("-1.5")], pa.decimal128(38, 5)),
    "dec18": pa.array([D("1234567890123456.78"), None, D("0.01")], pa.decimal128(18, 2)),
    "dec4": pa.array([D("1.5"), None, D("-9.9")], pa.decimal128(4, 1)),
    "f16": pa.array([1.5, None, 0.25], pa.float16()),
    "big_s": pa.array(["a", None, "b"], pa.large_string()),
    "fixed": pa.array([b"abc", None, b"xyz"], pa.binary(3)),
    "dict": pa.array(["u", "v", "u"]).dictionary_encode(),
    "reqd": pa.array([1, 2, 3], pa.int32()),
}
fields = [pa.field(k, v.type, nullable=(k != "reqd")) for k, v in more.items()]
for f_, (k, v) in zip(fields, more.items()):
    pq.write_table(pa.Table.from_arrays([v], schema=pa.schema([f_])), d / f"t_{k}.parquet", compression="none")
pq.write_table(pa.Table.from_arrays([more["ts_ns"], more["ts_tz"]], names=["ts_ns", "ts_tz"]), d / "int96.parquet", use_deprecated_int96_timestamps=True, coerce_timestamps=None)
pq.write_table(pa.table({"s": pa.array([{"x": 1, "y": "a"}, None, {"x": 2, "y": None}], pa.struct([("x", pa.int64()), ("y", pa.string())]))}), d / "struct.parquet")
pq.write_table(pa.table({"m": pa.array([[("k", 1)], None, []], pa.map_(pa.string(), pa.int64()))}), d / "map.parquet")
pq.write_table(pa.table({"l": pa.array([[1, None], None, [], [3]], pa.list_(pa.int64())), "ls": pa.array([["a"], ["b", "c"], None, []], pa.list_(pa.string()))}), d / "lists.parquet", compression="none")
pq.write_table(pa.table({"a": [1, 2, 3], "b": ["x", "y", "z"]}), d / "colorder.parquet", compression="brotli")
pq.write_table(pa.table({"a": [1, 2, 3], "b": ["x", "y", "z"]}), d / "multi_rg.parquet", row_group_size=2)

# xls (BIFF8) and ods: xlwt files are rejected by ACE ("External table is not in the expected format"), so build an xlsx with openpyxl and let
# LibreOffice (headless) write the BIFF8 / ODF versions. Skipped when soffice is missing (fixtures are committed).
import openpyxl, shutil, subprocess, tempfile
wb = openpyxl.Workbook()
ws = wb.active; ws.title = "Sheet1"
ws.append(["Name", "Qty", "Price", "Date", "Ok"])
ws.append(["apple", 3, 1.5, dt.date(2024, 1, 15), True])
ws.append(["pear", 5, None, dt.datetime(2024, 2, 1, 12), False])
ws.append([None, 7, 2.25])
for r in (2, 3):
    ws.cell(r, 4).number_format = "yyyy-mm-dd"
w2 = wb.create_sheet("Hoja ñ")
w2["B3"] = "x"; w2["C3"] = "y"; w2["B4"] = 1; w2["C4"] = "a & b"; w2["B5"] = 2; w2["C5"] = 5
tmp = pathlib.Path(tempfile.mkdtemp())
wb.save(tmp / "book.xlsx")
soffice = shutil.which("soffice") or next(iter(pathlib.Path("C:/Program Files").glob("LibreOffice*/program/soffice.exe")), None)
if soffice:
    for ext in ("xls", "ods"):
        subprocess.run([str(soffice), "--headless", "--convert-to", ext, "--outdir", str(d), str(tmp / "book.xlsx")], check=True, capture_output=True)
shutil.copy(tmp / "book.xlsx", d / "book_openpyxl.xlsx")

# xlsx date detection variants: the engine looks at applyNumberFormat and at the format id, not only at the format text
import zipfile
def variant(name, mutate, sheet=None):
    zin = zipfile.ZipFile(d / "book_openpyxl.xlsx")
    with zipfile.ZipFile(d / name, "w", zipfile.ZIP_DEFLATED) as zout:
        for it in zin.infolist():
            data = zin.read(it.filename)
            if it.filename == "xl/styles.xml":
                data = mutate(data.decode()).encode()
            if sheet and it.filename.startswith("xl/worksheets/"):
                data = sheet(data.decode()).encode()
            zout.writestr(it, data)
variant("fmt_apply.xlsx", lambda x: x.replace('<xf numFmtId="164" fontId="0"', '<xf numFmtId="164" applyNumberFormat="1" fontId="0"'))
variant("fmt_builtin.xlsx", lambda x: x.replace('numFmtId="164" fontId="0"', 'numFmtId="14" fontId="0"'))
variant("fmt_builtin_apply.xlsx", lambda x: x.replace('numFmtId="164" fontId="0"', 'numFmtId="14" applyNumberFormat="1" fontId="0"'))
variant("fmt_dmy.xlsx", lambda x: x.replace('<xf numFmtId="164" fontId="0"', '<xf numFmtId="164" applyNumberFormat="1" fontId="0"').replace('formatCode="yyyy-mm-dd"', 'formatCode="dd/mm/yyyy"'))
variant("fmt_id15.xlsx", lambda x: x.replace('numFmtId="164" fontId="0"', 'numFmtId="15" fontId="0"'))
variant("fmt_not.xlsx", lambda x: x, lambda x: x.replace(' t="n"', ''))
variant("fmt_custom_not.xlsx", lambda x: x.replace('<xf numFmtId="164" fontId="0"', '<xf numFmtId="164" applyNumberFormat="1" fontId="0"'), lambda x: x.replace(' t="n"', ''))
variant("fmt_builtin_not.xlsx", lambda x: x.replace('numFmtId="164" fontId="0"', 'numFmtId="14" applyNumberFormat="1" fontId="0"'), lambda x: x.replace(' t="n"', ''))
variant("fmt_id22.xlsx", lambda x: x.replace('numFmtId="164" fontId="0"', 'numFmtId="22" fontId="0"'))

# text files
(d / "fixed.txt").write_text("Name      Qty  Price\napple       3   1.50\npear        5   2.25\n", encoding="utf-8")
(d / "q.csv").write_text('a,b,c\n1,"x, y",3\n2,"he said ""hi""",4\n3,"multi\nline",5\n', encoding="utf-8")
(d / "extra.csv").write_text("a,b\n1,2\n3,4,5\n6\n", encoding="utf-8")
(d / "semi.csv").write_text("a;b\n1;2\n", encoding="utf-8")
(d / "latin1.csv").write_bytes("a,b\ncafé,ñu\n".encode("latin-1"))
(d / "utf16.csv").write_bytes("a,b\ncafé,ñu\n".encode("utf-16"))
(d / "bom.csv").write_bytes(b"\xef\xbb\xbf" + "a,b\ncafé,1\n".encode("utf-8"))
(d / "badquote.csv").write_text('a,b\n1,x"y"z\n2,"abc"def\n', encoding="utf-8")
(d / "page.html").write_text("""<html><head><title>T</title></head><body>
<h1>Hello</h1>
<table id="t1"><caption>Cap</caption><tr><th>Name</th><th>Qty</th></tr><tr><td>apple</td><td>3</td></tr><tr><td>pear &amp; co</td><td>5</td></tr></table>
<table class="x"><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>
<p>text</p></body></html>""", encoding="utf-8")
# xml and a fake .pbix (a zip with the parts of a report; used by the UI suite to check the "not a data source" message)
(d / "doc.xml").write_text('<?xml version="1.0"?><root><item><a>1</a><b>x</b></item><item><a>2</a><b>y</b></item></root>', encoding="utf-8")
with zipfile.ZipFile(d / "fake.pbix", "w", zipfile.ZIP_STORED) as z:
    z.writestr("Version", "1.28")
    z.writestr("DataModel", bytes(64))
    z.writestr("Report/Layout", "{}")

print("ok")
