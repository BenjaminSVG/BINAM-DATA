"""Which DAX functions the corpus uses (measures, calculated columns/tables) and which the Rust evaluator implements.
uv run python oracle/function_usage.py"""
import glob, json, re, collections
IMPL = set("""SUM AVERAGE MIN MAX COUNT COUNTA DISTINCTCOUNT COUNTROWS BLANK TRUE FALSE ISBLANK NOT IF DIVIDE SWITCH ISINSCOPE SELECTEDVALUE
CALCULATE TOTALYTD FORMAT SELECTEDMEASURE FILTER ALL REMOVEFILTERS ALLSELECTED DATESYTD DATESQTD DATESMTD SAMEPERIODLASTYEAR USERELATIONSHIP
YEAR MONTH DAY QUARTER HOUR MINUTE SECOND WEEKDAY WEEKNUM DATE TIME DATEVALUE EOMONTH EDATE DATEDIFF INT ROUND ROUNDDOWN ROUNDUP TRUNC CEILING FLOOR MROUND ABS SIGN SQRT EXP LN LOG10 LOG POWER MOD QUOTIENT CURRENCY VALUE CONVERT AND OR ISNUMBER ISTEXT ISLOGICAL LEN UPPER LOWER TRIM CONCATENATE LEFT RIGHT MID REPLACE SUBSTITUTE FIND SEARCH REPT EXACT UNICHAR UNICODE FIXED COALESCE IFERROR ISERROR
SUMX AVERAGEX MINX MAXX COUNTX COUNTAX RANKX RELATED RELATEDTABLE LOOKUPVALUE HASONEVALUE ISFILTERED VALUES DISTINCT ADDCOLUMNS SELECTCOLUMNS CALENDAR GENERATESERIES ROW UNION TOPN TREATAS KEEPFILTERS ALLEXCEPT CROSSFILTER CALCULATETABLE""".split())
use = collections.Counter(); where = collections.defaultdict(set)
for f in glob.glob("corpus/models/*.json"):
    d = json.load(open(f, encoding="utf-8"))
    for k in ("dax_measures", "dax_columns", "dax_tables"):
        for r in d[k]:
            src = re.sub(r'"(?:[^"]|"")*"|\'(?:[^\']|\'\')*\'|//[^\n]*', "", r["Expression"] or "")
            for fn in set(re.findall(r"\b([A-Za-z_][A-Za-z0-9_.]*)\s*\(", src)):
                u = fn.upper()
                use[u] += 1; where[u].add(k)
print("functions used:", len(use), " implemented:", sum(1 for u in use if u in IMPL))
print("calls in expressions (any use):", sum(use.values()), "covered:", sum(c for u, c in use.items() if u in IMPL))
print("\nmissing, by number of expressions using them:")
for u, c in use.most_common():
    if u not in IMPL:
        print(f"  {c:4} {u:24} {'/'.join(sorted(x[4:] for x in where[u]))}")
