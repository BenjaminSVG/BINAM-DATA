"""Generates corpus/eval/format_cases.json: FORMAT() cases answered by the live Desktop AS engine (dax-probe).
usage: python oracle/format_cases.py <port> <catalog>   (re-read the port: listening port of msmdsrv)"""
import os
import json, subprocess, sys, pathlib
port, cat = sys.argv[1], sys.argv[2]
probe = os.environ["BINAM_DAX_PROBE"]
q = lambda s: '"' + s.replace('"', '""') + '"'
nums = ["0", "1", "-1", "0.5", "-0.5", "2.5", "1234.5678", "-1234.5678", "1234567.891", "0.000123", "123456789012", "0.256", "99.995", "-0.004", "1E-05", "12345678901234567890"]
nfmts = ["General Number", "Currency", "Fixed", "Standard", "Percent", "Scientific", "Yes/No", "True/False", "On/Off",
 "0", "0.00", "#,0", "#,0.00", "#,##0.00", "0.0%", "$#,##0", "$#,##0.00;($#,##0.00)", "0.00E+00", "0.0E-00", "#.##", "000", "00.00", "#,#", "0,", "0,,",
 "#,##0,\"K\"", "0 \"units\"", "0.0\\x", "+0;-0;zero", "0.00%;-0.00%", "#,##0.00;;\"zero\"", "0.###", ".00", "#", "%0", "0.0,,\"M\"", "(0)", "#,##0;(#,##0)", "0.00 %", "# ?/?", "00000.000", "#,##0.0;[Red]-#,##0.0", "0.0E+0", "E+0", "$0", "0\\%", "@", "\"abc\"", "0;;;", "General", ""]
dates = ["DATE(2024,3,5)+TIME(14,7,9)", "DATE(1999,12,31)+TIME(23,59,59)", "DATE(2024,1,1)", "DATE(2024,12,25)+TIME(0,5,0)", "DATE(2023,7,4)+TIME(12,0,0)"]
dfmts = ["dd/mm/yyyy", "yyyy-MM-dd", "mmm yyyy", "mmmm d, yyyy", "dddd", "ddd", "hh:nn:ss", "hh:mm:ss", "h:mm AM/PM", "h:mm am/pm", "hh:mm A/P", "yy", "m/d/yy", "Long Date", "Short Date", "Medium Date", "Long Time", "Short Time", "Medium Time", "General Date",
 "q", "ww", "w", "y", "ddddd", "dddddd", "d/m/yyyy hh:mm:ss", "MMMM", "mmm-yy", "yyyy\"Q\"q", "dddd, mmmm dd, yyyy", "mm/dd/yyyy hh:mm", "h:m:s", "hh:mm:ss tt", "yyyy-MM-ddTHH:mm:ss", "d", "dd", "mm", "m", "mmmmm", "yyyyMMdd", "HH:mm", "H", "hh", "n", "nn", "s", "ss", "ttttt", "AM/PM", "a/p", "[$-409]dddd", "m/d", "mmmm yyyy", "yyy", "gg", "e", "\\y\\e\\a\\r yyyy"]
locs = ["es-ES", "de-DE", "fr-FR", "pt-BR", "en-GB", "ja-JP"]
cases = []
for v in nums:
    for f in nfmts: cases.append(f"FORMAT({v}, {q(f)})")
for v in ["TRUE()", "FALSE()"]:
    for f in ["Yes/No", "True/False", "On/Off", "0", "General Number"]: cases.append(f"FORMAT({v}, {q(f)})")
for v in dates:
    for f in dfmts: cases.append(f"FORMAT({v}, {q(f)})")
for v in ["1234567.891", "-1234.5", "0.256"]:
    for f in ["#,0.00", "Currency", "Standard", "Percent", "0.0%", "General Number", "Fixed", "0.00E+00"]:
        for l in locs: cases.append(f"FORMAT({v}, {q(f)}, {q(l)})")
for v in dates[:2]:
    for f in ["dd/mm/yyyy", "dddd d mmmm yyyy", "mmm", "Long Date", "Short Date", "General Date", "Long Time", "h:mm AM/PM"]:
        for l in locs: cases.append(f"FORMAT({v}, {q(f)}, {q(l)})")
cases += ['FORMAT("abc", "@")', 'FORMAT("abc", ">")', 'FORMAT("abc", "<")', 'FORMAT("abc", "0")', 'FORMAT("12.5", "0.00")', 'FORMAT("2024-03-05", "dd/mm/yyyy")', 'FORMAT(BLANK(), "0.0")', 'FORMAT(5, "")', 'FORMAT(5)', 'FORMAT(5.5)', 'FORMAT(DATE(2024,3,5))', 'FORMAT(0.1+0.2)', 'FORMAT(1/3)', 'FORMAT(1E+20)', 'FORMAT(-0)', 'FORMAT(CURRENCY(12.345), "0.000")', 'FORMAT(CURRENCY(12.345))', 'FORMAT(1234567, "#,0")', 'FORMAT(INT(5), "00")']
exec(open(pathlib.Path(__file__).with_name("format_cases_extra.py"), encoding="utf-8").read())
out, CH = [], 40
def one(e):
    r1 = subprocess.run([probe, port, cat, f'EVALUATE ROW("v",IFERROR({e},"<<ERR>>"))'], capture_output=True, text=True, encoding="utf-8")
    try: return json.loads(r1.stdout)[0]["[v]"]
    except Exception: return "<<ERR>>"
for i in range(0, len(cases), CH):
    chunk = cases[i:i + CH]
    dax = "EVALUATE ROW(" + ",".join(f'"c{j}",IFERROR({e},"<<ERR>>")' for j, e in enumerate(chunk)) + ")"
    r = subprocess.run([probe, port, cat, dax], capture_output=True, text=True, encoding="utf-8")
    try:
        row = json.loads(r.stdout)[0]
        out += [(e, row[f"[c{j}]"]) for j, e in enumerate(chunk)]
    except Exception:
        out += [(e, one(e)) for e in chunk]
res = [({"expr": e, "error": True} if v == "<<ERR>>" else {"expr": e, "value": v}) for e, v in out]
dst = pathlib.Path(__file__).parent.parent / "corpus/eval/format_cases.json"
dst.write_text(json.dumps({"engine": "Power BI Desktop AS (dax-probe)", "cases": res}, indent=1, ensure_ascii=False), encoding="utf-8")
print(len(res), "cases;", sum("error" in c for c in res), "errors")
