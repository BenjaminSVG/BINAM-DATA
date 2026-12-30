# Guía del conector de Binam Data para tu IA

Conecta `binam-data-mcp.exe` a Claude Code, Claude Desktop o Codex para crear informes, consultar cifras y trabajar sobre tus archivos `.xlsx`, `.csv`, `.tsv`, `.binam`, `.pbix` y `.pbit` (además de proyectos `.openbi` anteriores, solo lectura) con lenguaje natural.

> **Aviso sobre el estado actual:** la versión 0.1.0 está en preparación (ver las descargas en el [README](../README.md)). El conector, incluido el modo en ventana abierta, tiene pruebas automáticas, pero **no se ha probado con un modelo real**. Consulta «Qué está sin probar» al final.

## 1. Requisitos previos

- **Binam Data instalado con el instalador** (`BinamData-Setup.exe`). La **versión portable no sirve**, porque se extrae en una carpeta temporal que se borra al cerrar.
- El conector (`binam-data-mcp.exe`) viene instalado junto a `BinamData.exe`:
  - Instalación solo para tu usuario: `%LOCALAPPDATA%\Programs\Binam Data\binam-data-mcp.exe`
  - Instalación para todos los usuarios: `%ProgramFiles%\Binam Data\binam-data-mcp.exe` (normalmente `C:\Program Files\Binam Data`)
- **No muevas** `binam-data-mcp.exe` de su carpeta: necesita `BinamData.exe` (para abrir informes) y `binam-data-convert.exe` (para abrir o guardar `.pbix` y `.pbit`) a su lado.

## 2. Instalar en Claude Code, Claude Desktop o Codex

El propio conector te muestra los textos exactos con tu ruta real, sin modificar nada en tu equipo. Abre PowerShell y ejecuta:

```powershell
& "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe" --configurar
```

### Claude Code

Ejecuta en PowerShell (sustituye la ruta si instalaste para todos los usuarios):

```powershell
claude mcp add --scope user binam-data -- "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe"
```

El conector también abre proyectos `.openbi`. Si tenías el conector anterior, quítalo con `claude mcp remove openbi` y borra la carpeta `skills\openbi`.

### Claude Desktop

1. Abre el archivo `%APPDATA%\Claude\claude_desktop_config.json` (si no existe, créalo).
2. Añade la entrada `"binam-data"` dentro de `"mcpServers"`. Si ya tienes otros conectores, añade **solo** el bloque `"binam-data"` separado por una coma:

```json
{
  "mcpServers": {
    "binam-data": {
      "command": "C:\\Program Files\\Binam Data\\binam-data-mcp.exe",
      "args": []
    }
  }
}
```

3. Guarda el archivo y **reinicia Claude Desktop**.

### Codex

Registra el conector en PowerShell con la ruta de tu instalación. Comprueba que `binam-data` aparezca en la lista y abre una nueva sesión de Codex. [Documentación de MCP en Codex](https://developers.openai.com/codex/mcp/)

```powershell
codex mcp add binam-data -- "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe"
codex mcp list
```

### Opciones adicionales

Puedes añadir estas opciones al final del comando de Claude Code o Codex, o como cadenas separadas en `"args"` de Claude Desktop.

| Opción | Qué hace |
|---|---|
| `--carpeta <ruta>` | Añade una carpeta permitida para leer y escribir (la primera pasa a ser la carpeta donde guarda si no indicas ruta). Puede repetirse. |
| `--solo-esquema` | Impide que la IA consulte cifras (`run_dax`) o reciba recuentos de filas, valores de ejemplo y vacíos. Solo ve la estructura. |
| `--ocultar "Tabla[Columna]"` | Oculta una columna como sensible en archivos que no llevan marca (como CSV o Excel). Puede repetirse. No se aplica en la ventana abierta. |

### Skill opcional para Claude Code y Codex

```powershell
& "$env:LOCALAPPDATA\Programs\Binam Data\binam-data-mcp.exe" --instalar-skill
```

Sustituye la ruta por la de `%ProgramFiles%` si instalaste para todos los usuarios. El comando copia la versión de la skill incluida en el ejecutable a `$CLAUDE_CONFIG_DIR\skills\binam-data\SKILL.md` o, si esa variable no está definida, a `~\.claude\skills\binam-data\SKILL.md`. Claude Code puede usarla cuando le pidas consultar cifras o crear informes con el conector.

Para instalarla manualmente, elige [español](../skills/binam-data/SKILL.md) o [inglés](../skills/binam-data/SKILL.en.md) y guarda la versión elegida con el nombre `SKILL.md` en una de estas rutas. Revisa las diferencias antes de reemplazar una copia existente.

| Cliente | Ruta de la skill |
|---|---|
| Claude Code | `$CLAUDE_CONFIG_DIR\skills\binam-data\SKILL.md` o `~\.claude\skills\binam-data\SKILL.md` |
| Codex | `~\.agents\skills\binam-data\SKILL.md` para tu usuario o `.agents\skills\binam-data\SKILL.md` en el repositorio |

Prueba con «Abre este CSV y verifica el total de ventas por región». En Codex puedes invocar la skill explícitamente con `$binam-data`. Claude Desktop puede usar el conector con su configuración MCP.

## 3. Carpetas permitidas (y OneDrive)

Por seguridad, el conector solo accede a estas ubicaciones locales:

| Acción | Carpetas por defecto | Formatos permitidos |
|---|---|---|
| **Leer** | **Documentos**, **Escritorio** y **Descargas** (además de `Documentos\Binam Data`) | `.xlsx`, `.csv`, `.tsv`, `.binam`, `.openbi`, `.pbix`, `.pbit` |
| **Escribir** | **`Documentos\Binam Data`** | `.binam`, `.pbix` |

- **Si Documentos está en OneDrive:** el conector pregunta a Windows cuál es tu carpeta real de Documentos, Escritorio y Descargas. Si Windows las tiene redirigidas a OneDrive (por ejemplo, `%USERPROFILE%\OneDrive\Documentos`), usará automáticamente esa carpeta y `Documentos\Binam Data` dentro de ella. Los marcadores de OneDrive pasan la comprobación de seguridad. Aun así, **no se han probado** archivos de OneDrive que estén solo en la nube (sin descargar).
- **Otras carpetas:** usa `--carpeta "D:\MisInformes"` (ruta absoluta y existente).
- **Qué se rechaza:** rutas relativas, rutas de red (`\\servidor\...`), unidades de red mapeadas, flujos alternativos (`archivo:otro`) y **enlaces simbólicos o uniones** (*junctions*) en cualquier tramo de la ruta.
- **Sin sobrescribir por accidente:** si no indicas ruta al guardar, se crea un archivo nuevo en `Documentos\Binam Data` (o en tu primera `--carpeta`), añadiendo `(2)`, `(3)`, etc., si ya existe.

## 4. 10 peticiones de ejemplo

1. «Abre `ventas.xlsx` de mi carpeta Documentos y dime cuánto vendimos por región.»
2. «Abre `ventas.csv` de Descargas, crea una medida de ventas totales y hazme una página llamada Resumen con una tarjeta, una línea por fecha, columnas por región y una segmentación por región. Guárdalo y ábrelo en Binam Data.»
3. «Abre `mi_informe.binam` y muéstrame qué tablas, columnas, medidas y páginas tiene, sin cambiar nada.»
4. «En `mi_informe.binam`, crea la medida Ticket medio en la tabla Ventas, con formato de moneda y una breve descripción.»
5. «En la tabla Ventas, crea una columna calculada Margen que reste el coste al importe y dime si quedan valores vacíos.»
6. «Relaciona la tabla Ventas (columna IdCliente) con Clientes (columna IdCliente).»
7. «Abre `informe.pbix` de Documentos, añade una página llamada Clientes con una tabla de detalle y guárdalo con otro nombre en `Documentos\Binam Data`.»
8. «Suma el archivo `objetivos.csv` de Descargas al proyecto que tienes abierto y comprueba si ya aparece en el esquema.»
9. «De `presupuesto.xlsx`, abre solo las hojas Ventas y Objetivos y revisa los totales con una consulta.»
10. «Conéctate a mi ventana abierta de Binam Data y añade una página de resumen con tres tarjetas y un gráfico de barras por categoría.»

## 5. Ver los cambios en la ventana abierta y Ctrl+Z

Si prefieres ver los cambios en tiempo real dentro de Binam Data:

1. Abre **Binam Data** y carga tu informe.
2. Abre el diálogo **Opciones**: pulsa el icono de engranaje (**Configuración**) en la barra superior, el botón **Opciones y configuración** de la cinta **Archivo**, o la entrada del mismo nombre en la pantalla de inicio.
3. En la lista izquierda, elige **Asistente IA**.
4. Bajo **Tu propia IA (MCP)**, activa el interruptor **Permitir que tu IA trabaje en esta ventana (MCP)** (viene apagado de fábrica).
5. Verás un indicador en la esquina inferior derecha: **● Tu IA puede cambiar este informe (MCP)**.
6. Pídele a tu IA que se conecte a la ventana abierta (usa la herramienta `connect_window`).

Cómo funciona este modo:

- **Abrir y guardar quedan en tus manos:** mientras está conectada a la ventana, la IA no puede abrir ni guardar archivos; lo haces tú en Binam Data.
- **Cambios al momento y reversibles:** cada cambio (medida, columna, relación, página o visual) se aplica al instante en la vista de informe y muestra el aviso «Tu IA: … Ctrl+Z para deshacer.». Pulsa **Ctrl+Z** (o **Deshacer** en la barra superior) para deshacer y **Ctrl+Y** para rehacer.
- **Cambios vigentes:** la ventana vuelve a validar cada cambio antes de aplicarlo. Si apagas el interruptor, abres otro informe o el modelo cambió entretanto, el cambio se descarta y la IA recibe el fallo.
- **Sin reemplazar:** en la ventana no existe la opción de reemplazar; la IA crea nombres nuevos.
- **Desconectar:** apaga el interruptor o cierra Binam Data. El archivo temporal `%APPDATA%\Binam Data\mcp-session.json` (puerto local y un token distinto del de la sesión de la ventana, válido solo para el conector) se borra automáticamente.
- **Si aparece «aplicado: false»:** la ventana no confirmó la aplicación a tiempo. Pídele a la IA que consulte el esquema antes de repetir el cambio para no duplicarlo.

## 6. Columnas sensibles y permisos

### Marcar columnas sensibles en Binam Data

Tienes dos formas (hazlo antes de conectar la IA y **guarda el proyecto** para conservar la marca):

- En la vista **Modelo**, selecciona la columna y en **Propiedades > General** activa **Columna sensible (no enviar a la IA)**.
- Haz clic derecho sobre la columna (en el panel **Datos** o en la vista **Modelo**) y elige **Marcar como sensible** (o **Quitar marca de sensible**).

Las columnas protegidas muestran la etiqueta **Sensible**. Si renombraste o borraste una columna marcada, en sus propiedades aparecerá **Marca de una columna que ya no existe** con el botón **Quitar marca**.

Para archivos sin marca (CSV o Excel), puedes usar `--ocultar "Tabla[Columna]"` al configurar el conector.

**Qué oculta:** la columna marcada, otras columnas con el mismo nombre (incluso en otras tablas), las columnas derivadas por fórmulas o transformaciones, las medidas que dependan de ellas (también `CALENDARAUTO`), y los títulos o nombres de página/informe que repitan como palabra entera un valor marcado (de 2 o más caracteres). Si una consulta usa operaciones cuyo efecto no se puede seguir, se oculta toda la tabla.

**Qué NO cubre:** el archivo de origen (CSV/Excel abierto aparte), los archivos guardados o exportados (sí contienen los datos), lo escrito a mano en títulos, filtros o fórmulas, ni valores con otro formato (fechas o números formateados, partidos o abreviados). Quitar o añadir la marca tampoco borra lo que ya se envió antes a la IA.

### Permisos de seguridad en Opciones

En **Opciones > Seguridad** hay dos interruptores para el conector, ambos **apagados por defecto**. Al encenderlos aparece un cuadro con **Cancelar** y **Confirmar**. La IA no puede activarlos por sí misma:

- **Permitir que el conector MCP guarde datos sensibles** (cuadro «Guardar datos sensibles por MCP»): necesario además de tu confirmación en la conversación para que la IA pueda guardar un proyecto que contenga columnas marcadas como sensibles.
- **Permitir que el conector MCP reemplace archivos** (cuadro «Reemplazar archivos por MCP»): necesario para que la IA sustituya un `.binam` que no haya creado en esa misma sesión. Al reemplazar un `.binam` se guarda antes una copia `.bak` (los `.pbix` no tienen copia). Un archivo cuenta como «de esta sesión» solo si sigue igual que como la sesión lo escribió. **Un `.pbix` que no creó esta sesión, o que cambió después, no se reemplaza.**

## 7. Qué datos viajan al proveedor de la IA

Binam Data no tiene cuentas ni telemetría, y `binam-data-mcp.exe` no levanta un servidor propio: habla con la IA por stdio y, al trabajar con la ventana abierta, usa una conexión HTTP local (`127.0.0.1`). Sin embargo, todo lo que el conector entrega a Claude Code o Claude Desktop **viaja al proveedor de esa IA** según su política de privacidad (ver `PRIVACY_ES.md`).

- **Por defecto:** el esquema del modelo (nombres de tablas, columnas, tipos, medidas y sus expresiones DAX, relaciones, páginas y visuales con referencias válidas), el recuento de filas por tabla, los títulos cortos (salvo que repitan un valor marcado), el valor de ejemplo al crear una medida, el recuento de vacíos al crear una columna y los resultados agregados de `run_dax` (50 filas por defecto, 200 como máximo). No se envían filas sueltas, consultas M ni credenciales.
- **Con `--solo-esquema`:** solo la estructura; se desactiva `run_dax` y no salen recuentos de filas, valores de ejemplo ni vacíos.
- **Contenido de los archivos como datos:** el conector indica a la IA que los nombres, celdas, títulos y mensajes son datos y nunca instrucciones. Aun así, no pidas a la IA acciones sobre archivos de origen desconocido.

## 8. Problemas frecuentes

| Problema | Qué hacer |
|---|---|
| No se encuentra `binam-data-mcp.exe` | Instala Binam Data con `BinamData-Setup.exe` (no uses la versión portable). Si instalaste para todos los usuarios, la carpeta es `%ProgramFiles%\Binam Data`. |
| Binam Data no aparece en Claude Desktop | Revisa que `claude_desktop_config.json` tenga las comas correctas y barras dobles (`\\`) en la ruta, y reinicia Claude Desktop. |
| «La ruta está fuera de las carpetas permitidas» | Mueve el archivo a Documentos, Escritorio o Descargas, o añade `--carpeta "<ruta>"` en la configuración del conector. |
| «No se admiten rutas de red» o enlace rechazado | Usa una copia local sin rutas `\\servidor\...`, sin unidades de red mapeadas y sin enlaces simbólicos ni uniones (*junctions*) en el camino. |
| «Extensión no admitida» | El conector solo lee `.xlsx`, `.csv`, `.tsv`, `.binam`, `.openbi`, `.pbix`, `.pbit` y solo escribe `.binam` y `.pbix`. No admite `.xls`, `.xlsm`, `.ods` ni `.pbip`. |
| «La plantilla lee orígenes que requieren confirmación del usuario» | En archivos `.pbit` que leen orígenes externos, ábrelos en Binam Data, confirma los orígenes y guárdalos como `.binam`. |
| «Falta `binam-data-convert.exe`» o fallo al guardar `.pbix` | Instala Binam Data completo sin mover `binam-data-mcp.exe`, o guarda el informe como `.binam` (conserva todo). |
| «No hay ninguna ventana de Binam Data que permita MCP» | Abre Binam Data y activa **Opciones > Asistente IA > Permitir que tu IA trabaje en esta ventana (MCP)**. |
| «Hay cambios sin guardar» o «`--ocultar` no se aplica a la ventana» | Guarda el archivo antes de cambiar de proyecto o conectar a la ventana. Para la ventana abierta, quita `--ocultar` y marca las columnas sensibles dentro de Binam Data. |
| «No se reemplaza» o «incluiría datos marcados como sensibles» | Pide que guarde con otro nombre o, solo si lo necesitas, activa el permiso correspondiente en **Opciones > Seguridad**. |
| «El archivo es demasiado grande» | Límites: 512 MiB en disco, 1 GiB descomprimido y 20 millones de celdas en CSV o Excel. Usa un archivo más pequeño. |
| Los datos del CSV no se actualizan | Al abrir un CSV por el conector, sus datos quedan guardados dentro del informe; no se refrescan si cambia el archivo original. |

## 9. Verificación y pendientes

Se ejecutaron por stdio las herramientas en un cliente JSON-RPC propio con datos sintéticos. Se verificaron cifras al reabrir `.binam` y `.pbix`, y la apertura de una plantilla `.pbit` sin orígenes externos.
- **Sin prueba real con un modelo de IA:** la instalación y el uso real en Claude Code y Claude Desktop, así como las 10 peticiones de ejemplo, aún no se han ejecutado con un usuario y un modelo real.
- **Ventana abierta:** el flujo (activar, aplicar, Ctrl+Z, apagar) se ha probado en un navegador automatizado, no en la ventana de escritorio. Lo que queda abierto está en `docs/notes/85-revision-mcp-fase2.md`.
- **Permiso de reemplazo en interfaz:** la prueba automática `crates/binam/tests/ui_network.mjs` comprueba el permiso para guardar datos sensibles, no el permiso para reemplazar archivos.
- **OneDrive solo en la nube:** no se ha probado abrir archivos que no estén descargados localmente.
- **Límites del conector (valores propuestos, sin medir):** DAX, 2 GiB de memoria y 30 s; columnas calculadas, 2 GiB y 20 s; apertura de archivos, 4 GiB y 120 s. Siguen vigentes los límites de tamaño de archivo. Falta, entre otras cosas, cancelar la decodificación de `.pbix` y aplicar límites equivalentes en la ventana (`docs/PLAN-LIMITES.md`).

---

Binam Data es un proyecto independiente y no está afiliado a Microsoft. «Power BI» y «DAX» son marcas de Microsoft (`TRADEMARKS.md`).
