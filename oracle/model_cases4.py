"""Sixth batch of engine-verified cases (milestone M10): table functions left over, LINEST, natural joins, PATH, RANK.EQ, TABLEOF,
COLUMNSTATISTICS, INFO.* metadata, FORMAT edge cases, and the functions the engine only accepts in special places (errors are cases too).

  uv run python oracle/model_cases4.py <port> <catalog> "<path to dax-probe.dll>"
    -> corpus/eval/adventureworks_exprs4.json    (scalars: EVALUATE ROW("v", expr))
       corpus/eval/adventureworks_queries4.json  (full EVALUATE queries: columns, rows, total; or the engine error)
       corpus/eval/adventureworks_info.json      (INFO.* functions: columns, types and rows as the engine returns them)
"""
import json, subprocess, sys, pathlib

port, catalog, probe = sys.argv[1:4]
Y = "'Date'[Year]"
SALES = "SUM(Sales[Extended Amount])"
CTX = {"all": "{x}", "y2019": "CALCULATE({x}, 'Date'[Year] = 2019)", "red": "CALCULATE({x}, Product[Color] = \"Red\")"}
cases = []


def add(expr, ctxs=("all",)):
    for c in ctxs:
        cases.append(CTX[c].format(x=expr))


# --- RANK.EQ (value, column [, order]) ----------------------------------------------------------------------------------
for v in ["539.99", "121.49", "500", "BLANK()", "0", "3578.27"]:
    add(f"RANK.EQ({v}, Product[List Price])", ("all", "red"))
    add(f"RANK.EQ({v}, Product[List Price], ASC)")
    add(f"RANK.EQ({v}, Product[List Price], DESC)")
    add(f"RANK.EQ({v}, Product[List Price], 1)")
    add(f"RANK.EQ({v}, Product[List Price], 0)")
add("RANK.EQ(2019, 'Date'[Year])", ("all", "y2019"))
add("RANK.EQ(\"Red\", Product[Color])")
add("RANK.EQ(\"Red\", Product[Color], ASC)")
add("SUMX(Category, RANK.EQ(Category[Sorting], Category[Sorting]))")
add("SUMX(Category, RANK.EQ(Category[Sorting], Category[Sorting], ASC))")
# --- misc scalar ---------------------------------------------------------------------------------------------------------
cases += ["CUSTOMDATA()", "ISBLANK(CUSTOMDATA())", "LEN(CUSTOMDATA())"]
for ctx in ["{x}", "CALCULATE({x}, Product[Color] = \"Red\")", "CALCULATE({x}, Sales[ResellerKey] = 510)"]:
    for f in ["COUNTROWS(Sales)", "COUNTROWS(Product)", "COUNTROWS(Customer)", "COUNTROWS('Sales Territory')", "COUNTROWS('Sales Order')", "COUNTROWS(Reseller)", "COUNTROWS('Date')"]:
        cases.append(f"CALCULATE({f}, ALLCROSSFILTERED(Product))" if ctx == "{x}" else ctx.format(x=f"CALCULATE({f}, ALLCROSSFILTERED(Product))"))
        cases.append(f"CALCULATE({f}, ALLCROSSFILTERED(Sales))" if ctx == "{x}" else ctx.format(x=f"CALCULATE({f}, ALLCROSSFILTERED(Sales))"))
cases += [
    "CALCULATE(COUNTROWS(Sales), ALLCROSSFILTERED(Customer), Product[Color] = \"Red\")",
    "CALCULATE(COUNTROWS(Sales), Product[Color] = \"Red\", ALLCROSSFILTERED(Product))",
    "CALCULATE(COUNTROWS(Product), ALLCROSSFILTERED(Sales))",
    "CALCULATE(COUNTROWS(Product), Sales[ResellerKey] = 510, ALLCROSSFILTERED(Sales))",
    "CALCULATE(COUNTROWS(Sales), ALLCROSSFILTERED('Sales Territory'))",
    "CALCULATE(COUNTROWS(Sales), 'Sales Territory'[Country] = \"France\", ALLCROSSFILTERED('Sales Territory'))",
]
# --- functions the engine rejects in a plain query (visual calculations, DirectQuery-only, calendars) ---------------------
cases += [
    "RUNNINGSUM([Sales])", "MOVINGAVERAGE([Sales], 2)", "FIRST([Sales])", "LAST([Sales])", "NEXT([Sales])", "PREVIOUS([Sales])", "COLLAPSE([Sales], ROWS)",
    "EXPAND([Sales], ROWS)", "COLLAPSEALL([Sales], ROWS)", "EXPANDALL([Sales], ROWS)", "LOOKUP([Sales], 1)", "LOOKUPWITHTOTALS([Sales], 1)", "RANGE(2)",
    "ISATLEVEL([Sales])",
    "COUNTROWS(TOPNSKIP(3, 1, ALL(Product[Category]), Product[Category], ASC))", "APPROXIMATEDISTINCTCOUNT(Sales[ProductKey])",
    "CALCULATE(MINX(VALUES('Date'[Date]), 'Date'[Date]), STARTOFWEEK('Date'[Date]))", "CALCULATE(SUM(Sales[Extended Amount]), DATESWTD('Date'[Date]))",
    "CALCULATE(SUM(Sales[Extended Amount]), PREVIOUSWEEK('Date'[Date]))", "TOTALWTD(SUM(Sales[Extended Amount]), 'Date'[Date])",
    "COUNTROWS(ROLLUP(Product[Category]))", "COUNTROWS(ROLLUPGROUP(Product[Category]))",
    "COUNTROWS(NONVISUAL(Product))", "NONVISUAL(1)",
    "COUNTROWS(SAMPLEAXISWITHLOCALMINMAX(1, 2, 3))", "COUNTROWS(SAMPLECARTESIANPOINTSBYCOVER(1, 2, 3))",
    "COUNTROWS(COLUMNSTATISTICS())",
    "COUNTROWS(TABLEOF(Sales[Extended Amount]))", "COUNTROWS(TABLEOF([Sales]))", "COUNTROWS(TABLEOF(Category[Category]))",
    "CALCULATE(COUNTROWS(TABLEOF(Product[Color])), Product[Color] = \"Red\")",
    "COUNTROWS(DETAILROWS([Sales]))", "CALCULATE(COUNTROWS(DETAILROWS([Sales])), Product[Color] = \"Red\")",
    "COUNTROWS(DETAILROWS([Sales YTD]))",
    "CALCULATE(COUNTROWS(NATURALINNERJOIN(Product, Sales)), Product[Color] = \"Red\")", "COUNTROWS(NATURALINNERJOIN(Product, Sales))",
    "COUNTROWS(NATURALINNERJOIN(Product, 'Sales Territory'))", "COUNTROWS(NATURALINNERJOIN(Category, Product))",
    "COUNTROWS(NATURALLEFTOUTERJOIN(Category, Product))", "COUNTROWS(NATURALLEFTOUTERJOIN(Product, Category))",
    "COUNTROWS(NATURALLEFTOUTERJOIN(Product, Sales))",
    "COUNTROWS(NATURALLEFTOUTERJOIN(Customer, Sales))", "COUNTROWS(NATURALINNERJOIN(Customer, Sales))",
    "COUNTROWS(NATURALINNERJOIN(Reseller, Sales))", "COUNTROWS(NATURALLEFTOUTERJOIN(Reseller, Sales))",
]
# --- FORMAT leftovers --------------------------------------------------------------------------------------------------------
D = "DATE(2024,3,5) + TIME(14,7,9)"
D2 = "DATE(1999,12,31) + TIME(0,5,0)"
for f in ["General Date", "Short Time", "Long Time", "Medium Time", "Short Date", "Medium Date", "Long Date", "h:mm AM/PM", "hh:mm:ss", "H:mm", "hh:mm tt", "h AM/PM", "hh:mm:ss.fff",
          "yyyy-MM-ddTHH:mm:ss", "ddd", "dddd, MMMM d, yyyy", "MMM d", "yy", "yyyy", "M/d/yy", "m", "mm", "mmm", "mmmm", "dd", "d", "d MMM yyyy HH:mm", "q", "w", "ww", "y", "yyy",
          "ddddd", "dddddd", "ttttt", "AM/PM", "am/pm", "A/P", "a/p", "\"Q\"q yyyy", "MM-dd-yyyy", "yyyyMMdd", "HH:mm:ss.000", "h:m:s", "mm:ss", "dd.MM.yy", "'quoted'",
          "\\Y\\e\\a\\r yyyy", "yyyy \"year\"", "[$-409]yyyy", "hh 'h' mm"]:
    for d in (D, D2):
        cases.append(f"FORMAT({d}, \"{f}\")")
for f in ["General Number", "Currency", "Fixed", "Standard", "Percent", "Scientific", "On/Off", "True/False", "Yes/No", "0.0,,\"M\"", "0.0,\"K\"", "#,##0,", "#,##0.00;(#,##0.00);\"zero\"",
          "0.###", "0.00#", "#.00", ".00", "0.", "#,#", "000,000", "0.0%", "0%", "0.00%%", "#.##E+0", "0.0E-00", "0E+0", "\\$0.00", "\"x\"0.0", "0.0\"x\"", "# ?/?", "#,##0.00 \"EUR\"",
          "@", "@@@", ">", "<", "!0", "*-0", "_(0", "[Red]0", "[Blue]0.0;[Red]-0.0", "00.00;;", ";;;", "0;-0;\"zero\"", "#;(#)", "###-####", "(000) 000-0000", "0.0;-0.0;0", "General", "0 \"units\"", "#\\%"]:
    for n in ("1234567.891", "-1234.5", "0", "0.5", "0.001234", "12", "-0.5", "1E+15", "123456789012", "0.1+0.2"):
        cases.append(f"FORMAT({n}, \"{f}\")")
for s in ["\"abc\"", "\"Hello World\"", "\"\"", "BLANK()", "\"123\""]:
    for f in ["@", "@@@@@@", ">", "<", "@@@;@", "!@", "\"x\"@", ">@@@", "<@@@", "@\\!", "General", "0"]:
        cases.append(f"FORMAT({s}, \"{f}\")")
cases += [
    "FORMAT(1234.5, \"\")", "FORMAT(1234.5, BLANK())", "FORMAT(DATE(2024,3,5), \"\")", "FORMAT(TRUE(), \"\")", "FORMAT(TRUE(), \"0\")", "FORMAT(FALSE(), \"0\")", "FORMAT(TRUE(), \"On/Off\")",
    "FORMAT(FALSE(), \"On/Off\")", "FORMAT(1234.5, \"#,##0\", \"fr-FR\")", "FORMAT(1234.5, \"#,##0.00\", \"de-DE\")", "FORMAT(DATE(2024,3,5), \"dddd\", \"es-ES\")", "FORMAT(DATE(2024,3,5), \"MMMM\", \"fr-FR\")",
    "FORMAT(1234.5, \"Currency\", \"en-GB\")", "FORMAT(0.256, \"Percent\", \"de-DE\")", "FORMAT(DATE(2024,3,5), \"Short Date\", \"en-GB\")", "FORMAT(DATE(2024,3,5), \"Long Date\", \"de-DE\")",
    "FORMAT(1E+20, \"0\")", "FORMAT(1E-10, \"0.0000000000\")", "FORMAT(-0.0001, \"0.00\")", "FORMAT(2.5, \"0\")", "FORMAT(3.5, \"0\")", "FORMAT(-2.5, \"0\")", "FORMAT(0.125, \"0.00\")", "FORMAT(1.005, \"0.00\")",
    "FORMAT(12345.6789, \"0.00\")", "FORMAT(99.995, \"0.00\")", "FORMAT(1/3, \"0.000000000000000000\")", "FORMAT(1234567890123456789, \"#,##0\")", "FORMAT(1234, \"0.0,\")", "FORMAT(1234567, \"0.0,,\")",
    "FORMAT(1234, \"[>1000]0.0,\\K;0\")", "FORMAT(5, \"[=5]\\\"five\\\";0\")",
]
# --- statistics leftovers ------------------------------------------------------------------------------------------------------
for k in ["0.1", "0.25", "0.5", "0.9", "1", "0"]:
    for f in ["PERCENTILE.INC", "PERCENTILE.EXC"]:
        cases.append(f"{f}(Product[List Price], {k})")
        cases.append(f"{f.replace('PERCENTILE', 'PERCENTILEX')}(Product, Product[List Price], {k})")
cases += [
    "MEDIANX(Product, Product[List Price])", "MEDIANX(FILTER(Product, Product[Color] = \"Red\"), Product[Standard Cost])", "MEDIAN(Product[Standard Cost])",
    "GEOMEANX(Product, Product[List Price])", "GEOMEAN(Product[List Price])", "PRODUCTX(FILTER(Product, Product[Sorting] = 1), 1 + Product[Standard Cost] / 1000)",
    "STDEVX.S(Product, Product[List Price])", "STDEVX.P(Product, Product[List Price])", "VARX.S(Product, Product[List Price])", "VARX.P(Product, Product[List Price])",
    "STDEV.S(Product[Standard Cost])", "VAR.P(Product[Standard Cost])", "CONFIDENCE.NORM(0.05, 3, 100)", "CONFIDENCE.T(0.05, 3, 100)", "CONFIDENCE.T(0.05, 3, 1)", "T.INV(0.95, 10)", "T.INV.2T(0.05, 10)", "T.DIST(1.5, 10, TRUE)", "T.DIST.RT(1.5, 10)", "T.DIST.2T(1.5, 10)",
    "MEDIANX(Category, Category[Sorting])", "MEDIANX(FILTER(Product, FALSE()), Product[List Price])", "PERCENTILEX.INC(FILTER(Product, FALSE()), Product[List Price], 0.5)",
    "SUMX(VALUES(Product[Category]), MEDIANX(FILTER(Product, Product[Category] = EARLIER(Product[Category])), Product[List Price]))",
    "SUMX(VALUES(Product[Category]), CALCULATE(MEDIAN(Product[List Price])))",
    "SUMX(VALUES(Product[Category]), CALCULATE(PERCENTILE.INC(Product[List Price], 0.9)))",
    "AVERAGEX(VALUES(Product[Category]), CALCULATE(STDEV.S(Product[List Price])))",
]

# --- queries (tables) ------------------------------------------------------------------------------------------------------------
E = 'DEFINE TABLE E = DATATABLE("id", INTEGER, "pid", INTEGER, "n", STRING, {{1,BLANK(),"a"},{2,1,"b"},{3,2,"c"},{4,1,"d"},{5,4,"e"},{6,BLANK(),"f"},{7,6,"g"}}) '
ES = 'DEFINE TABLE E = DATATABLE("id", STRING, "pid", STRING, {{"x",BLANK()},{"y","x"},{"z","y"},{"w",BLANK()}}) '
queries = [
    # PATH family
    E + 'EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]))',
    E + 'EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]), "len", PATHLENGTH(PATH(E[id], E[pid])))',
    E + 'EVALUATE ADDCOLUMNS(E, "i1", PATHITEM(PATH(E[id], E[pid]), 1), "i2", PATHITEM(PATH(E[id], E[pid]), 2), "i3", PATHITEM(PATH(E[id], E[pid]), 3), "i9", PATHITEM(PATH(E[id], E[pid]), 9))',
    E + 'EVALUATE ADDCOLUMNS(E, "t1", PATHITEM(PATH(E[id], E[pid]), 2, TEXT), "t2", PATHITEM(PATH(E[id], E[pid]), 2, INTEGER), "r1", PATHITEMREVERSE(PATH(E[id], E[pid]), 1), "r2", PATHITEMREVERSE(PATH(E[id], E[pid]), 2))',
    E + 'EVALUATE ADDCOLUMNS(E, "c1", PATHCONTAINS(PATH(E[id], E[pid]), 1), "c4", PATHCONTAINS(PATH(E[id], E[pid]), 4), "c6", PATHCONTAINS(PATH(E[id], E[pid]), "6"))',
    E + 'EVALUATE ADDCOLUMNS(E, "nm", LOOKUPVALUE(E[n], E[id], PATHITEM(PATH(E[id], E[pid]), 1, INTEGER)))',
    ES + 'EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]), "l", PATHLENGTH(PATH(E[id], E[pid])))',
    'DEFINE TABLE E = DATATABLE("id", INTEGER, "pid", INTEGER, {{1,2},{2,1}}) EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]))',
    'DEFINE TABLE E = DATATABLE("id", INTEGER, "pid", INTEGER, {{1,1}}) EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]))',
    'DEFINE TABLE E = DATATABLE("id", INTEGER, "pid", INTEGER, {{1,BLANK()},{1,BLANK()}}) EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]))',
    'DEFINE TABLE E = DATATABLE("id", INTEGER, "pid", INTEGER, {{1,BLANK()},{2,9}}) EVALUATE ADDCOLUMNS(E, "p", PATH(E[id], E[pid]))',
    'EVALUATE ADDCOLUMNS(Category, "p", PATH(Category[Sorting], Category[Sorting]))',
    'EVALUATE ROW("p", PATH(1, 2))',
    'EVALUATE ROW("a", PATHLENGTH("1|2|3"), "b", PATHITEM("1|2|3", 2), "c", PATHITEM("1|2|3", 2, INTEGER), "d", PATHITEMREVERSE("1|2|3", 1), "e", PATHCONTAINS("1|2|3", 2), "f", PATHCONTAINS("1|2|3", 4), "g", PATHITEM("1|2|3", 0), "h", PATHITEM("1|2|3", 4), "i", PATHLENGTH(""), "j", PATHITEM("a|b", 1), "k", PATHITEM("a|b", 1, INTEGER))',
    # LINEST / LINESTX
    "EVALUATE LINEST(Product[List Price], Product[Standard Cost])",
    "EVALUATE LINEST(Product[List Price], Product[Standard Cost], Product[Sorting])",
    "EVALUATE LINEST(Product[List Price], Product[Standard Cost], FALSE)",
    "EVALUATE LINEST(Product[List Price], Product[Standard Cost], TRUE)",
    "EVALUATE LINEST(Product[List Price], Product[Standard Cost], Product[Sorting], FALSE)",
    "EVALUATE LINEST(Product[List Price], Product[Standard Cost], 0)",
    "EVALUATE CALCULATETABLE(LINEST(Product[List Price], Product[Standard Cost]), Product[Color] = \"Red\")",
    "EVALUATE CALCULATETABLE(LINEST(Product[List Price], Product[Standard Cost]), Product[Category] = \"Bikes\")",
    "EVALUATE CALCULATETABLE(LINEST(Product[List Price], Product[Standard Cost], Product[Sorting]), Product[Category] <> \"Bikes\")",
    "EVALUATE CALCULATETABLE(LINEST(Product[List Price], Product[Standard Cost]), Product[Color] = \"Red\", Product[Category] = \"Bikes\")",
    "EVALUATE LINEST(Customer[CustomerKey], Customer[CustomerKey])",
    "EVALUATE LINEST(Customer[Customer], Customer[CustomerKey])",
    "EVALUATE LINESTX(Product, Product[List Price], Product[Standard Cost])",
    "EVALUATE LINESTX(Product, Product[List Price], Product[Standard Cost], Product[Sorting], FALSE)",
    "EVALUATE LINESTX(FILTER(Product, Product[Color] = \"Red\"), Product[List Price], Product[Standard Cost])",
    "EVALUATE LINESTX(FILTER(Product, Product[Color] = \"Red\"), Product[List Price], Product[Standard Cost], Product[Standard Cost] ^ 2)",
    "EVALUATE LINESTX(Product, Product[List Price], LN(1 + Product[Standard Cost]))",
    "EVALUATE LINESTX(Product, Product[List Price], Product[Standard Cost] * 2)",
    "EVALUATE LINESTX(Product, Product[List Price], Product[Standard Cost], Product[Standard Cost] * 2)",
    "EVALUATE LINESTX(ADDCOLUMNS(VALUES('Date'[Year]), \"s\", CALCULATE(" + SALES + ")), [s], 'Date'[Year])",
    "EVALUATE LINESTX(ADDCOLUMNS(VALUES('Date'[Year]), \"s\", CALCULATE(" + SALES + ")), [s], 'Date'[Year], FALSE)",
    "EVALUATE LINESTX(ADDCOLUMNS(VALUES(Product[Category]), \"s\", CALCULATE(" + SALES + "), \"q\", CALCULATE(SUM(Sales[Order Quantity (base)]))), [s], [q])",
    "EVALUATE LINESTX(ADDCOLUMNS(VALUES(Product[Category]), \"s\", CALCULATE(" + SALES + "), \"q\", CALCULATE(SUM(Sales[Order Quantity (base)]))), [s], [q], 1)",
    "EVALUATE LINESTX(ROW(\"a\", 1), 1, 2)",
    "EVALUATE LINESTX(Product, 1, 2)",
    "EVALUATE LINESTX(Product, Product[List Price], 3)",
    "EVALUATE LINESTX(Product, Product[List Price], Product[Standard Cost], BLANK())",
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{1,1},{2,2},{3,3}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{1,1},{2,2.5},{3,3},{4,5}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{1,1},{2,2.5},{3,3},{4,5}}) EVALUATE LINEST(T[y],T[x],FALSE)',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{1,1},{2,2}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{1,1}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{1,1},{2,1},{3,1}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{1,1},{2,BLANK()},{3,3},{5,4}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{1,1},{BLANK(),2},{3,3},{5,4}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,"z",DOUBLE,{{1,1,2},{2,2,4},{3,3,6},{4,5,10}}) EVALUATE LINEST(T[y],T[x],T[z])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,"z",DOUBLE,{{1,1,3},{2,2,1},{3,3,4},{4,5,1},{6,7,5}}) EVALUATE LINEST(T[y],T[x],T[z])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,"z",DOUBLE,{{1,1,3},{2,2,1},{3,3,4},{4,5,1},{6,7,5}}) EVALUATE LINEST(T[y],T[x],T[z],FALSE)',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{2,1},{4,2},{6,3},{8,4}}) EVALUATE LINEST(T[y],T[x],FALSE)',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{5,1},{5,2},{5,3},{5,4}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{{0,0},{0,0}}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",DOUBLE,"x",DOUBLE,{}) EVALUATE LINEST(T[y],T[x])',
    'DEFINE TABLE T = DATATABLE("y",STRING,"x",DOUBLE,{{"a",1},{"b",2}}) EVALUATE LINEST(T[y],T[x])',
    # natural joins
    "EVALUATE TOPN(5, NATURALINNERJOIN(Category, Product), Product[ProductKey])",
    "EVALUATE NATURALINNERJOIN(SUMMARIZE(Product, Product[Category]), SUMMARIZE(Product, Product[Category], Product[Color]))",
    "EVALUATE NATURALINNERJOIN(SUMMARIZE(Product, Product[Category], Product[Color]), SUMMARIZE(Product, Product[Category]))",
    "EVALUATE NATURALINNERJOIN(SUMMARIZE(Product, Product[Category], Product[Color]), SUMMARIZE(Product, Product[Color], Product[Model]))",
    "EVALUATE NATURALINNERJOIN(SUMMARIZE(Product, Product[Category]), FILTER(SUMMARIZE(Product, Product[Category], Product[Color]), Product[Color] = \"Red\"))",
    "EVALUATE NATURALLEFTOUTERJOIN(SUMMARIZE(Product, Product[Category]), FILTER(SUMMARIZE(Product, Product[Category], Product[Color]), Product[Color] = \"Red\"))",
    "EVALUATE NATURALLEFTOUTERJOIN(SUMMARIZE(Product, Product[Category]), FILTER(SUMMARIZE(Product, Product[Category], Product[Color]), Product[Color] = \"Green\"))",
    "EVALUATE NATURALLEFTOUTERJOIN(SUMMARIZE(Product, Product[Category], Product[Color]), FILTER(SUMMARIZE(Product, Product[Category]), Product[Category] = \"Bikes\"))",
    "EVALUATE NATURALLEFTOUTERJOIN(VALUES(Product[Color]), SUMMARIZECOLUMNS(Product[Color], \"s\", " + SALES + "))",
    "EVALUATE NATURALINNERJOIN(VALUES(Product[Color]), SUMMARIZECOLUMNS(Product[Color], \"s\", " + SALES + "))",
    "EVALUATE NATURALINNERJOIN(SUMMARIZECOLUMNS(Product[Color], \"s\", " + SALES + "), SUMMARIZECOLUMNS(Product[Color], \"q\", SUM(Sales[Order Quantity (base)])))",
    "EVALUATE NATURALLEFTOUTERJOIN(SUMMARIZECOLUMNS(Product[Color], \"s\", " + SALES + "), SUMMARIZECOLUMNS(Product[Color], Product[Category], \"q\", SUM(Sales[Order Quantity (base)])))",
    "EVALUATE NATURALINNERJOIN(SUMMARIZECOLUMNS(Product[Color], Product[Category], \"s\", " + SALES + "), SUMMARIZECOLUMNS(Product[Color], Product[Category], \"q\", SUM(Sales[Order Quantity (base)])))",
    "EVALUATE NATURALINNERJOIN(SUMMARIZE(Product, Product[Category]), SUMMARIZE(Customer, Customer[Country-Region]))",
    "EVALUATE NATURALINNERJOIN(SELECTCOLUMNS(Product, \"ProductKey\", Product[ProductKey]), SELECTCOLUMNS(Sales, \"ProductKey\", Sales[ProductKey]))",
    "EVALUATE NATURALLEFTOUTERJOIN(Category, SELECTCOLUMNS(FILTER(Product, Product[Color] = \"Red\"), \"Category\", Product[Category]))",
    "EVALUATE NATURALINNERJOIN(Category, Customer)",
    "EVALUATE ROW(\"n\", COUNTROWS(NATURALINNERJOIN(Category, Product)))",
    # SUBSTITUTEWITHINDEX
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], \"s\", " + SALES + "), \"ix\", SUMMARIZE(Product, Product[Category]), Product[Category], ASC)",
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], \"s\", " + SALES + "), \"ix\", SUMMARIZE(Product, Product[Category]), Product[Category], DESC)",
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], Product[Color], \"s\", " + SALES + "), \"ix\", SUMMARIZE(Product, Product[Category]), Product[Category], ASC)",
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], \"s\", " + SALES + "), \"ix\", SUMMARIZECOLUMNS(Product[Category], \"t\", " + SALES + "), [t], DESC)",
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], \"s\", " + SALES + "), \"ix\", SUMMARIZECOLUMNS(Product[Category], \"t\", " + SALES + "), [t], ASC, Product[Category], DESC)",
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], Product[Color], \"s\", " + SALES + "), \"ix\", SUMMARIZE(Product, Product[Category], Product[Color]), Product[Category], ASC, Product[Color], DESC)",
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], \"s\", " + SALES + "), \"ix\", FILTER(SUMMARIZE(Product, Product[Category]), Product[Category] <> \"Bikes\"), Product[Category], ASC)",
    "EVALUATE SUBSTITUTEWITHINDEX(VALUES('Date'[Year]), \"ix\", ALL('Date'[Year]), 'Date'[Year])",
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], \"s\", " + SALES + "), \"ix\", SUMMARIZE(Product, Product[Category]))",
    "EVALUATE SUBSTITUTEWITHINDEX(SUMMARIZECOLUMNS(Product[Category], \"s\", " + SALES + "), \"ix\", SUMMARIZE(Product, Product[Category]), Product[Category])",
    # TABLEOF / DETAILROWS / COLUMNSTATISTICS
    "EVALUATE TABLEOF(Category[Category])",
    "EVALUATE CALCULATETABLE(TABLEOF(Category[Category]), Category[Category] = \"Bikes\")",
    "EVALUATE TABLEOF(Product[Color])",
    "EVALUATE TOPN(3, TABLEOF([Sales]), Sales[SalesOrderLineKey])",
    "EVALUATE CALCULATETABLE(TOPN(3, TABLEOF([Sales]), Sales[SalesOrderLineKey]), Product[Color] = \"Red\")",
    "EVALUATE CALCULATETABLE(TOPN(3, DETAILROWS([Sales]), Sales[SalesOrderLineKey]), Product[Color] = \"Red\")",
    "EVALUATE TOPN(3, DETAILROWS([Sales]), Sales[SalesOrderLineKey])",
    "EVALUATE TOPN(3, DETAILROWS([Orders]), Sales[SalesOrderLineKey])",
    "EVALUATE COLUMNSTATISTICS()",
    # NONVISUAL / ROLLUPISSUBTOTAL / MATCHBY
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], NONVISUAL(Product[Color] = \"Red\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], NONVISUAL(Product[Category] = \"Bikes\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], NONVISUAL(Product[Category] IN {\"Bikes\", \"Clothing\"}), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], NONVISUAL(TREATAS({\"Bikes\"}, Product[Category])), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], NONVISUAL(FILTER(ALL(Product[Color]), Product[Color] = \"Red\")), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], FILTER(ALL(Product[Color]), Product[Color] = \"Red\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], TREATAS({\"Red\"}, Product[Color]), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Product[Category], \"isT\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Product[Category], \"isT\"), ROLLUPADDISSUBTOTAL(Product[Color], \"isC\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(ROLLUPGROUP(Product[Category], Product[Color]), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(ROLLUPGROUP(Product[Category], Product[Color]), \"isT\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], ROLLUPADDISSUBTOTAL(Product[Color], \"isC\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Product[Category], \"isT\", 1), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Product[Category], \"isT\"), \"s\", " + SALES + ", \"f\", IF(ISSUBTOTAL(Product[Category]), 1, 0))",
    "EVALUATE SUMMARIZECOLUMNS(ROLLUPADDISSUBTOTAL(Product[Category], \"isT\"), ROLLUPADDISSUBTOTAL(Product[Color], \"isC\"), \"s\", " + SALES + ", \"f\", ISSUBTOTAL(Product[Color]))",
    "EVALUATE SUMMARIZE(Sales, ROLLUPGROUP(Product[Category], Product[Color]), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZE(Sales, Product[Category], ROLLUP(Product[Color], 'Date'[Year]), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZE(Sales, ROLLUP(Product[Category], Product[Color]), \"s\", " + SALES + ", \"a\", ISSUBTOTAL(Product[Category]), \"b\", ISSUBTOTAL(Product[Color]))",
    "EVALUATE SUMMARIZE(Sales, ROLLUPADDISSUBTOTAL(Product[Category], \"isT\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZE(Sales, ROLLUPADDISSUBTOTAL(Product[Category], \"isT\", ROLLUPISSUBTOTAL(Product[Category])), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZE(Sales, Product[Category], ROLLUPADDISSUBTOTAL(Product[Color], \"isC\"), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZE(Sales, Product[Category], ROLLUPGROUP(Product[Color], 'Date'[Year]), \"s\", " + SALES + ")",
    "EVALUATE ADDCOLUMNS(SUMMARIZE(Sales, Product[Category]), \"r\", RANK(DENSE, ALL(Product[Category]), ORDERBY(" + SALES + ", DESC), , , MATCHBY(Product[Category])))",
    "EVALUATE ADDCOLUMNS(SUMMARIZE(Sales, Product[Category]), \"r\", ROWNUMBER(ALL(Product[Category]), ORDERBY(Product[Category], DESC), , , MATCHBY(Product[Category])))",
    "EVALUATE ADDCOLUMNS(SUMMARIZE(Sales, 'Date'[Year]), \"p\", CALCULATE(" + SALES + ", OFFSET(-1, ALL('Date'[Year]), ORDERBY('Date'[Year], ASC), , , MATCHBY('Date'[Year]))))",
    "EVALUATE ADDCOLUMNS(SUMMARIZE(Sales, 'Date'[Year]), \"p\", CALCULATE(" + SALES + ", OFFSET(-1, ALL('Date'[Year]), ORDERBY('Date'[Year], ASC), PARTITIONBY(), MATCHBY('Date'[Year]))))",
    "EVALUATE ADDCOLUMNS(SUMMARIZE(Sales, 'Date'[Year]), \"p\", CALCULATE(" + SALES + ", WINDOW(1, ABS, 0, REL, ALL('Date'[Year]), ORDERBY('Date'[Year], ASC), , , MATCHBY('Date'[Year]))))",
    "EVALUATE ADDCOLUMNS(SUMMARIZE(Sales, 'Date'[Year]), \"p\", CALCULATE(" + SALES + ", INDEX(1, ALL('Date'[Year]), ORDERBY('Date'[Year], ASC), , , MATCHBY('Date'[Year]))))",
    # table functions: GENERATEALL, CURRENTGROUP, GROUPBY, SUMMARIZE variants, TREATAS, TOPN
    "EVALUATE GENERATEALL(VALUES(Product[Category]), FILTER(VALUES(Product[Color]), Product[Color] = \"Red\"))",
    "EVALUATE GENERATE(VALUES(Product[Category]), FILTER(VALUES(Product[Color]), Product[Color] = \"Red\"))",
    "EVALUATE GENERATEALL(VALUES(Product[Category]), TOPN(1, SUMMARIZE(Sales, Product[Color]), CALCULATE(" + SALES + "), DESC))",
    "EVALUATE GENERATEALL(VALUES('Date'[Year]), ROW(\"s\", CALCULATE(" + SALES + ")))",
    "EVALUATE GENERATEALL(FILTER(VALUES('Date'[Year]), 'Date'[Year] > 2018), FILTER(VALUES(Product[Category]), CALCULATE(" + SALES + ") > 1000000))",
    "EVALUATE GROUPBY(Product, Product[Category], \"n\", COUNTX(CURRENTGROUP(), 1))",
    "EVALUATE GROUPBY(Product, Product[Category], Product[Color], \"n\", COUNTX(CURRENTGROUP(), 1), \"m\", MAXX(CURRENTGROUP(), Product[List Price]))",
    "EVALUATE GROUPBY(Product, Product[Category], \"avg\", AVERAGEX(CURRENTGROUP(), Product[List Price]), \"s\", SUMX(CURRENTGROUP(), Product[Standard Cost]))",
    "EVALUATE GROUPBY(SUMMARIZE(Sales, Product[Category], 'Date'[Year]), Product[Category], \"t\", SUMX(CURRENTGROUP(), 'Date'[Year]))",
    "EVALUATE GROUPBY(ADDCOLUMNS(SUMMARIZE(Sales, Product[Category], 'Date'[Year]), \"s\", " + SALES + "), Product[Category], \"t\", SUMX(CURRENTGROUP(), [s]), \"mx\", MAXX(CURRENTGROUP(), [s]))",
    "EVALUATE GROUPBY(Product, \"n\", COUNTX(CURRENTGROUP(), 1))",
    "EVALUATE GROUPBY(Product, Product[Category], \"x\", CONCATENATEX(CURRENTGROUP(), Product[Color], \",\", Product[Color]))",
    "EVALUATE GROUPBY(FILTER(Product, Product[List Price] > 1000), Product[Category], \"n\", COUNTX(CURRENTGROUP(), 1))",
    "EVALUATE ADDCOLUMNS(VALUES(Product[Category]), \"c\", COUNTROWS(FILTER(Product, Product[Category] = EARLIER(Product[Category]))))",
    "EVALUATE SUMMARIZE(FILTER(Sales, Sales[Order Quantity (base)] > 3), Product[Category], \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZE(Product, Product[Category], \"n\", COUNTROWS(Product))",
    "EVALUATE SUMMARIZE(Product, Product[Category], Product[Color])",
    "EVALUATE SUMMARIZE(Sales, Product[Category], Customer[Country-Region], \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZE(Sales, Product[Category], 'Date'[Year], \"s\", " + SALES + ", \"q\", SUM(Sales[Order Quantity (base)]))",
    "EVALUATE SUMMARIZE(Sales, Product[Category], \"s\", " + SALES + ", \"t\", CALCULATE(" + SALES + ", ALL(Product[Category])))",
    "EVALUATE SUMMARIZE(ADDCOLUMNS(Product, \"big\", Product[List Price] > 1000), Product[Category], [big])",
    "EVALUATE SUMMARIZE(SELECTCOLUMNS(Product, \"c\", Product[Category], \"p\", Product[List Price]), [c], \"m\", MAXX(CURRENTGROUP(), [p]))",
    "EVALUATE SUMMARIZE(VALUES(Product[Category]), Product[Category])",
    "EVALUATE SUMMARIZE(ALL(Product[Category], Product[Color]), Product[Category])",
    "EVALUATE SUMMARIZE(CROSSJOIN(VALUES(Product[Category]), VALUES('Date'[Year])), Product[Category], 'Date'[Year])",
    "EVALUATE SUMMARIZE(Category, Category[Category], \"n\", COUNTROWS(RELATEDTABLE(Product)))",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], 'Date'[Year], \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], FILTER(ALL('Date'[Year]), 'Date'[Year] > 2018), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], 'Date'[Year] = 2019, \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], KEEPFILTERS(FILTER(ALL(Product[Color]), Product[Color] = \"Red\")), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], IGNORE(" + SALES + "), \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], \"s\", IGNORE(" + SALES + "))",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], \"s\", IGNORE(" + SALES + "), \"q\", SUM(Sales[Order Quantity (base)]))",
    "EVALUATE SUMMARIZECOLUMNS(\"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], Customer[Country-Region], \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], Reseller[Business Type], \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], 'Sales Territory'[Country], 'Date'[Year], \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], Product[Sorting], \"s\", " + SALES + ")",
    "EVALUATE SUMMARIZECOLUMNS(Product[Category], Category[Category], \"s\", " + SALES + ")",
    "EVALUATE TREATAS({(\"Red\", \"Bikes\")}, Product[Color], Product[Category])",
    "EVALUATE SUMMARIZECOLUMNS('Date'[Year], TREATAS({(\"Red\", \"Bikes\"), (\"Blue\", \"Clothing\")}, Product[Color], Product[Category]), \"s\", " + SALES + ")",
    "EVALUATE CALCULATETABLE(SUMMARIZECOLUMNS('Date'[Year], \"s\", " + SALES + "), TREATAS({(\"Red\", \"Bikes\"), (\"Blue\", \"Clothing\")}, Product[Color], Product[Category]))",
    "EVALUATE CALCULATETABLE(SUMMARIZECOLUMNS('Date'[Year], \"s\", " + SALES + "), TREATAS({\"Bikes\", \"Clothing\"}, Product[Category]), TREATAS({\"Red\"}, Product[Color]))",
    "EVALUATE ROW(\"s\", CALCULATE(" + SALES + ", TREATAS({(\"Red\", \"Bikes\"), (\"Blue\", \"Clothing\")}, Product[Color], Product[Category])))",
    "EVALUATE ROW(\"s\", CALCULATE(" + SALES + ", TREATAS(SUMMARIZE(Product, Product[Color], Product[Category]), Product[Color], Product[Category])))",
    "EVALUATE ROW(\"s\", CALCULATE(" + SALES + ", TREATAS({1, 2}, 'Date'[Month Number])))",
    "EVALUATE TOPN(2, SUMMARIZE(Sales, Product[Category], Product[Color]), CALCULATE(" + SALES + "), DESC, Product[Color], ASC)",
    "EVALUATE TOPN(3, ALL(Product[Category], Product[Color]), Product[Color], DESC, Product[Category], ASC)",
    "EVALUATE TOPN(0, ALL(Product[Category]), Product[Category])",
    "EVALUATE TOPN(-1, ALL(Product[Category]), Product[Category])",
    "EVALUATE TOPN(2, VALUES(Product[Category]), Product[Category], 1)",
    "EVALUATE TOPN(2, VALUES(Product[Category]), Product[Category], 0)",
    "EVALUATE TOPN(2, VALUES(Product[Category]), Product[Category], TRUE)",
    "EVALUATE TOPN(100, VALUES(Product[Category]), Product[Category], ASC)",
    "EVALUATE TOPN(1.5, VALUES(Product[Category]), Product[Category], ASC)",
    "EVALUATE TOPN(\"2\", VALUES(Product[Category]), Product[Category], ASC)",
    "EVALUATE TOPN(2, SUMMARIZE(Sales, Product[Category]), " + SALES + ", ASC)",
    "EVALUATE TOPN(2, ADDCOLUMNS(VALUES(Product[Category]), \"s\", " + SALES + "), [s], ASC, Product[Category], ASC)",
    "EVALUATE TOPN(2, ADDCOLUMNS(VALUES(Product[Category]), \"s\", " + SALES + "), [s])",
]
queries = list(dict.fromkeys(queries))

# --- INFO.* ------------------------------------------------------------------------------------------------------------------------------
INFO = sorted(json.load(open(pathlib.Path(__file__).resolve().parent.parent / "corpus" / "eval" / "engine_functions.json", encoding="utf-8")) and
              [r["[n]"] for r in json.load(open(pathlib.Path(__file__).resolve().parent.parent / "corpus" / "eval" / "engine_functions.json", encoding="utf-8")) if r["[n]"].startswith("INFO.")])


def run(dax):
    r = subprocess.run(["dotnet", probe, port, catalog, dax], capture_output=True, text=True, timeout=120)
    if r.returncode or not r.stdout.strip().startswith("["):
        for l in (r.stderr or r.stdout).splitlines():
            if "Exception" in l or l.startswith("Query"):
                return None, l.split("Exception:")[-1].strip()[:300]
        return None, (r.stderr or r.stdout).strip()[-300:]
    return json.loads(r.stdout), None


if __name__ == "__main__":
    dst = pathlib.Path(__file__).resolve().parent.parent / "corpus" / "eval"
    meta = {"engine": "Power BI Desktop 2.158 AS (dax-probe), AdventureWorks Sales"}
    out = []
    for e in cases:
        rows, err = run(f'EVALUATE ROW("v", {e})')
        out.append({"expr": e, "error": err} if err else {"expr": e, "value": rows[0].get("[v]")})
    (dst / "adventureworks_exprs4.json").write_text(json.dumps({**meta, "cases": out}, ensure_ascii=False, indent=1), encoding="utf-8")
    print(len(out), "scalar cases,", sum("error" in o for o in out), "engine errors")
    qout = []
    for q in queries:
        rows, err = run(q)
        if err:
            qout.append({"query": q, "error": err})
            continue
        cols = list(rows[0].keys()) if rows else []
        qout.append({"query": q, "columns": cols, "rows": [[r[c] for c in cols] for r in rows[:2000]], "total": len(rows)})
    (dst / "adventureworks_queries4.json").write_text(json.dumps({**meta, "cases": qout}, ensure_ascii=False, indent=1), encoding="utf-8")
    print(len(qout), "queries,", sum("error" in o for o in qout), "engine errors")
