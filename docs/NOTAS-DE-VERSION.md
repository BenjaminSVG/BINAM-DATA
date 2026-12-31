# Notas de versión de Binam Data

## 0.1.1

Versión de velocidad y memoria. Los gráficos de sumas pintan y filtran entre 2,5 y 4 veces más rápido con 1 millón de filas, y abrir, guardar e importar Excel o CSV usan mucha menos memoria. Detalle en https://github.com/BenjaminSVG/BINAM-DATA/releases/tag/v0.1.1

Speed and memory release. Sum visuals paint and filter 2.5 to 4 times faster with 1 million rows, and opening, saving and importing Excel or CSV use far less memory.

## 0.1.0

Binam Data reúne la preparación de datos, el modelado y la edición de informes en una aplicación local para Windows.

- **Informes y modelos.** Gráficos, tablas, matrices, filtros, relaciones y medidas DAX. El formato de trabajo es `.binam`. Hay importación y exportación de formatos de intercambio con cobertura parcial.
- **Datos y actualización.** Editor de consultas M, importación desde archivos y bases de datos y actualización programada de proyectos locales mediante el Programador de tareas de Windows.
- **Mapas.** El mapa base funciona sin conexión. ArcGIS puede suministrar teselas en línea con una clave y permiso de red. Azure Maps también puede suministrar teselas en línea con clave y permiso de red.
- **IA.** Asistente con proveedor configurable y conector MCP local. El modo de ventana abierta permite aplicar cambios al proyecto y deshacerlos desde la interfaz.
- **Compartir.** PDF, PowerPoint interactivo (un clic en un dato muestra el informe filtrado, sin complementos), publicación en la web en tu cuenta de GitHub con datos cifrados y caducidad, y carpetas compartidas con historial.
- **Protección.** Contraseña opcional para el archivo `.binam` y para las carpetas compartidas. Si se pierde, no se puede recuperar.
- **Idiomas y errores.** Interfaz en español e inglés. Si algo falla, el programa arma un informe de error que tú revisas; nada se envía solo.
- **Distribución.** El empaquetado genera instalador, ejecutable portátil y sumas SHA-256. Requieren Windows 10 u 11 de 64 bits con WebView2. Los ejecutables salen sin firma de forma predeterminada. Comprueba el hash antes de abrirlos siguiendo el [README](../README.md). Para informar de un fallo de seguridad, consulta el [canal privado](../SECURITY.md).

La [guía de usuario](GUIA-USUARIO.md) y la [guía del conector](GUIA-CONECTOR.md) describen los flujos. La [matriz de compatibilidad](../PARITY.md) documenta cobertura y pruebas. La guía registra pruebas automáticas del conector y deja pendiente una prueba con un modelo real. También quedan pendientes comprobaciones de actualización programada con servicios web reales y determinadas conexiones remotas de bases de datos. Esta revisión documental se hizo por lectura del código y de los registros de pruebas existentes.
