![Binam Data](docs/img/portada.svg)

# Binam Data

<p align="center">Prepara tus datos, crea un modelo y diseña informes en tu propio equipo.</p>

<p align="center">
<a href="README.en.md">English</a> ·
<a href="#instalar-en-windows">Instalar</a> ·
<a href="docs/tutorial/README.md">Tutorial</a> ·
<a href="#conector-mcp-úsalo-con-tu-ia">Conector MCP</a> ·
<a href="#limitaciones">Limitaciones</a> ·
<a href="LICENSE">Licencia MIT</a>
</p>

## Qué es

Binam Data es una aplicación de escritorio para Windows, de código abierto, para analizar datos. Importas una hoja de cálculo u otro origen, limpias los datos, relacionas las tablas, calculas medidas y presentas los resultados en un informe interactivo. No necesitas cuenta y no envía telemetría.

> **Versión 0.1.0.** Si [Releases](https://github.com/BenjaminSVG/BINAM-DATA/releases) todavía no muestra los instaladores, puedes [compilar el código](#compilar-desde-el-código).

![Informe de ventas con tarjetas, gráficos, segmentadores y una tabla](docs/img/informe-ventas.png)

## Qué puedes hacer

- **Importar** hojas de cálculo (con tablas sugeridas), CSV, JSON, Parquet (incluido Brotli) o SQLite.
- **Limpiar y transformar** con el editor de consultas M y su vista previa.
- **Modelar** relaciones y crear medidas y columnas DAX, con una vista para probar consultas.
- **Diseñar informes** con gráficos, tablas, matrices, filtros, segmentadores y mapas sin conexión (los mapas base en línea son opcionales).
- **Guardar** en `.binam` e intercambiar informes y modelos en PBIP, TMDL, BIM, PBIX y PBIT, según el archivo y la operación.
- **Programar** la actualización de un informe guardado.
- Usar la interfaz en modo **claro, oscuro o el del sistema**.

### Capturas

| Editor de consultas | Modelo y relaciones |
|---|---|
| ![Editor de consultas con vista previa](docs/img/editor-consultas.png) | ![Modelo de datos con tablas y relaciones](docs/img/modelo-relaciones.png) |

## Instalar en Windows

Necesitas Windows 10 u 11 de 64 bits con WebView2 Runtime. Si falta, el instalador ofrece abrir su página de descarga.

1. Desde [GitHub Releases](https://github.com/BenjaminSVG/BINAM-DATA/releases), descarga `BinamData-Setup.exe` (instalador) o `BinamData-portable.exe` (sin instalar), y `SHA256SUMS.txt` de la misma versión.
2. En PowerShell, dentro de la carpeta de descargas, comprueba la suma (cambia el nombre si usas la portátil):

   ```powershell
   Get-Content .\SHA256SUMS.txt
   Get-FileHash .\BinamData-Setup.exe -Algorithm SHA256
   ```

   El campo `Hash` debe coincidir con la línea de ese archivo (mayúsculas y minúsculas dan igual). Si difiere, descarta la descarga.
3. Ejecuta el archivo. Los ejecutables no llevan firma de código y SmartScreen puede mostrar un aviso. En el instalador, **Solo para mí** no requiere permisos de administrador.

## Primeros pasos

1. Abre **Obtener datos** y elige **Datos de ejemplo**, o importa tu propio Excel o CSV.
2. En la vista de informe, añade un gráfico y arrastra campos de tus tablas.
3. Guarda el proyecto como `.binam`.

![Creación de un gráfico de columnas, paso a paso](docs/tutorial/img/06-grafico-1.png)

El [tutorial ilustrado](docs/tutorial/README.md) recorre, sin necesidad de programar, desde importar hasta exportar, e incluye datos inventados para practicar. Para más detalle, consulta la [guía de usuario](docs/GUIA-USUARIO.md).

## Conector MCP: úsalo con tu IA

El instalador incluye `binam-data-mcp.exe`, un conector para clientes compatibles con MCP, como Claude Code o Claude Desktop (la versión portátil no sirve). Permite pedir con tus palabras que consulte cifras, cree medidas, relaciones y páginas, y guarde el informe. También puede trabajar sobre la ventana abierta, si lo activas en Opciones, y sus cambios se deshacen con Ctrl+Z.

```powershell
claude mcp add --scope user binam-data -- "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe"
```

**Lo que la IA lee se envía a su proveedor** (estructura del modelo y cifras resumidas). Puedes marcar columnas como sensibles o usar `--solo-esquema`. El conector tiene pruebas automáticas, pero aún no se ha probado con un modelo de IA real. Consulta la [guía del conector](docs/GUIA-CONECTOR.md).

## Limitaciones

- Es un programa local: no hay publicación en la nube ni espacios de trabajo compartidos. Algunos botones de servicios en la nube aparecen en la interfaz, pero solo avisan de que no están disponibles.
- La compatibilidad de formatos, visuales y funciones DAX y M es **parcial**. Algunos modelos PBIX no se pueden abrir.
- La interfaz redondea los enteros de más de 16 cifras, y Ctrl+Z no deshace una medida creada.
- **Seleccionar tablas relacionadas** solo existe para SQL Server y SQLite.
- La exportación del modelo a PBIP, BIM y TMDL omite las filas de datos.
- DirectQuery se ha probado con un servidor simulado. Falta validarlo con un SQL Server real, igual que la actualización programada contra servicios web reales.

Detalles en el [registro de compatibilidad](PARITY.md) y las [notas de versión](docs/NOTAS-DE-VERSION.md).

## Seguridad y privacidad

- Las conexiones remotas vienen apagadas: hay que activar la red y aprobar cada origen.
- Los visuales personalizados y los scripts de Python y R están desactivados hasta que los habilitas. Un script se ejecuta con tus permisos y sin aislamiento: revísalo antes.
- Las contraseñas y claves que decidas guardar van al Administrador de credenciales de Windows, no al proyecto.

Lee la [política de privacidad](PRIVACY_ES.md). Para informar de una vulnerabilidad, sigue [SECURITY.md](SECURITY.md).

## Compilar desde el código

En Windows de 64 bits, instala Rust estable (toolchain MSVC), las herramientas de C++ de Visual Studio y NSIS 3. Desde la raíz del repositorio:

```powershell
.\installer\build-win.ps1 -SkipGraphics
```

Los ejecutables y `SHA256SUMS.txt` quedan en `dist\`. Para regenerar los gráficos, instala Python con Pillow y omite `-SkipGraphics`. Para usar solo el servidor en el navegador, ejecuta `cargo run --release -p binam --bin binam` y abre `http://127.0.0.1:8787`.

## Contribuir y avisos legales

[Cómo contribuir](CONTRIBUTING.md) · [Licencia MIT](LICENSE) · [Avisos de terceros](THIRD_PARTY_NOTICES.md) · [Marcas](TRADEMARKS.md)

Binam Data es un proyecto independiente, sin afiliación, patrocinio ni respaldo de Microsoft Corporation. «Power BI» es una marca de Microsoft Corporation. Parte de la compatibilidad de formatos se estudió mediante análisis estático de binarios instalados con fines de interoperabilidad, y el proyecto incluye portes de código que Microsoft publicó con licencia MIT.
