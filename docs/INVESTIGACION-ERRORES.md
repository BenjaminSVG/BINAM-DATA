# Informe automático de errores: investigación (2026-12-27)

## Opciones

| Opción | Qué es | A favor | En contra |
|---|---|---|---|
| Informe asistido | El programa guarda el error y abre una incidencia de GitHub ya rellenada | Sin servidor ni coste; el usuario ve todo antes de enviar | Requiere cuenta de GitHub; la incidencia es pública |
| Sentry (alojado) | SDK para Rust y JavaScript; `send_default_pii` apagado por defecto y `before_send` para depurar | Maduro, agrupa errores | Los datos van a un tercero |
| GlitchTip | Compatible con el SDK de Sentry; código abierto; alojado o propio | Plan gratis limitado (≈1.000 eventos/mes según terceros) | Límite bajo, o mantener un servidor |
| Bugsink | Compatible con el SDK de Sentry; propio o alojado | Ligero; plan gratis de ≈15.000 eventos/mes según terceros, 1 usuario | Licencia no OSI |
| Windows Error Reporting | Windows ya recoge los cierres inesperados | Sin código | Ver los datos pide Partner Center y firmar con certificado; solo cierres, no errores de la interfaz |

Las cifras de planes gratis vienen de comparativas, no de las páginas de precios: hay que confirmarlas.

## Reglas para que sea seguro
1. Nada se envía sin permiso: apagado por defecto y el programa funciona igual si se rechaza.
2. Nunca volcados de memoria (minidumps): pueden contener los datos del informe.
3. Lista de lo permitido, no de lo prohibido: versión, Windows, tipo de error, traza del código propio. Sin celdas, nombres de tablas, rutas, consultas, conexiones ni usuario.
4. Depurar en el equipo, antes de enviar, y mostrar el texto exacto.
5. Respetar el interruptor de red del programa; HTTPS; límite de envíos.
6. Explicar en `SECURITY.md` qué se recoge, dónde y cuánto tiempo.

## Recomendación
- **Paso 1:** informe asistido. Capturar pánicos de Rust y errores de JavaScript en un registro local y ofrecer «Copiar» y «Informar en GitHub». No rompe la promesa de que los datos no salen del equipo.
- **Paso 2:** si hace falta volumen, envío opcional a GlitchTip o Bugsink con las reglas de arriba.

Un mensaje de error puede llevar datos del usuario (por ejemplo, un nombre de columna): en el paso 2 se envía un código de error, no el texto libre.

## Fuentes
- https://docs.sentry.io/platforms/rust/data-management/sensitive-data
- https://betterstack.com/community/comparisons/glitchtip-vs-bugsink/
- https://electronjs.org/docs/latest/tutorial/crash-reporting
- https://learn.microsoft.com/windows/win32/appxpkg/windows-desktop-application-program
- https://bun.com/blog/bun-report-is-buns-new-crash-reporter
- https://bugzilla.mozilla.org/show_bug.cgi?id=1733573
