# Contribuir a Binam Data

[English](#contributing-to-binam-data)

Para informar de un error, indica tu versión de Binam Data y Windows, los pasos para reproducirlo y el resultado que esperabas. Si puedes adjuntar un proyecto mínimo con datos sintéticos, será más fácil verificar el problema. Si el error afecta a la seguridad, sigue las instrucciones de [SECURITY.md](SECURITY.md).

## Preparar un cambio

1. Usa los requisitos del [README](README.md) para preparar el entorno. La [guía de desarrollo](docs/DESARROLLO.md) describe la estructura del repositorio y las pruebas.
2. Haz el cambio en una rama y separa los cambios independientes en commits pequeños. Para funciones DAX o M, añade casos que cubran el comportamiento y documenta la evidencia de compatibilidad cuando corresponda.
3. Ejecuta las pruebas de los componentes afectados desde la raíz. Por ejemplo, `cargo test -p dax_eval` para el motor DAX o `cargo test -p pq_m` para el editor de consultas. El convertidor tiene su propio workspace en `ext/dashcraft`.
4. En la solicitud de cambios, explica qué problema resuelve, qué probaste y qué queda pendiente. Para cambios visuales, incluye capturas con datos de ejemplo.

Usa material propio o con permiso de redistribución. Conserva las licencias y atribuciones de los componentes incorporados y actualiza los [avisos de terceros](THIRD_PARTY_NOTICES.md) cuando cambien las dependencias o los activos. Mantén fuera de los commits las credenciales, los datos privados y los informes de muestra de terceros sin permiso de redistribución.

Parte de la compatibilidad de formatos se estudió mediante análisis estático de binarios instalados para interoperabilidad. Los [avisos de terceros](THIRD_PARTY_NOTICES.md) documentan los portes de código publicados por Microsoft con licencia MIT.

## Contributing to Binam Data

For bug reports, include your Binam Data and Windows versions, steps to reproduce, and expected behavior. Attach a minimal project with synthetic data if you can. Report security issues through [SECURITY.md](SECURITY.md).

1. Set up your environment using the [English README](README.en.md). The [development guide](docs/DESARROLLO.md) (Spanish) describes the repository and its tests.
2. Work on a branch and keep independent changes in small commits. For DAX or M functions, add cases for the behavior and document compatibility evidence where applicable.
3. Run the relevant checks, such as `cargo test -p dax_eval` or `cargo test -p pq_m` from the repository root. The converter has its own workspace in `ext/dashcraft`.
4. Explain the problem, what you verified, and any remaining work in the pull request. Include screenshots with sample data for visual changes.

Use material you own or have permission to redistribute. Preserve licenses and attribution, update the [third-party notices](THIRD_PARTY_NOTICES.md) when dependencies or assets change, and keep credentials, private data, and unauthorized third-party reports out of commits.
