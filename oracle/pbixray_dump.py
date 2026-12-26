"""Vuelca con pbixray (oraculo de desarrollo, MIT) lo que lee de un .pbix, como JSON comparable con
`crates/pbi_formats/examples/pbixray_dump.rs`. Uso: python -I pbixray_dump.py <entrada.pbix> <salida.json>
Ver notes/54-pbixray.md."""
import json, os, sys
# BINAM_PBIXRAY_SRC: checkout del repo (git clone) para usar su version en vez de la de pip
if os.environ.get("BINAM_PBIXRAY_SRC"):
    sys.path.insert(0, os.environ["BINAM_PBIXRAY_SRC"])
import pandas as pd
from pbixray import PBIXRay


def rows(df, cols):
    if df is None or len(df) == 0:
        return []
    return [{c: (None if pd.isna(r[c]) else str(r[c]) if not isinstance(r[c], (bool, int, float)) else r[c]) for c in cols if c in df.columns} for _, r in df.iterrows()]


def main(src, dst):
    m = PBIXRay(src)
    out = {"tables": sorted(str(t) for t in m.tables)}
    schema = m.schema
    types = {(r.TableName, r.ColumnName): str(r.PandasDataType) for r in schema.itertuples()} if len(schema) else {}
    cols = []
    for t in out["tables"]:
        df = m.get_table(t)
        for c in df.columns:
            s = df[c]
            nn = int(s.notna().sum())
            ent = {"table": t, "column": str(c), "type": types.get((t, c)), "rows": int(len(df)), "nonnull": nn}
            nz = s.dropna()
            try:
                ent["distinct"] = int(nz.astype(str).nunique())
            except Exception:
                ent["distinct"] = None
            if pd.api.types.is_numeric_dtype(s) and not pd.api.types.is_bool_dtype(s):
                ent["sum"] = float(pd.to_numeric(nz).astype("float64").sum()) if nn else 0.0
            cols.append(ent)
    out["columns"] = cols
    out["measures"] = rows(m.dax_measures, ["TableName", "Name", "Expression", "DisplayFolder", "Description"])
    out["dax_columns"] = rows(m.dax_columns, ["TableName", "ColumnName", "Expression"])
    out["dax_tables"] = rows(m.dax_tables, ["TableName", "Expression"])
    out["power_query"] = rows(m.power_query, ["TableName", "Expression"])
    out["m_parameters"] = rows(m.m_parameters, ["ParameterName", "Description", "Expression"])
    out["relationships"] = rows(m.relationships, ["FromTableName", "FromColumnName", "ToTableName", "ToColumnName", "IsActive", "Cardinality", "CrossFilteringBehavior"])
    out["rls"] = rows(m.rls, ["TableName", "RoleName", "FilterExpression"])
    st = m.statistics
    out["stats"] = rows(st, ["TableName", "ColumnName", "Cardinality"]) if len(st) else []
    with open(dst, "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, indent=1, default=str)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
