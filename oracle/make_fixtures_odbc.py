"""Fixtures for the ODBC cases (oracle/m_odbc.txt): oracle/odbc_fixtures/{ventas.xlsx, people.csv, tipos.accdb}.
Only development tools: openpyxl for the workbook and the ADOX/ADODB COM objects of the Access Database Engine (Windows, 64-bit ACE) for the .accdb.
  uv run python oracle/make_fixtures_odbc.py
"""
import datetime, pathlib, subprocess
import openpyxl

out = pathlib.Path(__file__).resolve().parent / "odbc_fixtures"
out.mkdir(exist_ok=True)
wb = openpyxl.Workbook()
ws = wb.active
ws.title = "Ventas"
ws.append(["id", "nombre", "precio", "fecha", "activo"])
ws.append([1, "ana", 1.5, datetime.datetime(2024, 1, 15), True])
ws.append([2, "bo", None, datetime.datetime(2024, 2, 1), False])
ws.append([3, "cy", 10.25, datetime.datetime(2024, 3, 9), True])
ws2 = wb.create_sheet("Otra")
ws2.append(["a", "b"])
ws2.append([1, "x"])
wb.save(out / "ventas.xlsx")
(out / "people.csv").write_text("id,name,score,born\n1,ana,1.5,2024-01-15\n2,bo,,2024-02-01\n3,cy,10.25,2024-03-09\n", encoding="utf-8")
ps = r"""
$p = '%s'; Remove-Item $p -ea 0
$cat = New-Object -ComObject ADOX.Catalog
[void]$cat.Create("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$p")
$cn = New-Object -ComObject ADODB.Connection
$cn.Open("Provider=Microsoft.ACE.OLEDB.12.0;Data Source=$p")
@("CREATE TABLE Tipos (id COUNTER PRIMARY KEY, c_byte BYTE, c_short SHORT, c_long LONG, c_single SINGLE, c_double DOUBLE, c_cur CURRENCY, c_txt VARCHAR(20), c_memo MEMO, c_ok YESNO, c_dt DATETIME, c_bin BINARY(4), c_ole LONGBINARY)",
"INSERT INTO Tipos (c_byte,c_short,c_long,c_single,c_double,c_cur,c_txt,c_memo,c_ok,c_dt) VALUES (7,-3,100000,1.5,2.25,12.5,'hola','texto largo',1,#2024-03-09 10:30:00#)",
"INSERT INTO Tipos (c_txt) VALUES ('solo texto')",
"CREATE TABLE Pedidos (pid LONG, cliente VARCHAR(10))", "INSERT INTO Pedidos VALUES (1,'ana')", "CREATE VIEW VistaP AS SELECT * FROM Pedidos") | ForEach-Object { [void]$cn.Execute($_) }
$cn.Close()
""" % (out / "tipos.accdb")
subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps], check=True)
