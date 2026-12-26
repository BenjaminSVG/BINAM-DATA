# Pendiente del tutorial

## Sin captura (solo app de escritorio o fuera de la ventana)

- Instalar y abrir desde el menú Inicio, y el aviso de privacidad del primer arranque.
- Cuadros nativos de Windows para elegir archivo, carpeta y guardar.
- Exportar a PDF (impresión de la app de escritorio).
- Registrar el conector MCP en PowerShell o Claude Desktop.
- Aviso «Tu IA puede cambiar este informe» con un cliente conectado.
- Cuadro «Exportar datos» y la programación ya guardada (no se registró ninguna tarea).

## Sin comprobar

- Las capturas salen de un binario ya compilado disponible el 26-12-2026 (marcado como `12d8287`); no se compiló `main`. Regenerarlas tras la próxima compilación.
- No se probó a mano en la app de escritorio. No se ejecutaron guardar, exportar, programar ni conectar un cliente MCP: el texto de esos pasos sigue la guía de usuario y la del conector.

## Regenerar las capturas

Desde la raíz del repositorio (necesita Node, Edge y `playwright-core`):

```bash
BINAM_EXE=ruta/a/binam.exe PW_FROM=ruta/a/package.json node tools/capturas-tutorial.mjs
```

Usa `BINAM_EXE` sobre una copia del ejecutable para no bloquear a quien compila, y `TUTORIAL_TMP` para elegir la carpeta desechable de ajustes.
