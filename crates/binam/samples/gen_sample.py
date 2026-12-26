"""Generates samples/ventas.binam.json: a small deterministic sales model + a two-page report for Binam Data.
Run from anywhere:  python gen_sample.py"""
import json, random, datetime, pathlib

random.seed(2026)
D = datetime.date

productos = []
cats = {"Bicicletas": ["Montaña", "Ruta", "Urbana"], "Accesorios": ["Cascos", "Luces", "Candados"], "Ropa": ["Guantes", "Maillots", "Chaquetas"]}
pid = 1
for cat, subs in cats.items():
    for sub in subs:
        for k in range(1, 5):
            price = {"Bicicletas": random.uniform(450, 2400), "Accesorios": random.uniform(12, 90), "Ropa": random.uniform(20, 140)}[cat]
            productos.append((pid, f"{sub} {k}", cat, sub, round(price, 2), round(price * random.uniform(0.45, 0.7), 2)))
            pid += 1

paises = {"España": ["Madrid", "Barcelona", "Valencia"], "México": ["CDMX", "Guadalajara", "Monterrey"], "Argentina": ["Buenos Aires", "Córdoba", "Rosario"], "Chile": ["Santiago", "Valparaíso"]}
segmentos = ["Particular", "Empresa", "Tienda"]
clientes = []
cid = 1
for pais, ciudades in paises.items():
    for ciudad in ciudades:
        for _ in range(9):
            clientes.append((cid, f"Cliente {cid:03d}", pais, ciudad, random.choice(segmentos)))
            cid += 1

meses = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"]
calendario = []
d = D(2023, 1, 1)
while d <= D(2024, 12, 31):
    calendario.append((d, d.year, d.month, meses[d.month - 1], f"T{(d.month - 1) // 3 + 1}", f"{d.year}-{d.month:02d}"))
    d += datetime.timedelta(days=1)

ventas = []
for vid in range(1, 4201):
    day = random.choice(calendario)[0]
    # mild seasonality and growth in 2024
    if random.random() < 0.25 and day.year == 2023:
        day = day.replace(year=2024) if not (day.month == 2 and day.day == 29) else day
    prod = random.choice(productos)
    qty = random.choice([1, 1, 1, 2, 2, 3, 4, 6]) if prod[2] != "Bicicletas" else random.choice([1, 1, 1, 2])
    ventas.append((vid, day, prod[0], random.choice(clientes)[0], qty, random.choice([0, 0, 0, 0.05, 0.1, 0.15])))


def col(name, values, dtype):
    return {"name": name, "dtype": dtype, "values": values}


def dates(vs):
    return [{"date": v.isoformat() + "T00:00:00"} for v in vs]


tables = {
    "Productos": {"columns": [col("ProductoID", [p[0] for p in productos], "number"), col("Producto", [p[1] for p in productos], "string"), col("Categoria", [p[2] for p in productos], "string"),
                              col("Subcategoria", [p[3] for p in productos], "string"), col("Precio", [p[4] for p in productos], "number"), col("Costo", [p[5] for p in productos], "number")]},
    "Clientes": {"columns": [col("ClienteID", [c[0] for c in clientes], "number"), col("Cliente", [c[1] for c in clientes], "string"), col("Pais", [c[2] for c in clientes], "string"),
                             col("Ciudad", [c[3] for c in clientes], "string"), col("Segmento", [c[4] for c in clientes], "string")]},
    "Calendario": {"columns": [col("Fecha", dates([c[0] for c in calendario]), "datetime"), col("Año", [c[1] for c in calendario], "number"), col("MesNumero", [c[2] for c in calendario], "number"),
                               col("Mes", [c[3] for c in calendario], "string"), col("Trimestre", [c[4] for c in calendario], "string"), col("AñoMes", [c[5] for c in calendario], "string")]},
    "Ventas": {"columns": [col("VentaID", [v[0] for v in ventas], "number"), col("Fecha", dates([v[1] for v in ventas]), "datetime"), col("ProductoID", [v[2] for v in ventas], "number"),
                           col("ClienteID", [v[3] for v in ventas], "number"), col("Cantidad", [v[4] for v in ventas], "number"), col("Descuento", [v[5] for v in ventas], "number")]},
}
rels = [
    {"from": ["Ventas", "ProductoID"], "to": ["Productos", "ProductoID"], "active": True, "both": False},
    {"from": ["Ventas", "ClienteID"], "to": ["Clientes", "ClienteID"], "active": True, "both": False},
    {"from": ["Ventas", "Fecha"], "to": ["Calendario", "Fecha"], "active": True, "both": False},
]
measures = {
    "Ventas": {"home": "Ventas", "expression": "SUMX(Ventas, RELATED(Productos[Precio]) * Ventas[Cantidad] * (1 - Ventas[Descuento]))"},
    "Costo": {"home": "Ventas", "expression": "SUMX(Ventas, RELATED(Productos[Costo]) * Ventas[Cantidad])"},
    "Margen": {"home": "Ventas", "expression": "[Ventas] - [Costo]"},
    "Margen %": {"home": "Ventas", "expression": "DIVIDE([Margen], [Ventas])"},
    "Unidades": {"home": "Ventas", "expression": "SUM(Ventas[Cantidad])"},
    "Pedidos": {"home": "Ventas", "expression": "COUNTROWS(Ventas)"},
    "Clientes activos": {"home": "Ventas", "expression": "DISTINCTCOUNT(Ventas[ClienteID])"},
    "Ventas año anterior": {"home": "Ventas", "expression": "CALCULATE([Ventas], SAMEPERIODLASTYEAR(Calendario[Fecha]))"},
    "Crecimiento %": {"home": "Ventas", "expression": "DIVIDE([Ventas] - [Ventas año anterior], [Ventas año anterior])"},
    "Margen vs promedio": {"home": "Ventas", "expression": "[Margen] - CALCULATE([Margen], ALL(Productos)) / COUNTROWS(ALL(Productos[Subcategoria]))"},
}


WELLS = ("groups", "series", "values", "y2", "x", "y", "size", "target", "tooltips")


def v(i, kind, title, px, py, pw, ph, fmt=None, **wells):
    """One visual of the Binam Data contract: {id, type, x, y, w, h, fields:{well:[...]}, format:{section:{prop:value}}, filters, interactions}.
    Column wells take (table, column) pairs, value wells take measure names."""
    fields = {k: [] for k in ("groups", "series", "values")}
    for k, items in wells.items():
        assert k in WELLS, k
        fields[k] = [m(it) if isinstance(it, str) else {"table": it[0], "column": it[1]} for it in items]
    fm = {"title": {"text": title}}
    for sec, props in (fmt or {}).items():
        fm[sec] = {**fm.get(sec, {}), **props}
    return {"id": i, "type": kind, "x": px, "y": py, "w": pw, "h": ph, "fields": fields, "format": fm, "filters": [], "interactions": {}}


def m(name):
    return {"type": "measure", "name": name}


def gallery():
    """Every visual type with real data, packed left to right on a 20-column page."""
    P, C, CAL = "Productos", "Clientes", "Calendario"
    spec = [
        # (id, type, title, w, h, format, wells)
        ("g1", "slicer", "Lista", 4, 6, {}, dict(groups=[(P, "Categoria")])),
        ("g2", "slicer", "Desplegable", 4, 3, {"slicer": {"style": "dropdown"}}, dict(groups=[(C, "Pais")])),
        ("g3", "slicer", "Mosaicos", 4, 3, {"slicer": {"style": "tiles"}}, dict(groups=[(C, "Segmento")])),
        ("g4", "slicer", "Entre: fechas", 4, 4, {"slicer": {"style": "between"}}, dict(groups=[(CAL, "Fecha")])),
        ("g5", "slicer", "Entre: años", 4, 3, {"slicer": {"style": "between"}}, dict(groups=[(CAL, "Año")])),
        ("g6", "card", "Tarjeta", 4, 4, {"numbers": {"num": "compact"}}, dict(values=["Ventas"])),
        ("g7", "kpi", "KPI: ventas por mes", 5, 6, {"numbers": {"units": "m", "decimals": "2"}}, dict(values=["Ventas"], groups=[(CAL, "AñoMes")], target=["Ventas año anterior"])),
        ("g8", "gauge", "Medidor: margen %", 5, 6, {"gauge": {"min": 0, "max": 0.6, "target": 0.4}, "numbers": {"num": "pct"}}, dict(values=["Margen %"])),
        ("g9", "multicard", "Tarjeta de varias filas", 6, 8, {}, dict(groups=[(C, "Pais")], values=["Ventas", "Margen %", "Pedidos"])),
        ("g10", "bar", "Barras agrupadas: ventas y costo", 10, 9, {"labels": {"show": True}, "numbers": {"units": "k"}}, dict(groups=[(P, "Categoria")], values=["Ventas", "Costo"])),
        ("g11", "stackbar", "Barras apiladas: país × categoría", 10, 9, {"labels": {"show": True}, "legend": {"position": "top"}}, dict(groups=[(C, "Pais")], series=[(P, "Categoria")], values=["Ventas"])),
        ("g12", "pctbar", "Barras 100 % apiladas: segmento × categoría", 10, 9, {}, dict(groups=[(C, "Segmento")], series=[(P, "Categoria")], values=["Ventas"])),
        ("g13", "column", "Columnas agrupadas con promedio", 10, 9, {"a_avg": {"show": True}, "yAxis": {"showTitle": True}, "xAxis": {"showTitle": True}}, dict(groups=[(C, "Pais")], values=["Ventas", "Costo"])),
        ("g14", "stackcol", "Columnas apiladas: año × categoría", 10, 9, {"labels": {"show": True}}, dict(groups=[(CAL, "Año")], series=[(P, "Categoria")], values=["Ventas"])),
        ("g15", "pctcol", "Columnas 100 % apiladas: trimestre × categoría", 10, 9, {}, dict(groups=[(CAL, "Trimestre")], series=[(P, "Categoria")], values=["Ventas"])),
        ("g16", "line", "Líneas: ventas y año anterior", 10, 9, {"a_const": {"show": True, "value": 25000}}, dict(groups=[(CAL, "AñoMes")], values=["Ventas", "Ventas año anterior"])),
        ("g17", "area", "Área: ventas por mes", 10, 9, {}, dict(groups=[(CAL, "AñoMes")], values=["Ventas"])),
        ("g18", "stackarea", "Áreas apiladas: mes × categoría", 10, 9, {}, dict(groups=[(CAL, "AñoMes")], series=[(P, "Categoria")], values=["Ventas"])),
        ("g19", "combo", "Líneas y columnas agrupadas: ventas, costo y margen %", 10, 9, {}, dict(groups=[(CAL, "Trimestre")], values=["Ventas", "Costo"], y2=["Margen %"])),
        ("g20", "combostack", "Líneas y columnas apiladas: costo + margen", 10, 9, {"y2Axis": {"showTitle": True}}, dict(groups=[(C, "Pais")], values=["Costo", "Margen"], y2=["Margen %"])),
        ("g21", "ribbon", "Cintas: trimestre × país", 10, 9, {}, dict(groups=[(CAL, "Trimestre")], series=[(C, "Pais")], values=["Ventas"])),
        ("g22", "waterfall", "Cascada: margen frente al promedio por subcategoría", 10, 9, {"labels": {"show": True}, "numbers": {"units": "k"}}, dict(groups=[(P, "Subcategoria")], values=["Margen vs promedio"])),
        ("g23", "funnel", "Embudo: pedidos por país", 10, 9, {}, dict(groups=[(C, "Pais")], values=["Pedidos"])),
        ("g24", "scatter", "Dispersión: unidades vs ventas (tamaño: margen)", 10, 9, {"labels": {"show": True}}, dict(groups=[(P, "Subcategoria")], series=[(P, "Categoria")], x=["Unidades"], y=["Ventas"], size=["Margen"])),
        ("g25", "pie", "Circular: ventas por categoría", 10, 9, {}, dict(groups=[(P, "Categoria")], values=["Ventas"])),
        ("g26", "donut", "Anillo: ventas por segmento", 10, 9, {}, dict(groups=[(C, "Segmento")], values=["Ventas"])),
        ("g27", "treemap", "Treemap: categoría y subcategoría", 10, 9, {}, dict(groups=[(P, "Categoria")], series=[(P, "Subcategoria")], values=["Ventas"])),
        ("g28", "matrix", "Matriz: país × categoría", 10, 9, {}, dict(groups=[(C, "Pais")], series=[(P, "Categoria")], values=["Ventas", "Margen %"])),
        ("g29", "table", "Tabla: ventas por subcategoría", 10, 9, {"tbl": {"stripe": True}}, dict(groups=[(P, "Categoria"), (P, "Subcategoria")], values=["Ventas", "Unidades", "Margen %"])),
        ("g30", "map", "Mapa: ventas por país", 10, 9, {}, dict(groups=[(C, "Pais")], values=["Ventas"])),
    ]
    out, x, y, rowh = [], 0, 0, 0
    for i, kind, title, w, h, fmt, wells in spec:
        if x + w > 20:
            x, y, rowh = 0, y + rowh, 0
        out.append(v(i, kind, title, x, y, w, h, fmt, **wells))
        x += w
        rowh = max(rowh, h)
    return out


report = {"pages": [
    {"id": "p1", "name": "Resumen", "visuals": [
        v("v1", "slicer", "Año", 0, 0, 4, 4, groups=[("Calendario", "Año")]),
        v("v2", "slicer", "Categoría", 4, 0, 4, 4, groups=[("Productos", "Categoria")]),
        v("v3", "card", "Ventas", 8, 0, 4, 4, values=["Ventas"]),
        v("v4", "card", "Margen %", 12, 0, 4, 4, values=["Margen %"]),
        v("v5", "card", "Clientes activos", 16, 0, 4, 4, values=["Clientes activos"]),
        v("v6", "bar", "Ventas por categoría", 0, 4, 8, 8, groups=[("Productos", "Categoria")], values=["Ventas"]),
        v("v7", "line", "Ventas por mes", 8, 4, 12, 8, groups=[("Calendario", "AñoMes")], values=["Ventas", "Ventas año anterior"]),
        v("v8", "table", "Detalle por país", 0, 12, 20, 8, groups=[("Clientes", "Pais")], values=["Ventas", "Margen", "Margen %", "Unidades"]),
    ]},
    {"id": "p2", "name": "Productos", "visuals": [
        v("w1", "slicer", "País", 0, 0, 5, 5, groups=[("Clientes", "Pais")]),
        v("w2", "bar", "Margen por subcategoría", 5, 0, 15, 9, groups=[("Productos", "Subcategoria")], values=["Margen"]),
        v("w3", "table", "Productos", 0, 9, 20, 11, groups=[("Productos", "Producto")], values=["Ventas", "Unidades", "Margen %"]),
    ]},
    {"id": "p3", "name": "Galería", "visuals": gallery()},
]}
out = pathlib.Path(__file__).parent / "ventas.binam.json"
out.write_text(json.dumps({"openbi": 1, "name": "Ventas de ejemplo", "tables": tables, "relationships": rels, "measures": measures, "calc_groups": {}, "report": report}, ensure_ascii=False), encoding="utf-8")
print(out, out.stat().st_size // 1024, "KB;", len(ventas), "ventas")
