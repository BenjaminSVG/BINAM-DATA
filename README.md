![Binam Data](docs/img/portada.svg)

# Binam Data
<p align="center">Prepara tus datos, crea un modelo y diseña informes en tu propio equipo.</p>

[English](README.en.md) · [<kbd>Licencia MIT</kbd>](LICENSE) · [Guía de usuario](docs/GUIA-USUARIO.md) · [Cómo usar Binam Data](docs/tutorial/README.md) · [Notas de versión](docs/NOTAS-DE-VERSION.md)

Binam Data es una aplicación de escritorio de código abierto para análisis de datos. Puedes importar una hoja de cálculo, preparar los datos, relacionar tablas y explorar los resultados en un informe interactivo.

> **Versión 0.1.0 en preparación.** Los pasos de instalación se aplican cuando estén disponibles los archivos de la versión. Para usar el código actual, consulta cómo compilarlo.

![Informe de ventas con gráficos y filtros](docs/img/informe-ventas.png)

## Qué puedes hacer

- Importar datos desde hojas de cálculo, CSV, JSON, Parquet (incluido Brotli) o SQLite y transformarlos con el editor de consultas M.
- Relacionar tablas, crear medidas DAX y probar consultas en la vista de consultas DAX.
- Crear páginas con gráficos, tablas, matrices, filtros y mapas sin conexión. Puedes habilitar mapas base en línea.
- Guardar tu trabajo en `.binam` e intercambiar informes y modelos con formatos como PBIP, TMDL, BIM, PBIX y PBIT, según el archivo y la operación.
- Programar la actualización de un informe guardado en tu equipo.

![Editor de consultas con vista previa](docs/img/editor-consultas.png)

![Modelo de datos con tablas y relaciones](docs/img/modelo-relaciones.png)

## Instalar en Windows

1. Usa Windows 10 u 11 de 64 bits con el entorno WebView2. Si falta, el instalador ofrece abrir su página de descarga.
2. Descarga `BinamData-Setup.exe` y `SHA256SUMS.txt` de la misma versión en [GitHub Releases](https://github.com/BenjaminSVG/BINAM-DATA/releases). Si prefieres ejecutar la aplicación sin instalarla, descarga `BinamData-portable.exe`.
3. Abre PowerShell en la carpeta de descarga y comprueba SHA-256. Para la versión portátil, sustituye el nombre del ejecutable en el segundo comando.

   ```powershell
   Get-Content .\SHA256SUMS.txt
   Get-FileHash .\BinamData-Setup.exe -Algorithm SHA256
   ```

   Compara el campo `Hash` con la línea del mismo archivo en `SHA256SUMS.txt`. Las mayúsculas y minúsculas son equivalentes. Si difieren, descarta el archivo. Obtén la suma desde el canal oficial. La coincidencia comprueba la integridad respecto de esa suma.
4. Ejecuta el archivo que acabas de verificar. Los instaladores se generan sin firma de código de forma predeterminada y Windows puede mostrar un aviso de SmartScreen. En el asistente, elige **Solo para mí** para instalar sin permisos de administrador. Abre **Binam Data** desde el menú Inicio. El ejecutable portátil abre la aplicación directamente.

## Primeros pasos

1. Abre **Obtener datos** y elige **Datos de ejemplo**, o importa una hoja de cálculo o un CSV propio.
2. En la vista de informe, añade un gráfico y arrastra campos de tus tablas al visual.
3. Guarda el proyecto como `.binam` para seguir editándolo más tarde.

La [guía de usuario](docs/GUIA-USUARIO.md) describe la preparación de datos, las relaciones y la actualización programada.

## Conector MCP

Si instalas con `BinamData-Setup.exe`, encontrarás `binam-data-mcp.exe` junto a la aplicación. Puedes configurarlo en un cliente compatible con MCP para consultar la estructura del modelo y cifras agregadas. El acceso a la ventana abierta se activa desde Opciones. Con `--solo-esquema` puedes limitar el conector a la estructura. Consulta la [guía del conector](docs/GUIA-CONECTOR.md) y el [aviso de privacidad](PRIVACY_ES.md) antes de compartir datos con tu cliente de IA.

## Estado y limitaciones

- Binam Data funciona localmente. Carece de publicación en la nube y espacios de trabajo compartidos.
- La compatibilidad de formatos, visuales y funciones DAX y M es parcial. Algunos modelos PBIX no se pueden decodificar. La exportación del modelo a PBIP, BIM y TMDL omite las filas. Los visuales personalizados compatibles requieren habilitar su ejecución. Consulta el [registro de compatibilidad](PARITY.md).
- Las conexiones remotas requieren habilitar la red y aprobar el origen. Hay combinaciones de servidores y autenticación pendientes de verificar. Consulta las [notas de versión](docs/NOTAS-DE-VERSION.md).

Parte de la compatibilidad de formatos se estudió mediante análisis estático de binarios instalados con fines de interoperabilidad. Binam Data incluye portes de código que Microsoft publicó con licencia MIT. Consulta los [avisos de terceros](THIRD_PARTY_NOTICES.md).

## Compilar y contribuir

En Windows de 64 bits, instala Rust estable con toolchain MSVC, las herramientas de compilación de C++ de Visual Studio y NSIS 3. Desde la raíz del repositorio, empaqueta con los gráficos versionados:

```powershell
.\installer\build-win.ps1 -SkipGraphics
```

Los dos ejecutables y `SHA256SUMS.txt` quedan en `dist\`. Para regenerar los gráficos, instala Python con Pillow y omite `-SkipGraphics`. Para ejecutar solo el servidor en el navegador, usa `cargo run --release -p binam --bin binam` y abre `http://127.0.0.1:8787`.

[Cómo contribuir](CONTRIBUTING.md) · [Seguridad](SECURITY.md) · [Avisos de terceros](THIRD_PARTY_NOTICES.md) · [Marcas](TRADEMARKS.md)
