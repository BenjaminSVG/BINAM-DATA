# Cobertura de las capturas

## Pasos sin captura

- Instalar Binam Data y abrirlo desde el menú Inicio de Windows.
- Elegir un archivo o carpeta y confirmar en los cuadros nativos de Windows. Incluye importar, abrir, guardar y exportar.
- Entrar al cuadro de impresión de Windows para guardar como PDF.
- Registrar el conector MCP en PowerShell o en Claude Desktop y ver el aviso **Tu IA puede cambiar este informe** al conectar un cliente.
- Ver el instalador, el reinicio efectivo y la recuperación del informe al actualizar la aplicación. El aviso y el permiso tienen capturas con estados simulados.

## Cómo se obtuvieron

Edge sin ventana, con una copia local del ejecutable, un perfil desechable y los archivos inventados de [datos](datos). Se comprobó en el navegador el flujo de exportación directa de un gráfico a CSV. Para las capturas del actualizador y la programación guardada se simularon respuestas de la app. Durante esta revisión no se instaló una versión nueva, no se registró una tarea de Windows ni se conectó un cliente MCP.

El [guion de capturas](../../tools/capturas-tutorial.mjs) reproduce la serie base. Con `TUTORIAL_SOLO=novedades` genera solo las de tema, opciones, tablas sugeridas y relacionadas y confirmación (usa `datos/bloques.xlsx` y `datos/tienda.db`). Requiere Node, Edge y `playwright-core` 1.51 o posterior. Usa `PW_FROM` para indicar el `package.json`, `BINAM_EXE` para indicar una copia del ejecutable y `TUTORIAL_TMP` para el perfil desechable.
