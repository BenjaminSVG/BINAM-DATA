"""Builds the small connector fixtures in oracle/fixtures (own data, hand-written OOXML): book1.xlsx, folder/*.csv, t.db, j.json.
  uv run python oracle/make_fixtures.py"""
import pathlib, sqlite3, zipfile
d = pathlib.Path(__file__).resolve().parent / "fixtures"
d.mkdir(exist_ok=True)
(d / "folder").mkdir(exist_ok=True)
X = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
NS = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'
RN = 'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"'
RT = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
PK = 'xmlns="http://schemas.openxmlformats.org/package/2006/relationships"'
sst = ["Name", "Qty", "Price", "Date", "Ok", "apple", "pear", "x", "y", "a &amp; b", "d", "dt", "mix", "t"]
s1 = f'''{X}<worksheet {NS} {RN}><dimension ref="A1:E4"/><sheetData>
<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c><c r="D1" t="s"><v>3</v></c><c r="E1" t="s"><v>4</v></c></row>
<row r="2"><c r="A2" t="s"><v>5</v></c><c r="B2"><v>3</v></c><c r="C2"><v>1.5</v></c><c r="D2" s="1"><v>45306</v></c><c r="E2" t="b"><v>1</v></c></row>
<row r="3"><c r="A3" t="s"><v>6</v></c><c r="B3"><v>5</v></c><c r="D3" s="1"><v>45323.5</v></c><c r="E3" t="b"><v>0</v></c></row>
<row r="4"><c r="B4"><v>7</v></c><c r="C4"><v>2.25</v></c></row>
</sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>'''
s2 = f'''{X}<worksheet {NS}><sheetData>
<row r="3"><c r="B3" t="s"><v>7</v></c><c r="C3" t="s"><v>8</v></c></row>
<row r="4"><c r="B4"><v>1</v></c><c r="C4" t="s"><v>9</v></c></row>
<row r="5"><c r="B5"><v>2</v></c><c r="C5"><v>5</v></c></row>
</sheetData></worksheet>'''
s4 = f'''{X}<worksheet {NS}><sheetData>
<row r="1"><c r="A1" t="s"><v>10</v></c><c r="B1" t="s"><v>11</v></c><c r="C1" t="s"><v>12</v></c><c r="D1" t="s"><v>13</v></c></row>
<row r="2"><c r="A2" s="1"><v>45306</v></c><c r="B2" s="1"><v>45306.25</v></c><c r="C2" t="s"><v>5</v></c><c r="D2" s="1"><v>0.5</v></c></row>
<row r="3"><c r="A3" s="1"><v>45307</v></c><c r="B3" s="1"><v>45307.75</v></c><c r="C3"><v>4</v></c><c r="D3" s="1"><v>0.75</v></c></row>
</sheetData></worksheet>'''
tbl = f'''{X}<table {NS} id="1" name="T1" displayName="T1" ref="A1:E4"><tableColumns count="5"><tableColumn id="1" name="Name"/><tableColumn id="2" name="Qty"/><tableColumn id="3" name="Price"/><tableColumn id="4" name="Date"/><tableColumn id="5" name="Ok"/></tableColumns></table>'''
files = {
 "[Content_Types].xml": X + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet3.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet4.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/></Types>',
 "_rels/.rels": X + f'<Relationships {PK}><Relationship Id="rId1" Type="{RT}officeDocument" Target="xl/workbook.xml"/></Relationships>',
 "xl/workbook.xml": X + f'<workbook {NS} {RN}><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/><sheet name="Sheet2" sheetId="2" r:id="rId2"/><sheet name="Hid" sheetId="3" state="hidden" r:id="rId3"/><sheet name="Dates" sheetId="4" r:id="rId6"/></sheets><definedNames><definedName name="MyRange">Sheet2!$B$3:$C$5</definedName></definedNames></workbook>',
 "xl/_rels/workbook.xml.rels": X + f'<Relationships {PK}><Relationship Id="rId1" Type="{RT}worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{RT}worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="{RT}worksheet" Target="worksheets/sheet3.xml"/><Relationship Id="rId6" Type="{RT}worksheet" Target="worksheets/sheet4.xml"/><Relationship Id="rId4" Type="{RT}sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId5" Type="{RT}styles" Target="styles.xml"/></Relationships>',
 "xl/sharedStrings.xml": X + f'<sst {NS} count="{len(sst)}" uniqueCount="{len(sst)}">' + "".join(f"<si><t>{s}</t></si>" for s in sst) + "</sst>",
 "xl/styles.xml": X + f'<styleSheet {NS}><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14" applyNumberFormat="1"/></cellXfs></styleSheet>',
 "xl/worksheets/sheet4.xml": s4, "xl/worksheets/sheet1.xml": s1, "xl/worksheets/sheet2.xml": s2,
 "xl/worksheets/sheet3.xml": X + f'<worksheet {NS}><sheetData><row r="1"><c r="A1"><v>9</v></c></row></sheetData></worksheet>',
 "xl/worksheets/_rels/sheet1.xml.rels": X + f'<Relationships {PK}><Relationship Id="rId1" Type="{RT}table" Target="../tables/table1.xml"/></Relationships>',
 "xl/tables/table1.xml": tbl,
}
with zipfile.ZipFile(d / "book1.xlsx", "w", zipfile.ZIP_DEFLATED) as z:
    for k, v in files.items():
        z.writestr(k, v)
(d / "folder" / "a.csv").write_text("id,v\n1,x\n2,y\n", encoding="utf-8")
(d / "folder" / "b.csv").write_text("id,v\n3,z\n", encoding="utf-8")
(d / "folder" / "n.txt").write_text("hello", encoding="utf-8")
(d / "j.json").write_text('[{"a":1,"b":"x"},{"a":2,"b":null}]', encoding="utf-8")
(d / "t.db").unlink(missing_ok=True)
c = sqlite3.connect(d / "t.db")
c.executescript("create table people(id integer, name text, score real, born text); insert into people values (1,'ana',1.5,'2020-01-02'),(2,'bo',null,null); create view v1 as select name from people;")
c.commit(); c.close()
print("ok")
