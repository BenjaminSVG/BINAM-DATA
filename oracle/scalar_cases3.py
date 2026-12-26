"""Fourth batch of engine-verified scalar cases: financial functions (annuities, depreciation, rates, bonds, T-bills, XNPV/XIRR).

  uv run python oracle/scalar_cases3.py <port> <catalog> "<path to dax-probe.dll>"    ->  corpus/eval/scalar_functions3.json
"""
import json, subprocess, sys, pathlib

port, catalog, probe = sys.argv[1:4]
C = []
D = lambda y, m, d: f"DATE({y},{m},{d})"

# annuities
for a in ["0.05, 10, -100", "0.05, 10, -100, 0, 1", "0.05, 10, -100, -1000", "0, 10, -100", "0.01, 24, -50, 200, 1", "-0.02, 5, -10"]:
    C += [f"FV({a})", f"PV({a})"]
for a in ["0.05, 10, 1000", "0.05, 10, 1000, 500", "0.05, 10, 1000, 0, 1", "0, 10, 1000", "0.1, 12, -5000, 1000, 1", "0.01, 360, 200000"]:
    C.append(f"PMT({a})")
for a in ["0.05, 1, 10, 1000", "0.05, 3, 10, 1000", "0.05, 3, 10, 1000, 0, 1", "0.05, 10, 10, 1000", "0.01, 5, 360, 200000, 0, 0", "0.05, 1, 10, 1000, 0, 1", "0.05, 11, 10, 1000"]:
    C += [f"IPMT({a})", f"PPMT({a})"]
for a in ["0.05, -100, 1000", "0.05, -100, 1000, 0, 1", "0.05, -100, 1000, 500", "0.01, -50, 1000, 2000", "0, -100, 1000", "0.05, 100, 1000"]:
    C.append(f"NPER({a})")
for a in ["10, -100, 800", "10, -100, 800, 0, 1", "60, -500, 20000", "12, -100, 1000, 100", "5, -10, 40, 0, 0, 0.2"]:
    C.append(f"RATE({a})")
C += ["ISPMT(0.1, 1, 4, 1000)", "ISPMT(0.1, 0, 4, 1000)", "ISPMT(0.1, 3, 4, 1000)"]
# depreciation
C += ["SLN(10000, 1000, 5)", "SLN(10000, 1000, 0)", "SYD(10000, 1000, 5, 1)", "SYD(10000, 1000, 5, 5)", "SYD(10000, 1000, 5, 6)",
      "DB(10000, 1000, 5, 1)", "DB(10000, 1000, 5, 3)", "DB(10000, 1000, 5, 6)", "DB(10000, 1000, 5, 1, 6)", "DB(10000, 1000, 5, 6, 6)",
      "DDB(10000, 1000, 5, 1)", "DDB(10000, 1000, 5, 3)", "DDB(10000, 1000, 5, 5)", "DDB(10000, 1000, 5, 2, 1.5)", "DDB(10000, 1000, 5, 1, 3)",
      "VDB(10000, 1000, 5, 0, 1)", "VDB(10000, 1000, 5, 0, 2.5)", "VDB(10000, 1000, 5, 1, 3)", "VDB(10000, 1000, 5, 0, 5)", "VDB(10000, 1000, 5, 2, 4, 1.5)", "VDB(10000, 1000, 5, 2, 4, 2, TRUE())"]
# rate conversions
C += ["EFFECT(0.1, 4)", "EFFECT(0.05, 12)", "EFFECT(0.1, 1)", "EFFECT(0.1, 0)", "NOMINAL(0.1, 4)", "NOMINAL(0.05, 12)", "NOMINAL(0.1, 1)", "RRI(10, 1000, 2000)", "RRI(5, 100, 100)", "PDURATION(0.05, 1000, 2000)", "PDURATION(0, 1000, 2000)",
      "CUMIPMT(0.05, 10, 1000, 1, 3, 0)", "CUMIPMT(0.05, 10, 1000, 1, 10, 1)", "CUMPRINC(0.05, 10, 1000, 1, 3, 0)", "CUMPRINC(0.05, 10, 1000, 4, 10, 1)",
      "DOLLARDE(1.02, 16)", "DOLLARDE(1.1, 32)", "DOLLARFR(1.125, 16)", "DOLLARFR(1.03125, 32)", "DOLLARDE(1.02, 0)"]
# bonds & bills
S, M = D(2024, 2, 15), D(2029, 11, 15)
C += [f"COUPNUM({S}, {M}, 2)", f"COUPNUM({S}, {M}, 4, 1)", f"COUPNUM({S}, {M}, 1, 0)",
      f"COUPPCD({S}, {M}, 2)", f"COUPNCD({S}, {M}, 2)", f"COUPNCD({S}, {M}, 4, 1)", f"COUPDAYBS({S}, {M}, 2)", f"COUPDAYBS({S}, {M}, 2, 1)", f"COUPDAYS({S}, {M}, 2)", f"COUPDAYS({S}, {M}, 2, 1)", f"COUPDAYS({S}, {M}, 2, 3)",
      f"COUPDAYSNC({S}, {M}, 2)", f"COUPDAYSNC({S}, {M}, 2, 1)", f"COUPDAYSNC({S}, {M}, 4, 2)",
      f"PRICE({S}, {M}, 0.06, 0.05, 100, 2)", f"PRICE({S}, {M}, 0.06, 0.05, 100, 2, 1)", f"PRICE({S}, {M}, 0.06, 0.07, 100, 4, 0)", f"PRICE({S}, {M}, 0.06, 0.05, 100, 1, 3)", f"PRICE({D(2024,1,31)}, {D(2025,1,31)}, 0.05, 0.05, 100, 2)",
      f"YIELD({S}, {M}, 0.06, 98.5, 100, 2)", f"YIELD({S}, {M}, 0.06, 105, 100, 2, 1)", f"YIELD({S}, {D(2024,12,15)}, 0.06, 99, 100, 2)",
      f"DURATION({S}, {M}, 0.06, 0.05, 2)", f"DURATION({S}, {M}, 0.06, 0.05, 2, 1)", f"MDURATION({S}, {M}, 0.06, 0.05, 2)", f"MDURATION({S}, {M}, 0.06, 0.05, 4, 3)",
      f"PRICEDISC({S}, {D(2024,11,15)}, 0.05, 100)", f"PRICEDISC({S}, {D(2024,11,15)}, 0.05, 100, 2)", f"PRICEDISC({S}, {D(2024,11,15)}, 0.05, 100, 3)", f"PRICEDISC({S}, {D(2024,11,15)}, 0.05, 100, 1)", f"PRICEDISC({S}, {D(2024,11,15)}, 0.05, 100, 4)",
      f"YIELDDISC({S}, {D(2024,11,15)}, 97, 100)", f"YIELDDISC({S}, {D(2024,11,15)}, 97, 100, 3)", f"DISC({S}, {D(2024,11,15)}, 97, 100)", f"DISC({S}, {D(2024,11,15)}, 97, 100, 2)",
      f"INTRATE({S}, {D(2024,11,15)}, 97, 100)", f"INTRATE({S}, {D(2024,11,15)}, 97, 100, 1)", f"RECEIVED({S}, {D(2024,11,15)}, 97, 0.05)", f"RECEIVED({S}, {D(2024,11,15)}, 97, 0.05, 2)",
      f"PRICEMAT({S}, {D(2025,2,15)}, {D(2023,12,1)}, 0.06, 0.05)", f"PRICEMAT({S}, {D(2025,2,15)}, {D(2023,12,1)}, 0.06, 0.05, 1)", f"YIELDMAT({S}, {D(2025,2,15)}, {D(2023,12,1)}, 0.06, 101)", f"YIELDMAT({S}, {D(2025,2,15)}, {D(2023,12,1)}, 0.06, 101, 3)",
      f"ACCRINTM({D(2024,1,1)}, {D(2024,7,1)}, 0.08, 1000)", f"ACCRINTM({D(2024,1,1)}, {D(2024,7,1)}, 0.08, 1000, 1)", f"ACCRINTM({D(2024,1,1)}, {D(2024,7,1)}, 0.08, 1000, 3)",
      f"ACCRINT({D(2023,12,1)}, {D(2024,6,1)}, {D(2024,3,15)}, 0.08, 1000, 2)", f"ACCRINT({D(2023,12,1)}, {D(2024,6,1)}, {D(2024,3,15)}, 0.08, 1000, 2, 1)", f"ACCRINT({D(2023,12,1)}, {D(2024,6,1)}, {D(2024,3,15)}, 0.08, 1000, 4, 0, FALSE())",
      f"TBILLPRICE({D(2024,3,1)}, {D(2024,9,1)}, 0.05)", f"TBILLYIELD({D(2024,3,1)}, {D(2024,9,1)}, 98)", f"TBILLEQ({D(2024,3,1)}, {D(2024,9,1)}, 0.05)", f"TBILLEQ({D(2024,3,1)}, {D(2025,2,1)}, 0.05)", f"TBILLPRICE({D(2024,3,1)}, {D(2025,6,1)}, 0.05)",
      f"AMORLINC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 1, 0.15, 1)", f"AMORDEGRC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 1, 0.15, 1)",
      f"ODDFPRICE({D(2023,11,11)}, {D(2031,3,1)}, {D(2023,10,15)}, {D(2024,3,1)}, 0.0785, 0.0625, 100, 2, 1)", f"ODDFYIELD({D(2023,11,11)}, {D(2031,3,1)}, {D(2023,10,15)}, {D(2024,3,1)}, 0.0575, 84.5, 100, 2, 0)",
      f"ODDLPRICE({D(2024,2,7)}, {D(2024,6,15)}, {D(2023,10,15)}, 0.0375, 0.0405, 100, 2, 0)", f"ODDLYIELD({D(2024,4,20)}, {D(2024,6,15)}, {D(2023,12,24)}, 0.0375, 99.875, 100, 2, 0)"]
# settlement dates that do not fall on a coupon date, every basis
S2 = D(2024, 3, 10)
for basis in range(5):
    C += [f"COUPDAYBS({S2}, {M}, 2, {basis})", f"COUPDAYSNC({S2}, {M}, 2, {basis})", f"COUPDAYS({S2}, {M}, 2, {basis})", f"COUPNUM({S2}, {M}, 2, {basis})",
          f"PRICE({S2}, {M}, 0.06, 0.05, 100, 2, {basis})", f"YIELD({S2}, {M}, 0.06, 103, 100, 2, {basis})", f"DURATION({S2}, {M}, 0.06, 0.05, 2, {basis})", f"MDURATION({S2}, {M}, 0.06, 0.05, 2, {basis})",
          f"PRICEDISC({S2}, {D(2024,12,31)}, 0.05, 100, {basis})", f"YIELDDISC({S2}, {D(2024,12,31)}, 97, 100, {basis})", f"PRICEMAT({S2}, {D(2025,2,28)}, {D(2023,12,1)}, 0.06, 0.05, {basis})"]
C += [f"PRICE({S2}, {D(2029,2,28)}, 0.06, 0.05, 100, 4)", f"PRICE({S2}, {D(2024,9,10)}, 0.06, 0.05, 100, 2)", f"PRICE({S2}, {D(2024,5,30)}, 0.06, 0.05, 100, 1)", f"YIELD({S2}, {D(2024,5,30)}, 0.06, 99.5, 100, 1)",
      f"COUPNCD({S2}, {D(2029,2,28)}, 2)", f"COUPPCD({S2}, {D(2029,2,28)}, 2)", f"COUPNUM({S2}, {D(2029,2,28)}, 12)",
      f"ODDFPRICE({D(2023,11,11)}, {D(2031,3,1)}, {D(2023,10,15)}, {D(2024,3,1)}, 0.0785, 0.0625, 100, 2, 0)", f"ODDFPRICE({D(2023,11,11)}, {D(2031,3,1)}, {D(2023,10,15)}, {D(2024,3,1)}, 0.0785, 0.0625, 100, 2, 3)",
      f"ODDFPRICE({D(2024,1,1)}, {D(2031,3,1)}, {D(2023,6,15)}, {D(2024,3,1)}, 0.0785, 0.0625, 100, 2, 1)", f"ODDFYIELD({D(2023,11,11)}, {D(2031,3,1)}, {D(2023,10,15)}, {D(2024,3,1)}, 0.0575, 100.5, 100, 2, 1)",
      f"ODDLPRICE({D(2024,2,7)}, {D(2024,6,15)}, {D(2023,10,15)}, 0.0375, 0.0405, 100, 2, 1)", f"ODDLPRICE({D(2024,2,7)}, {D(2024,6,15)}, {D(2023,10,15)}, 0.0375, 0.0405, 100, 2, 3)", f"ODDLYIELD({D(2024,4,20)}, {D(2024,6,15)}, {D(2023,12,24)}, 0.0375, 99.875, 100, 2, 1)",
      f"ACCRINT({D(2023,12,1)}, {D(2024,6,1)}, {D(2025,3,15)}, 0.08, 1000, 2)", f"ACCRINT({D(2023,12,1)}, {D(2024,6,1)}, {D(2025,3,15)}, 0.08, 1000, 2, 1)", f"ACCRINT({D(2023,12,1)}, {D(2024,6,1)}, {D(2024,8,20)}, 0.08, 1000, 1, 0, FALSE())",
      f"ACCRINT({D(2023,12,1)}, {D(2024,6,1)}, {D(2024,8,20)}, 0.08, 1000, 2, 3)", f"ACCRINT({D(2023,12,1)}, {D(2024,6,1)}, {D(2024,3,15)}, 0.08, 1000, 4, 4)",
      f"AMORLINC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 0, 0.15, 1)", f"AMORLINC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 2, 0.15, 1)", f"AMORLINC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 6, 0.15, 1)", f"AMORLINC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 7, 0.15, 1)",
      f"AMORDEGRC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 0, 0.15, 1)", f"AMORDEGRC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 2, 0.15, 1)", f"AMORDEGRC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 5, 0.15, 1)", f"AMORDEGRC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 1, 0.3, 1)", f"AMORDEGRC(2400, {D(2023,8,19)}, {D(2023,12,31)}, 300, 3, 0.3, 0)"]
# XNPV / XIRR over a small table
VALS = "{-1000, 300, 400, 500}"
C += [f"XNPV(DATATABLE(\"v\", DOUBLE, \"d\", DATETIME, {{{{-1000, \"2024-01-01\"}}, {{300, \"2024-06-01\"}}, {{400, \"2025-01-01\"}}, {{500, \"2025-09-01\"}}}}), [v], [d], 0.1)",
      f"XIRR(DATATABLE(\"v\", DOUBLE, \"d\", DATETIME, {{{{-1000, \"2024-01-01\"}}, {{300, \"2024-06-01\"}}, {{400, \"2025-01-01\"}}, {{500, \"2025-09-01\"}}}}), [v], [d])",
      f"XIRR(DATATABLE(\"v\", DOUBLE, \"d\", DATETIME, {{{{-1000, \"2024-01-01\"}}, {{2000, \"2025-01-01\"}}}}), [v], [d], 0.5)",
      f"XNPV(DATATABLE(\"v\", DOUBLE, \"d\", DATETIME, {{{{-1000, \"2024-01-01\"}}, {{1100, \"2025-01-01\"}}}}), [v], [d], 0)"]

out = []
for e in C:
    r = subprocess.run(["dotnet", probe, port, catalog, f'EVALUATE ROW("v", {e})'], capture_output=True, text=True, timeout=300)
    if r.returncode or not r.stdout.strip().startswith("["):
        out.append({"expr": e, "error": (r.stderr or r.stdout).strip()[-160:]})
    else:
        out.append({"expr": e, "value": json.loads(r.stdout)[0].get("[v]")})
dst = pathlib.Path(__file__).resolve().parent.parent / "corpus" / "eval" / "scalar_functions3.json"
dst.write_text(json.dumps({"engine": "Power BI Desktop 2.158 AS (dax-probe)", "cases": out}, ensure_ascii=False, indent=1), encoding="utf-8")
print(len(out), "cases,", sum("error" in o for o in out), "engine errors ->", dst)
# AMORDEGRC probe grid (rates x salvage x periods) used to derive the engine's rule; the points are stored in scalar_functions3.json.
# Run the loop below against Desktop and merge the output (value per expression) when regenerating.
AMORDEGRC_GRID = [f"AMORDEGRC(2400, DATE(2023,8,19), DATE(2023,12,31), {s}, {p}, {r}, 0)" for s in (0, 300, 1000, 2300) for r in (0.1, 0.15, 0.2, 0.25, 0.3, 0.34) for p in range(8)]
