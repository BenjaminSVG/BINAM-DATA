# Renombrado a Binam Data

**Binam Data** es el nombre que aparece en las ventanas y accesos directos.
**Binam Data Analysis** aparece en Acerca de, los títulos de los README y el
instalador. Las descargas y los avisos privados de seguridad apuntan al
repositorio `BenjaminSVG/BINAM-DATA`.

## Aplicar sobre main

Con Python 3 y Pillow instalados, copia o incorpora `tools/renombrar-marca.py`
y ejecuta desde la raíz:

```powershell
python tools/renombrar-marca.py
```

El script trabaja sobre los archivos versionados y regenera el arte que tiene
entradas disponibles. Se puede volver a ejecutar. Conviene revisar el diff y
añadirlo a Git tras el cambio. `tools/copia-publica.ps1` exporta el commit actual
a `D:\BINAM-publico` por defecto.

## Nombres y compatibilidad

- Escritorio `BinamData.exe`, conector `binam-data-mcp.exe`, conversor
  `binam-data-convert.exe`, servidor web `binam`, instalador
  `BinamData-Setup.exe` y ejecutable portátil `BinamData-portable.exe`.
- Paquetes y módulos internos con prefijo `binam`. El servidor, la entrada de
  configuración y la skill MCP usan `binam-data`. Las variables con prefijo
  `OPENBI_` se llaman ahora `BINAM_`.
- Windows asocia `.binam` con `BinamData.Project`. Los nuevos proyectos se
  guardan en `.binam`. La aplicación sigue abriendo archivos `.openbi` y
  `.openbi.json`. El conector también abre `.openbi`. Guarda una copia en
  `.binam` si quieres cambiar la extensión. Las claves serializadas y las
  anotaciones de formatos que contienen el nombre anterior se conservan por
  compatibilidad.
- Los ajustes, los datos y las tareas usan carpetas llamadas `Binam Data`.
  Los destinos del Administrador de credenciales empiezan por `Binam Data/`.
  Las instalaciones, ajustes, tareas y credenciales existentes se quedan en
  sus ubicaciones anteriores. Después del cambio hay que configurar de nuevo
  las credenciales, las tareas y el cliente MCP según corresponda.

## Arte

- **Regenerado.** Cabeceras, bienvenida y desinstalación del instalador, con
  variantes de DPI, mediante `installer/generate-installer-art.py`. El icono de
  proyecto `.binam` lleva las iniciales BD y se genera con
  `installer/generate-fileicons.py`. El script produce un logotipo provisional
  que combina el símbolo existente con el texto «Binam Data».
- **Pendiente de identidad aprobada.** Sustituir el símbolo de Open Orbit y
  sus variantes de escritorio, web, favicon e instalador cuando esté disponible
  el manual de Binam Data. `installer/generate-brand.py` necesita ese manual y
  presupone una composición concreta de sus imágenes. Revisar también el
  logotipo provisional y regenerar los gráficos derivados tras sustituirlo.

## Verificación pendiente

Compilar, ejecutar la aplicación y el conector, y probar instalación,
asociación de archivos y desinstalación en Windows.

## Pasar de OpenBI a Binam Data

1. En OpenBI, quita las actualizaciones programadas. Una tarea antigua y Binam Data podrían escribir el mismo proyecto a la vez.
2. Desinstala OpenBI y marca el borrado de la configuración.
3. Instala Binam Data y configura de nuevo credenciales, tareas y conector.
4. Si usabas el conector, quita el anterior (`claude mcp remove openbi` y la carpeta `skills\openbi`).

Las credenciales `OpenBI/` que queden se borran a mano en el Administrador de credenciales de Windows.
