// usage: probecols <port> <catalog> <dax>...  -> one JSON line per query: {"q","cols":[names],"types":[..],"rows":[[..]],"n":rowcount} or {"q","err"}
// Unlike dax-probe it keeps the column list when the result has no rows (needed for INFO.* corpora).
using Microsoft.AnalysisServices.AdomdClient;
using System.Text.Json;
var port = args[0]; var cat = args[1];
using var conn = new AdomdConnection($"Data Source=localhost:{port};Catalog={cat}");
conn.Open();
var opt = new JsonSerializerOptions { NumberHandling = System.Text.Json.Serialization.JsonNumberHandling.AllowNamedFloatingPointLiterals };
foreach (var q in args.Skip(2))
{
    try {
        using var r = new AdomdCommand(q, conn).ExecuteReader();
        var cols = new List<string>(); var types = new List<string>();
        for (int i = 0; i < r.FieldCount; i++) { cols.Add(r.GetName(i)); types.Add(r.GetFieldType(i).Name); }
        var rows = new List<object?[]>(); int n = 0;
        while (r.Read()) { n++; if (rows.Count < 3000) { var row = new object?[r.FieldCount]; for (int i = 0; i < r.FieldCount; i++) row[i] = r.IsDBNull(i) ? null : r.GetValue(i); rows.Add(row); } }
        Console.WriteLine(JsonSerializer.Serialize(new { q, cols, types, rows, n }, opt));
    } catch (Exception e) { Console.WriteLine(JsonSerializer.Serialize(new { q, err = e.Message.Split('\n')[0] })); }
}
