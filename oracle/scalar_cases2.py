"""Third batch of engine-verified scalar DAX cases: trigonometry, math, bits, type tests, extra text/aggregation functions, distributions.

  uv run python oracle/scalar_cases2.py <port> <catalog> "<path to dax-probe.dll>"    ->  corpus/eval/scalar_functions2.json
"""
import json, subprocess, sys, pathlib

port, catalog, probe = sys.argv[1:4]
C = []


def many(fn, args):
    for a in args:
        C.append(f"{fn}({a})")


# trigonometry / hyperbolic
for fn in ["SIN", "COS", "TAN", "COT", "ASIN", "ACOS", "ATAN", "ACOT", "SINH", "COSH", "TANH", "COTH", "ASINH", "ACOSH", "ATANH", "ACOTH", "DEGREES", "RADIANS"]:
    many(fn, ["0.5", "1", "2", "-0.5", "0", "10"])
C += ["PI()", "SQRTPI(2)", "SQRTPI(0)", "SQRT(-1)", "ACOS(2)", "ACOSH(0.5)", "ATANH(1)", "ACOTH(0.5)", "COT(0)", "COTH(0)"]
# combinatorics / integers
C += ["COMBIN(5, 2)", "COMBIN(10, 0)", "COMBIN(3, 5)", "COMBINA(5, 2)", "COMBINA(3, 0)", "FACT(0)", "FACT(5)", "FACT(20)", "FACT(-1)", "FACT(5.9)",
      "GCD(12, 18)", "GCD(0, 5)", "GCD(7, 13)", "LCM(4, 6)", "LCM(0, 5)", "LCM(3, 7)", "PERMUT(5, 2)", "PERMUT(3, 5)",
      "EVEN(1.5)", "EVEN(2)", "EVEN(-1)", "EVEN(0)", "ODD(1.5)", "ODD(2)", "ODD(-2)", "ODD(0)", "ISO.CEILING(4.3)", "ISO.CEILING(-4.3)", "ISO.CEILING(4.3, 2)", "ISO.CEILING(4.3, -2)",
      "ISEVEN(4)", "ISEVEN(5)", "ISODD(4)", "ISODD(5)", "ISEVEN(-2)", "ISEVEN(2.9)"]
# bits
C += ["BITAND(12, 10)", "BITOR(12, 10)", "BITXOR(12, 10)", "BITLSHIFT(1, 4)", "BITRSHIFT(256, 4)", "BITAND(-1, 10)", "BITLSHIFT(5, -1)", "BITRSHIFT(5, -1)", "BITAND(1.5, 3)"]
# type tests
for fn in ["ISNUMERIC", "ISSTRING", "ISBOOLEAN", "ISCURRENCY", "ISDATETIME", "ISDECIMAL", "ISDOUBLE", "ISINT64", "ISINTEGER", "ISNONTEXT", "ISNUMBER", "ISTEXT", "ISLOGICAL"]:
    many(fn, ["1", "1.5", "\"a\"", "TRUE()", "DATE(2024,1,1)", "BLANK()", "CURRENCY(1.5)"])
# text
C += ["CONTAINSSTRING(\"Hello World\", \"world\")", "CONTAINSSTRING(\"Hello\", \"xyz\")", "CONTAINSSTRING(\"Hello\", \"\")", "CONTAINSSTRINGEXACT(\"Hello World\", \"world\")", "CONTAINSSTRINGEXACT(\"Hello World\", \"World\")",
      "COMBINEVALUES(\"-\", \"a\", \"b\", 3)", "COMBINEVALUES(\", \", \"x\", BLANK(), \"z\")",
      "CODE(\"A\")", "CODE(\"abc\")", "CHAR(65)", "LEFT(\"abc\", -1)", "TRIM(\"\")", "FORMAT(0.5, \"Percent\")", "FORMAT(1234.5, \"Fixed\")", "FORMAT(1234.5, \"Standard\")",
      "FORMAT(1234.5, \"Currency\")", "FORMAT(TRUE(), \"True/False\")", "FORMAT(DATE(2024,3,5), \"Short Date\")", "FORMAT(DATE(2024,3,5), \"Long Date\")", "FORMAT(DATE(2024,3,5), \"d\")", "FORMAT(DATE(2024,3,5), \"MM/dd/yy\")",
      "FORMAT(1234567.891, \"#,##0.0\")", "FORMAT(0.00123, \"0.00E+00\")", "FORMAT(-5, \"0;(0)\")", "FORMAT(5, \"0;(0)\")", "FORMAT(5, \"+0;-0\")", "FORMAT(1234, \"#\")", "FORMAT(0, \"#\")", "FORMAT(12, \"00.00\")",
      "TIMEVALUE(\"14:30:00\")", "TIMEVALUE(\"2:30 PM\")", "YEARFRAC(DATE(2024,1,1), DATE(2024,7,1))", "YEARFRAC(DATE(2024,1,1), DATE(2024,7,1), 1)", "YEARFRAC(DATE(2024,1,31), DATE(2024,3,1), 0)",
      "YEARFRAC(DATE(2024,1,1), DATE(2025,1,1), 3)", "YEARFRAC(DATE(2024,1,1), DATE(2024,7,1), 4)", "WEEKDAY(DATE(2024,3,17), 3)", "WEEKNUM(DATE(2024,12,30))", "WEEKNUM(DATE(2024,12,30), 21)",
      "NAMEOF(Sales[Extended Amount])", "NAMEOF([Sales])"]
# aggregation extras (column forms need model; here constants through tables)
C += ["AVERAGEA(Product[List Price])", "MAXA(Product[List Price])", "MINA(Product[List Price])", "MAXA(Product[Color])", "DISTINCTCOUNTNOBLANK(Product[Color])", "DISTINCTCOUNTNOBLANK(Product[Model])",
      "APPROXIMATEDISTINCTCOUNT(Sales[CustomerKey])"]
# hierarchy paths
C += ["PATH(1, 2)", "PATHLENGTH(\"1|2|3\")", "PATHITEM(\"1|2|3\", 2)", "PATHITEM(\"1|2|3\", 2, INTEGER)", "PATHITEMREVERSE(\"1|2|3\", 1)", "PATHCONTAINS(\"1|2|3\", 2)", "PATHCONTAINS(\"1|2|3\", 5)", "PATHITEM(\"a|b|c\", 4)"]
# distributions
for a in ["0, 0, 1, TRUE()", "1, 0, 1, TRUE()", "1, 0, 1, FALSE()", "-1.5, 0, 1, TRUE()", "10, 5, 2, TRUE()", "10, 5, 2, FALSE()"]:
    C.append(f"NORM.DIST({a})")
for a in ["0.5, 0, 1", "0.975, 0, 1", "0.1, 10, 3", "0.999, 0, 1", "0.0001, 0, 1"]:
    C.append(f"NORM.INV({a})")
for a in ["0, TRUE()", "1.96, TRUE()", "1, FALSE()", "-2, TRUE()"]:
    C.append(f"NORM.S.DIST({a})")
for a in ["0.5", "0.975", "0.01", "0.999"]:
    C.append(f"NORM.S.INV({a})")
for a in ["1, 2, TRUE()", "1, 2, FALSE()", "0, 1, TRUE()", "3, 0.5, TRUE()"]:
    C.append(f"EXPON.DIST({a})")
for a in ["2, 5, TRUE()", "2, 5, FALSE()", "0, 3, TRUE()", "10, 4, FALSE()"]:
    C.append(f"POISSON.DIST({a})")
for a in ["1, 5, TRUE()", "1, 5, FALSE()", "0.5, 2, 5, TRUE()", "-1, 10, TRUE()", "2.5, 3, FALSE()"]:
    C.append(f"T.DIST({a})")
for a in ["1, 5", "2.5, 10", "-1, 3"]:
    C += [f"T.DIST.2T({a})", f"T.DIST.RT({a})"]
for a in ["0.9, 5", "0.5, 5", "0.975, 10", "0.1, 3"]:
    C.append(f"T.INV({a})")
for a in ["0.05, 5", "0.1, 10"]:
    C.append(f"T.INV.2T({a})")
for a in ["3, 4, TRUE()", "3, 4, FALSE()", "10, 2, TRUE()"]:
    C.append(f"CHISQ.DIST({a})")
for a in ["3, 4", "10, 2"]:
    C.append(f"CHISQ.DIST.RT({a})")
for a in ["0.5, 4", "0.95, 2"]:
    C += [f"CHISQ.INV({a})", f"CHISQ.INV.RT({a})"]
for a in ["0.5, 2, 3, TRUE()", "0.5, 2, 3, FALSE()", "0.2, 1, 1, TRUE()", "0.5, 2, 3, TRUE(), 0, 1"]:
    C.append(f"BETA.DIST({a})")
for a in ["0.5, 2, 3", "0.9, 4, 2"]:
    C.append(f"BETA.INV({a})")
for a in ["0.05, 1, 100", "0.1, 2.5, 50"]:
    C += [f"CONFIDENCE.NORM({a})", f"CONFIDENCE.T({a})"]
# randoms are non-deterministic: only range properties are comparable
C += ["RAND() >= 0 && RAND() < 1", "RANDBETWEEN(5, 5)", "RANDBETWEEN(1, 10) >= 1 && RANDBETWEEN(1, 10) <= 10"]
# user info
C += ["USERNAME() <> \"\"", "USERPRINCIPALNAME() <> \"\"", "USERCULTURE() <> \"\""]

out = []
for e in C:
    r = subprocess.run(["dotnet", probe, port, catalog, f'EVALUATE ROW("v", {e})'], capture_output=True, text=True, timeout=300)
    if r.returncode or not r.stdout.strip().startswith("["):
        out.append({"expr": e, "error": (r.stderr or r.stdout).strip()[-160:]})
    else:
        out.append({"expr": e, "value": json.loads(r.stdout)[0].get("[v]")})
dst = pathlib.Path(__file__).resolve().parent.parent / "corpus" / "eval" / "scalar_functions2.json"
dst.write_text(json.dumps({"engine": "Power BI Desktop 2.158 AS (dax-probe)", "cases": out}, ensure_ascii=False, indent=1), encoding="utf-8")
print(len(out), "cases,", sum("error" in o for o in out), "engine errors ->", dst)
