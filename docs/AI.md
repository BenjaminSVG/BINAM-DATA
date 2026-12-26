# Plan: IA con clave propia en Binam Data

Estado al 2026-11-30: **fases A y B implementadas en el servidor**. Las fases C–F siguen en planificación.

## Objetivo

Que cada usuario pueda conectar **su propia clave de API** de un proveedor de IA (o un modelo local) y usar un asistente dentro de Binam Data, con las funciones que Power BI ofrece con Copilot, pero con control total sobre qué datos salen del equipo. Sin la IA configurada, Binam Data funciona igual que hoy: la IA es opcional y no hay telemetría ni cuenta.

## Lo que ofrece Power BI (referencia de paridad)

| Función de Power BI | Qué hace | Equivalente Binam Data |
|---|---|---|
| Panel Copilot (chat) | Preguntas sobre el informe y el modelo | Panel «Asistente IA» lateral |
| Crear páginas de informe | Genera visuales a partir de una petición | Herramienta `add_visual` / `add_page` |
| Resumen del informe / visual | Texto que resume lo que se ve | `summarize_page`, `summarize_visual` |
| Narrativa inteligente | Texto dinámico con cifras clave | El visual Narrativa ya existe; el asistente la redacta |
| Sugerir medidas / medidas rápidas | Propone DAX | `suggest_measure` con validación en el motor |
| Vista de consultas DAX con Copilot | Escribe y explica consultas DAX | Botón «Escribir con IA» y «Explicar» en la vista DAX |
| Descripciones de medidas | Autogenera descripciones | `describe_measure` / `describe_table` |
| Preparar datos para IA | Sinónimos, descripciones, esquema simplificado | Metadatos del modelo (`meta`) que el asistente usa como contexto |
| Respuestas verificadas | Respuestas fijas aprobadas | Lista de preguntas guardadas con su consulta aprobada |
| Q&A de lenguaje natural | Pregunta y obtén visual | El visual Q&A usa el asistente cuando hay IA y las reglas locales si no |
| Copilot en Binam Queries | Pasos M a partir de texto | `suggest_m_step`, comprobado contra el motor `pq_m` antes de insertarlo |

## Proveedores

Una sola interfaz (`trait Provider`) con estos adaptadores:

1. **Compatible con OpenAI** (`/v1/chat/completions`): cubre OpenAI, Groq, OpenRouter, Together, Mistral, DeepSeek y **OmniRoute** local (`http://127.0.0.1:20128`). Base URL y modelo configurables.
2. **Anthropic** (`/v1/messages`).
3. **Google Gemini** (`generateContent`).
4. **Local** con Ollama o LM Studio (también compatibles con OpenAI, en `localhost`): ningún dato sale del equipo.

El usuario elige proveedor, modelo y clave en *Archivo > Opciones > IA*. Botón «Probar conexión». Se pueden guardar varios perfiles y elegir uno por informe.

## Claves y almacenamiento

- La clave **no** va en el archivo `.binam` ni en el JSON del informe, para que no se filtre al compartir.
- Windows: Administrador de credenciales mediante el almacén de F6b, cifrado por el sistema y con una entrada de IA por origen. `settings.json` guarda solo la configuración pública del perfil activo.
- En otros sistemas se puede usar un proveedor local sin clave. El almacenamiento de credenciales fuera de Windows queda pendiente.
- La clave no se registra en logs, ni se envía a ningún otro destino que el proveedor elegido.

## Qué datos salen del equipo (privacidad)

Principio: **mínimo necesario y con consentimiento visible**.

Niveles que el usuario elige (por defecto el 1):

1. **Solo esquema**: nombres de tablas, columnas, tipos, medidas (con su DAX), relaciones. Sin filas.
2. **Esquema + agregados**: además, resultados de consultas que el asistente ejecuta (sumas, conteos), limitados a N filas (por defecto 50).
3. **Muestras de filas**: hasta N filas de ejemplo por tabla, solo si el usuario lo activa y lo confirma por sesión.

Reglas:
- Columnas marcadas como sensibles (propiedad de columna) nunca se envían en ningún nivel.
- Antes de cada envío, el panel muestra qué se enviará («Ver contexto enviado»).
- Contador local de tokens y coste estimado; sin enviar nada a terceros.
- Con modelo local, todos los niveles están permitidos sin aviso de salida de datos.
- Se actualizan `PRIVACY.md` y `PRIVACY_ES.md`: el único tráfico de red nuevo es hacia el proveedor que el usuario configura.

## Arquitectura

```
UI (panel IA, botones en cinta, vista DAX, Binam Queries)
        │  /api/ai/*   (SSE para streaming)
        ▼
crates/binam_ai  ── Provider (OpenAI-compat, Anthropic, Gemini, local)
        │             Orquestador de herramientas (bucle agente acotado)
        ▼
Herramientas (solo las que el motor local puede ejecutar)
  get_schema · run_dax (solo lectura, con límite de filas) · validate_dax
  propose_visual · propose_page · propose_measure
  validate_m · list_visuals · edit_visual · set_filter · explain · summarize
```

- **Cliente HTTP**: https con `rustls` (ver decisión pendiente sobre https; aquí es imprescindible). Solo se permiten los destinos del perfil activo; nada más.
- **Bucle agente**: el modelo propone llamadas a herramientas; el orquestador las ejecuta localmente; máximo de pasos y de tokens por petición; cancelable.
- **Salida estructurada**: las modificaciones (visual, medida, paso M) se devuelven como JSON validado contra el esquema de Binam Data, nunca como código ejecutado a ciegas.
- **Validación en el motor**: todo DAX se comprueba con `dax_eval` y todo M con `pq_m` antes de mostrarse como aplicable; si falla, se reenvía el error al modelo (hasta 2 reintentos).

## Seguridad

- **Inyección de instrucciones desde los datos**: el contenido de celdas y nombres es dato no confiable; va marcado como tal en el prompt y las herramientas de modificación exigen confirmación.
- **Aprobación humana**: cambios al informe o al modelo se muestran como «propuesta» con vista previa y botones Aplicar / Descartar. Integrado con deshacer/rehacer global.
- **Solo lectura por defecto**: `run_dax` solo ejecuta `EVALUATE`; nunca escribe.
- **Sin ejecución de código**: no hay R/Python ni shell; el asistente solo usa las herramientas listadas.
- **Límites**: tamaño de contexto, filas, tiempo y coste por petición.
- **Sin acceso a archivos del equipo** ni a otras ventanas.

## Experiencia de usuario

- Panel «Asistente IA» como el de Copilot en Desktop: chat, sugerencias iniciales según el modelo, botones «Resumir esta página», «Crear una página sobre…», «Sugerir medidas».
- Botones contextuales: en la vista DAX («Escribir con IA», «Explicar consulta»), en Nueva medida, en Binam Queries («Describir los pasos»), en propiedades de tabla y medida («Generar descripción»).
- Indicador visible del proveedor, modelo y nivel de datos activo; icono de «datos salen del equipo» cuando aplica.
- Si no hay clave: el panel guía a configurarla y explica las opciones gratuitas y locales.
- Textos en español como Desktop; el idioma de respuesta sigue al del usuario.

## Fases

| Fase | Contenido | Criterio de aceptación |
|---|---|---|
| A. Base | `binam_ai`, `Provider` OpenAI-compat y local, https con rustls, almacén de claves, Opciones > IA, probar conexión, contexto de esquema | Chat simple contra OmniRoute/Ollama con streaming; la clave no aparece en el proyecto |
| B. Herramientas | `get_schema`, `run_dax`, `validate_dax`, bucle agente acotado, nivel 1 y 2 de datos, panel de contexto enviado | Pregunta de negocio respondida con una consulta DAX real, verificable |
| C. Crear | `propose_visual`, `propose_page`, `propose_measure`, propuestas con vista previa y deshacer | «Crea una página de ventas por región» genera visuales válidos y reversibles |
| D. Resúmenes y descripciones | Resumir página/visual, narrativa, descripciones de medidas, sinónimos | Resultados guardados en `meta` y visibles en los visuales |
| E. DAX y M | Escribir/explicar DAX, sugerir pasos M, respuestas verificadas | DAX y M propuestos pasan el motor antes de aplicarse |
| F. Proveedores y endurecimiento | Anthropic y Gemini, perfiles múltiples, contador de coste, pruebas de inyección, documentación | Batería de pruebas de seguridad y de contratos de proveedor en verde |

En la fase A el chat transmite texto mediante SSE y el historial puede incluir hasta 100 mensajes. Los mensajes enviados, incluido el esquema opcional, tienen un límite de 128 KiB de JSON UTF-8. El evento final informa el número de tablas incluidas y los bytes de ese JSON. El servidor cancela la conexión con el proveedor al detectar el cierre del flujo del cliente.

En la fase B, `schema` sigue siendo el nivel inicial. Para cambiar a `aggregates`, el cliente confirma el envío de resultados DAX. `GET /api/ai/context?include_schema=true` muestra el mensaje de sistema exacto, su tamaño y las herramientas ofrecidas. En el chat, los eventos `tool_call` identifican la llamada y sus argumentos. `tool_result` informa de su estado, número de filas, nombres de columnas y truncamiento. El proveedor recibe los resultados, con un máximo configurable de 1 a 200 filas (50 por defecto), 512 bytes UTF-8 por celda de texto y un límite de tamaño por resultado. El evento `done` informa también las llamadas realizadas y las filas enviadas.

Las consultas admiten un único `EVALUATE` agregado de solo lectura. El motor trabaja sobre una copia del modelo que excluye las columnas sensibles y sus relaciones. Las expresiones que dependen de ellas pueden fallar o dar resultados distintos del modelo completo. El chat espera hasta 20 s por evaluación DAX y dedica hasta 30 s a herramientas, con un máximo de seis llamadas de lectura por turno. El motor comprueba el plazo y el cierre del chat durante la evaluación y los bucles de filas. El cálculo se interrumpe en el siguiente punto de comprobación y el hilo libera su cupo al terminar.

En la fase C, con el asistente habilitado y el nivel `aggregates`, el servidor valida hasta 10 propuestas por turno y 12 visuales por página propuesta. Cada propuesta válida llega en el evento SSE `proposal` con `id`, `kind`, `summary` y `payload`. Los campos deben existir en el esquema permitido. La validación local de medidas usa una lista cerrada de funciones DAX y aporta un ejemplo en `payload.sample_value`. Los títulos y descripciones se envían como texto plano.

El usuario decide en la vista previa. El cliente realiza la edición y registra el resultado mediante `POST /api/ai/proposals/{id}/applied` con `{ok, error?}`, o descarta mediante `POST /api/ai/proposals/{id}/discarded`. Ambas rutas exigen el token de sesión y solo registran la decisión. El servidor conserva hasta 100 registros en memoria. El cliente integra la edición con el deshacer normal de Binam Data.

## Pruebas

- **Proveedor falso local** (servidor de pruebas que imita OpenAI/Anthropic/Gemini) para pruebas deterministas sin red ni clave.
- Pruebas de contrato por proveedor (formato de petición, streaming, errores 401/429).
- Pruebas de seguridad: instrucciones maliciosas en celdas, claves ausentes del JSON, límite de filas, columnas sensibles excluidas, cancelación.
- Pruebas de interfaz con el proveedor falso (panel, propuestas, aplicar y deshacer).
- Evaluación con un conjunto de preguntas sobre los modelos de ejemplo, comparando con la consulta esperada.

## Decisiones aplicadas en la fase A

1. **Red**. Se usa HTTPS con rustls y las comprobaciones de destino de F6b para el perfil activo, sin seguir redirecciones. Los destinos remotos requieren «Permitir conexiones de red» y se bloquean con `BINAM_NO_NETWORK=1`. HTTP está disponible en `localhost` y `127.0.0.1`.
2. **Nivel de datos por defecto**. Solo esquema, con opción de omitirlo para un mensaje.
3. **Proveedor inicial**. Compatible con OpenAI, incluidas las interfaces de OmniRoute y Ollama.
4. **Nombre de la función**. «Asistente IA».
