# Binam Data de escritorio — decisiones

Requisito: software **descargable** para Windows (.exe + instalador), no app web ni Docker.

| Tema | Decisión |
|---|---|
| Ventana | `crates/binam-desktop`: `tao` (ventana) + `wry` (WebView2, ya presente en Win10/11). Sin Electron/Tauri CLI. |
| Servidor | El mismo `binam` en proceso: `binam::serve(addr, app)` en un hilo, puerto efímero `127.0.0.1:0`; `stop()` limpio (`tiny_http::unblock`). El CLI/Docker usa la misma función. |
| Seguridad | Solo loopback; el servidor rechaza `Host`/`Origin` ajenos (anti DNS-rebinding/CSRF) cuando escucha en loopback; navegación del WebView limitada a su origen; ventanas nuevas bloqueadas; sin DevTools ni teclas de navegador; sin red saliente (telemetría/SmartScreen/sync de WebView2 desactivados; la UI no carga recursos externos). |
| Datos de WebView2 | `%LOCALAPPDATA%\Binam Data\webview` (el .exe portable no escribe junto a sí mismo). Estado de ventana: `%APPDATA%\Binam Data\window.json`. |
| Instancia única | Candado = `TcpListener` en `127.0.0.1:47832`. La 2.ª instancia envía su ruta de archivo a la 1.ª y sale; la 1.ª se enfoca y abre el archivo. Solo std. |
| Arranque | Ventana visible de inmediato; servidor listo antes de crear el WebView (<2 s). |
| Diálogos nativos | Puente JS: `window.__BINAM_NATIVE__.call(op, args)` -> `ipc.postMessage` -> `rfd` en un hilo -> `evaluate_script`. Ops: `open`, `save`, `print`. Sin puente (navegador/Docker) la UI usa `<input type=file>` y descarga, como antes. |
| Formatos | Proyecto propio: `.binam`, `.binam.json` y `.json` de proyecto. Abrir admite también informes, modelos y tablas. Para hojas de cálculo, usa Obtener datos. [Formatos admitidos](GUIA-USUARIO.md#4-qué-formatos-acepta-y-cuáles-no). |
| Arrastrar y soltar | HTML5 (`dataTransfer.files`) en JS, no el manejador de wry (que rompería el arrastre interno de campos en Windows). |
| Asociación `.binam` | Instalador NSIS (HKCU), ProgID `BinamData.Project`, icono `BinamData.Project.ico`; el .exe acepta la ruta como argumento. |
| Imprimir | Ctrl+P -> `webview.print()` (diálogo de WebView2, incluye «Guardar como PDF»). |
| Compilación | Sin MSVC en el host: Docker `rust:1` + `mingw-w64` -> `x86_64-pc-windows-gnu`, release, LTO, strip. Target en volumen Docker (no en OneDrive). Icono: SVG propio -> ICO multi-tamaño (ImageMagick/rsvg en Docker), embebido con `windres`. |
| Instalador | NSIS (`makensis` en Docker), por usuario sin admin (`%LOCALAPPDATA%\Programs\Binam Data`), accesos Menú Inicio + Escritorio, asociación `.binam`, desinstalador. |
| CI | `.github/workflows/release.yml`: solo en tags `v*`, windows-latest + MSVC. |
| Depuración | `BINAM_DEBUG_PORT=N` fija el puerto para conectar Playwright/`ui_smoke`. |
| No hecho | Firma de código (SmartScreen avisará), autoactualización. |

## Iconos de archivo

El proyecto propio se guarda como `.binam` en escritorio o `.binam.json` al descargarlo desde el navegador. Windows asocia únicamente `.binam`. Binam Data no define una extensión propia de plantilla. La plantilla de intercambio usa `.pbit`.

Los iconos de intercambio son recursos de la interfaz. Cubren informes y modelos (`.pbix`, `.pbit`, `.pbip`, `.bim`, TMDL), orígenes (`.pbids`, CSV, XLSX y JSON), temas JSON y paquetes de visuales (`.pbiviz`). Los archivos de texto delimitado `.tsv` y `.txt` comparten el icono CSV.

`python installer/generate-fileicons.py --contact D:/obi-build/fileicons/contacto.png` regenera los SVG para ambos fondos en `crates/binam/web/brand/files/` y los SVG, PNG e ICO de seis tamaños en `crates/binam-desktop/assets/fileicons/`.

## Instalador

`installer/binam.nsi` (asistente MUI2 completo: licencia, modo «Solo para mí»/«Para todos», página de mantenimiento actualizar/reparar/desinstalar, opciones de accesos y asociación, página WebView2 si falta el runtime) y `installer/portable.nsi` (un solo .exe que desempaqueta en `%TEMP%`, ejecuta y limpia). Detalle de uso y códigos de salida en `installer/USO.md`.

- **Silencioso**: `/S`, `/D=ruta` (último parámetro, sin comillas), `/LOG`, `/LANG=es|en`, `/NOSHORTCUTS`, `/NOASSOC`, `/ALLUSERS` (+`/RESUMESCOPE`). Desinstalador: `Uninstall.exe /S` conserva datos; el borrado de datos solo existe en la página interactiva.
- **Instala** (ámbito usuario, `%LOCALAPPDATA%\Programs\Binam Data`; todo usuario con `/ALLUSERS`): `BinamData.exe`, `WebView2Loader.dll`, `binam-data-convert.exe`, `THIRD_PARTY_NOTICES.txt`, `LICENSE.txt`, `BinamData.Project.ico`, `BinamData-ReleaseNotes.txt`, `BinamData-Help.md`, `Uninstall.exe`; accesos de escritorio y Menú Inicio, ProgID `BinamData.Project` + asociación `.binam` (restaura la asociación previa al desinstalar), verbos de contexto CSV/XLSX/TSV (opcional) y entrada en «Agregar o quitar programas».
- **Desinstala**: credenciales solo si se marca la opción, accesos, asociación y contexto, entrada ARP y los 9 archivos; no borra la carpeta si tiene archivos del usuario ni los datos de `%APPDATA%\Binam Data` salvo la opción.
- **Arte**: `installer/generate-installer-art.py` (Pillow) genera `installer/assets/` — `header.bmp` 150x57, `welcome.bmp`/`unwelcome.bmp` 164x314 y variantes HiDPI 125/150/200 %, `binam.ico` y `uninstall.ico` — con la identidad Open Orbit (notes/63). `build-win.ps1` la regenera, compila con `makensis` (autodetectado), firma si `SIGN_CMD` está definido y escribe `SHA256SUMS.txt`.
- **Banco de pruebas**: `installer/test_installer.ps1` instala/desinstala en `D:\obi-build\instdevin\test_install`, comprueba archivos, VersionInfo, accesos, registro (ProgId, DefaultIcon, comando Open, ARP), arranque por PID, actualización, reparación, ruta con espacios/tildes, portable sin registro y restauración exacta del estado previo. Resultados en `D:\obi-build\instdevin\resultados.md`.

## Textos legales y avisos
`PRIVACY.md`/`PRIVACY_ES.md`, `TRADEMARKS.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md` y el aviso del instalador son **plantillas razonables, no asesoría legal**; revísalas con un abogado antes de distribuir. La app los sirve en `/legal` (Acerca de, licencia, privacidad, marcas, terceros; ribbon Ayuda y Archivo > Opciones: Privacidad) y muestra un aviso de privacidad en el primer arranque (aceptación en `%APPDATA%\Binam Data\privacy-accepted`).
`THIRD_PARTY_NOTICES.md` se genera con `cargo license` (dentro de la imagen `binam-winbuild`); el JS embebido es propio, sin dependencias.

## Compilar
`docker build -f Dockerfile.win -t binam-winbuild .` y luego `docker run --rm -v <repo>:/w -v binam-tgt:/tgt binam-winbuild sh /w/installer/build-win.sh` -> `dist/BinamData-portable.exe`, `dist/BinamData-Setup.exe`, `dist/SHA256SUMS`. La ventana y los paquetes de Windows reutilizan los activos Binam Data de `crates/binam-desktop/assets/`. El procedimiento para regenerarlos desde el manual está en Identidad visual.

## Nota sobre WebView2Loader.dll
El build `windows-gnu` enlaza `WebView2Loader.dll` dinámicamente. El instalador la copia junto a `BinamData.exe`; `BinamData-portable.exe` es un lanzador NSIS de un solo archivo que desempaqueta ambos en una carpeta temporal, ejecuta y limpia (arranque ~+3 s la primera vez por el desempaquetado/antivirus; el .exe instalado arranca en <1 s). Un build MSVC enlazaría el loader estáticamente.
