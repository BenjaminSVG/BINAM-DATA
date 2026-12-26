# Conectar con Claude (MCP)

MCP permite pedirle a Claude, con tus palabras, que consulte tus datos o arme páginas.

> **Antes de empezar:** lo que la IA lee (nombres de tablas y columnas, fórmulas y cifras resumidas) **se envía a su proveedor**. Marca como sensibles las columnas que no deba ver (ver la [guía del conector](../GUIA-CONECTOR.md)). La conexión con un modelo real todavía no se ha probado.

## 1. Registrar el conector (una vez)

Hace falta la versión **instalada** (no la portátil). Este paso se hace en PowerShell, sin capturas. Con Claude Code:

```powershell
claude mcp add --scope user binam-data -- "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe"
```

Para Claude Desktop, sigue la [guía del conector](../GUIA-CONECTOR.md). Ya puedes pedir: «Abre ventas.csv de Descargas y hazme un informe por ciudad».

## 2. Ver los cambios en tu ventana (opcional)

![Engranaje de Opciones y configuración](img/10-claude-opciones.png)

1. Pulsa el engranaje de arriba a la derecha (**Opciones y configuración**).

![Opciones, Asistente IA](img/10-claude-1.png)

1. Elige **Asistente IA**.
2. Baja hasta **Tu propia IA (MCP)** y activa **Permitir que tu IA trabaje en esta ventana (MCP)**.

Luego pide a Claude: «Conéctate a mi ventana de Binam Data». Los cambios se ven al momento y **Ctrl+Z** los deshace. No hace falta activar el «Asistente IA» de la parte superior de esa ventana: es otra función.

---

[← Actualizar datos y la aplicación](09-actualizar.md) · [Índice](README.md)
