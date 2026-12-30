[English](README.en.md)

![Binam Data](docs/img/portada.svg)

# Binam Data

<p align="center">Prepara tus datos, crea un modelo y diseña informes en tu propio equipo.</p>

<p align="center">
<a href="https://github.com/BenjaminSVG/BINAM-DATA/releases/latest/download/BinamData-Setup.exe"><b>⬇ Descargar para Windows (instalador)</b></a> ·
<a href="https://github.com/BenjaminSVG/BINAM-DATA/releases/latest/download/BinamData-portable.exe">Versión portátil, sin instalar</a>
</p>

<p align="center">Si Windows muestra SmartScreen: <b>Más información → Ejecutar de todas formas</b>.</p>

<p align="center">
<a href="#instalar-en-windows">Instalar</a> ·
<a href="docs/tutorial/README.md">Tutorial</a> ·
<a href="#conector-mcp">Conector MCP</a> ·
<a href="#limitaciones">Limitaciones</a> ·
<a href="LICENSE">Licencia MIT</a>
</p>

## Qué es

Binam Data es una aplicación de escritorio de código abierto para analizar datos en Windows. Importa una hoja de cálculo u otro origen, limpia los datos, relaciona tablas, calcula medidas y presenta los resultados en un informe interactivo. La interfaz está disponible en español e inglés.

> **Versión 0.1.0.** [Notas de la versión y sumas SHA-256](https://github.com/BenjaminSVG/BINAM-DATA/releases/latest).

![Informe de ventas con tarjetas, gráficos, segmentadores y una tabla](docs/img/informe-ventas.png)

## Qué puedes hacer

- **Importar** hojas de cálculo (con tablas sugeridas), CSV, JSON, Parquet (incluido Brotli) o SQLite.
- **Limpiar y transformar** con el editor de consultas M y su vista previa.
- **Modelar** relaciones y crear medidas y columnas DAX, con una vista para probar consultas. Las columnas se pueden renombrar o eliminar del modelo, y se puede deshacer la eliminación de una tabla o columna.
- **Diseñar informes** con gráficos, tablas, matrices, filtros, segmentadores y mapas sin conexión (los mapas base en línea son opcionales).
- **Guardar** proyectos en `.binam`, exportar informes a PBIP o PBIX y crear plantillas PBIT.
- **Exportar** a PDF con texto seleccionable y a PowerPoint: como imágenes (una por página) o interactivo, donde en presentación un clic en un dato muestra el informe filtrado, sin complementos ni conexión.
- **Publicar en la web** en un repositorio público de tu cuenta de GitHub, con los datos cifrados con contraseña y la caducidad que elijas.
- **Proteger** el archivo `.binam` con contraseña (AES-256-GCM y Argon2id). Si la pierdes, no se puede recuperar.
- **Preguntar** sobre tu modelo en AI Chat, con la clave del proveedor de IA que elijas.
- **Compartir** un informe mediante una carpeta que ya se sincroniza (OneDrive, Google Drive, Dropbox o red local), con historial y elección cuando dos personas cambian lo mismo.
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

## Conector MCP

El instalador incluye `binam-data-mcp.exe`, un conector para clientes compatibles con MCP, como Claude Code o Claude Desktop (la versión portátil no sirve). Permite pedir con tus palabras que consulte cifras, cree medidas, relaciones y páginas, y guarde el informe. También puede trabajar sobre la ventana abierta, si lo activas en Opciones, y sus cambios se deshacen con Ctrl+Z.

```powershell
claude mcp add --scope user binam-data -- "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe"
```

El cliente MCP puede enviar a su proveedor la estructura del modelo y los resultados de las consultas. Puedes marcar columnas como sensibles o usar `--solo-esquema`. Hay una skill opcional en [español](skills/binam-data/SKILL.md) e [inglés](skills/binam-data/SKILL.en.md). Consulta la [guía del conector](docs/GUIA-CONECTOR.md).

## Limitaciones

- Para compartir no es en tiempo real y los permisos son los de la carpeta: quien tenga acceso ve los datos, incluidas las columnas sensibles. Consulta la [política de privacidad](PRIVACY_ES.md).
- No hay espacios de trabajo en línea ni permisos por usuario. Publicar en la web requiere una cuenta de GitHub; el inicio de sesión pide permiso sobre tus repositorios públicos, y GitHub puede conservar en el historial versiones anteriores. Algunos botones de servicios en la nube solo avisan de que no están disponibles.
- La compatibilidad de formatos, visuales y funciones DAX y M es **parcial**. Algunos modelos PBIX no se pueden abrir.
- La interfaz redondea los enteros de más de 16 cifras, y Ctrl+Z no deshace una medida creada.
- El PowerPoint interactivo aplica una selección a la vez, y algunos objetos (mapas, segmentadores de fechas o rangos, listas desplegables) no filtran.
- **Seleccionar tablas relacionadas** solo existe para SQL Server y SQLite.
- La exportación del modelo a PBIP, BIM y TMDL omite las filas de datos.
- Las pruebas de DirectQuery del repositorio usan un servidor simulado.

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

Binam Data es un proyecto independiente, sin afiliación, patrocinio ni respaldo de Microsoft Corporation. «Power BI» es una marca de Microsoft Corporation. Tampoco está afiliado a Anthropic, OpenAI ni a otros proveedores de IA, ni patrocinado o respaldado por ellos; «Claude» y «Claude Code» son marcas de Anthropic. Parte de la compatibilidad de formatos se estudió mediante análisis estático de binarios instalados con fines de interoperabilidad, y el proyecto incluye portes de código que Microsoft publicó con licencia MIT.
