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

## Acciones con confirmación

AI Chat ofrece las herramientas de escritura del conector MCP (`ai_actions::WRITES`) con la misma validación (`Project::propose`). El servidor nunca modifica el proyecto:

1. El modelo pide la acción. El turno se detiene y el evento SSE `actions` trae `{turn, calls}`.
2. La ventana pide `POST /api/ai/actions {turn, call}`, que valida contra el modelo de ese momento y devuelve la propuesta.
3. El usuario pulsa Aplicar o Descartar. La ventana aplica con el deshacer de siempre y lo registra en `/api/ai/proposals/{id}/…`.
4. `POST /api/ai/chat {resume: turn}` entrega al modelo lo que pasó con cada llamada.

Máximo `MAX_TOOL_CALLS` llamadas por turno. Sin nivel de agregados no se ofrecen `run_dax` ni `validate_dax`. Si un modelo rechaza la petición con herramientas, se repite sin ellas.

## Limpieza de datos

Las herramientas de limpieza (AI Chat y conector MCP) trabajan sobre la **tabla ya cargada**, venga del origen que venga y también tras reabrir el proyecto: no releen archivos, red ni credenciales. Cada paso se añade al M de la consulta (para que Actualizar lo repita con el origen que el usuario autorice) y se aplica al momento a los datos. Las tablas sin consulta (CSV arrastrado, `open_file` de CSV o TSV) se limpian igual, pero no hay nada que actualizar.

- Deshacer usa copias en memoria, solo de la sesión: el archivo guardado no conserva lo que la limpieza quitó. Tras reabrir o actualizar, deshacer un paso cambia la consulta y pide actualizar; en una tabla sin consulta se rechaza.
- Si los datos no corresponden al M (deshacer sin copia, M editado sin cargar), no se admite otra limpieza hasta actualizar.
- No se puede quitar ni renombrar una columna usada en una relación. No se limpian tablas calculadas ni DirectQuery.
- En los filtros `>`, `<` y «contiene», una celda vacía no cumple la condición (`?? false`).

## Claude (Messages API)

Si la dirección acaba en `/messages` (o el servidor es `api.anthropic.com`), `binam_ai` habla la Messages API: clave en `x-api-key`, `anthropic-version: 2026-10-21`, `max_tokens` 16000 y herramientas con `input_schema`. Solo con clave de API; no hay inicio de sesión de claude.ai. No se guardan ni se devuelven bloques `thinking`: la API permite omitirlos todos y el prompt de sistema cambia al reanudar. Una negativa (`refusal`) se muestra como error y una llamada cortada por `max_tokens` no se ejecuta. Probado solo con un proveedor falso local, no contra Anthropic.

## Programas ya instalados: Codex, OpenCode y Claude Code (solo Windows)

El perfil puede usar `provider: "codex"` u `"opencode"`: Binam lanza el ejecutable nativo instalado (nunca un `.cmd`) y lo trata como **solo un modelo de texto**. Las llamadas a herramientas llegan como JSON `{reply, tool_calls}` y pasan por el mismo bucle, la misma confirmación Aplicar/Descartar, los niveles de datos y las columnas sensibles. El código está en `crates/binam_ai/src/cli.rs`.

- **Sin herramientas propias.** Codex: funciones desactivadas, `--sandbox read-only`, `--ignore-user-config`, `--strict-config` y un catálogo de modelos derivado del suyo sin modo código, consola, parches ni subagentes. OpenCode: `permission` y `tools` denegados en `OPENCODE_CONFIG_CONTENT`, `--pure` y sin complementos. No hay shell intermedia; argumentos separados y conversación por la entrada estándar.
- **Autocomprobación.** Antes del primer uso se lanza el programa contra un proveedor falso en `127.0.0.1` con las mismas opciones; si la petición al modelo declara alguna herramienta, no se usa. Durante el turno, cualquier actividad de herramientas lo corta.
- **Aislamiento.** Entorno vacío salvo lo imprescindible, carpeta de trabajo temporal vacía, 180 s y 1 MiB como máximo y un grupo de trabajo de Windows que mata el árbol de procesos al terminar o cancelar. OpenCode carga complementos de `.opencode` en cualquier carpeta superior aunque se le diga que no: si la hay, no se usa.
- **Sesión.** La hace el usuario en el programa oficial con la orden que muestra Opciones, en `%APPDATA%\Binam Data\ai-cli\<programa>`. Binam no lee esas carpetas. No se reutiliza la sesión ni la configuración habitual del programa (Codex enviaría el `AGENTS.md` del usuario).
- **Red.** Cuentan como proveedor en internet: exigen «Permitir conexiones de red», se bloquean con `BINAM_NO_NETWORK` y elegirlos pide confirmación. El programa hace sus propias conexiones (OpenCode, por ejemplo, puede descargar `ripgrep` la primera vez), fuera del control de destinos de Binam.
- `BINAM_CODEX_EXE` y `BINAM_OPENCODE_EXE` fijan la ruta del ejecutable.

Verificado el 2026-12-28 con Codex 0.163.0-alpha.11.2 y OpenCode 1.19.6: con un proveedor falso, ambos envían una lista de herramientas vacía y rechazan las llamadas inventadas (consola, escritura, lectura, web). Falta un turno completo con un modelo real (las dos cuentas estaban sin cupo). Claude Code se aísla de otra forma: ver abajo (lo que dicen las viñetas anteriores sobre entorno y sesión no se le aplica).

Pruebas: `cargo test -p binam_ai`, `cargo test -p binam` (`tests/ai_cli.rs` con `examples/programa_falso.rs`) y, con los programas reales, `cargo test -p binam --test ai_cli -- --ignored`.

## Claude Code instalado (`provider: "claude"`)

En Opciones aparece como «Programa instalado», con la frase «Ejecuta Claude Code». Binam lanza el `claude.exe` que ya tiene el usuario (`BINAM_CLAUDE_EXE`, `%USERPROFILE%\.local\bin`, el paquete npm o el `PATH`); no lo incluye, descarga, instala, actualiza ni modifica.

- **Opciones usadas, todas documentadas:** `-p --safe-mode --tools "" --strict-mcp-config --disable-slash-commands --no-session-persistence --no-chrome --permission-mode dontAsk --max-turns 1 --output-format stream-json --verbose --system-prompt …` y `--model` si se indica. No se usa `--bare` ni `--setting-sources`: anularían métodos de inicio de sesión (`apiKeyHelper`, `env` de los ajustes, la sesión guardada).
- **Entorno:** el del usuario entero (incluidas `ANTHROPIC_*`, `CLAUDE_*`, `AWS_*`, Google, Azure y `CLAUDE_CONFIG_DIR`), quitando solo las `BINAM_*`. Se arranca en una carpeta temporal vacía.
- **Comprobaciones:** antes del primer uso, contra un proveedor falso en `127.0.0.1` (carpeta de configuración nueva y clave inventada, solo en esta comprobación), la petición no puede declarar herramientas. En cada turno el evento inicial debe declarar `tools` y `mcp_servers` vacíos, y cualquier intento de usar una herramienta corta el turno.
- **Límite conocido:** los hooks, la línea de estado y los complementos forzados de la **configuración administrada por la organización** siguen activos en `--safe-mode`. Son del administrador del equipo y Binam no intenta saltarlos.

Verificado el 2026-12-28 con Claude Code 2.1.354 contra proveedores falsos locales y credenciales inventadas: lista de herramientas vacía; no se cargan CLAUDE.md, hooks ni MCP del usuario; una llamada `Bash` inventada se rechaza y no ejecuta nada; funcionan `ANTHROPIC_API_KEY`, `apiKeyHelper`, `env` de los ajustes, `CLAUDE_CODE_OAUTH_TOKEN`, Vertex y Foundry; Bedrock envía la petición al servicio (el proveedor falso no imita su respuesta binaria) y una sesión `/login` guardada se lee (el token inventado se rechaza al renovarlo). No probado: ningún turno con una cuenta real ni los conectores de claude.ai, que solo existen con sesión real (los cubre la comprobación de cada turno).

Prueba con el programa real: `cargo test -p binam --test ai_cli -- --ignored real_claude`.

## Condiciones de Anthropic

Leídas el 2026-12-28: [Legal and compliance de Claude Code](https://code.claude.com/docs/en/legal-and-compliance) (sin fecha de vigencia), [Commercial Terms](https://www.anthropic.com/legal/commercial-terms) y [Usage Policy](https://www.anthropic.com/legal/aup) (vigente desde el 2026-12-08). Esto no es asesoría legal. Pueden cambiar: hay que releerlas antes de cada publicación.

| Obligación | Cómo se cumple |
|---|---|
| Ejecutar o preinstalar Claude Code en un producto exige aceptar los Commercial Terms («unless we've mutually agreed otherwise») | **Pendiente del autor**: el código no puede aceptarlos (duda 2) |
| «The Claude Code binary must not be modified»; instalado y ejecutado como lo publica Anthropic | Se lanza el ejecutable instalado, solo con opciones documentadas; no se distribuye ni se toca |
| No quitar, desactivar ni restringir ningún método de inicio de sesión | Entorno y configuración del usuario intactos; sin `--bare` ni `--setting-sources`. Solo la autocomprobación local usa configuración aparte, y no sirve para conversar |
| No pagar, revender ni intermediar el uso; cada usuario usa sus credenciales y se le factura a él | Binam no tiene clave, servidor ni cobro; el programa habla directamente con su servicio |
| No ofrecer inicio de sesión de Claude.ai en la aplicación | No hay botón ni orden de inicio de sesión; se hace en el propio programa |
| No recoger, guardar ni intermediar credenciales o tokens de sesión | Binam no abre `.credentials.json`, `settings.json` ni variables de credenciales; el proceso hijo las hereda |
| Se puede decir en texto que ejecuta Claude Code; no usar «Claude Code» ni «Anthropic» ni logotipos en nombres de funciones, ni sugerir respaldo o asociación | La opción y el perfil se llaman «Programa instalado»; la frase «Ejecuta Claude Code» es texto corriente; sin logotipos; aviso de no afiliación en Acerca de, README y `TRADEMARKS.md`. El valor interno `claude` no se muestra |
| Commercial D.2: usuarios y cliente cumplen la Usage Policy y las regiones admitidas | Aviso en AI Chat con enlace a la política; las regiones dependen de la cuenta del usuario |
| Commercial D.3: avisar a los usuarios de que los hechos de las respuestas pueden ser falsos o anticuados y no deben darse por ciertos sin comprobar | Aviso siempre visible en AI Chat, con cualquier proveedor |
| Commercial D.4: no construir un producto competidor, entrenar modelos con la salida, revender ni hacer ingeniería inversa | Binam es una herramienta de informes; no entrena, no revende; la integración usa solo la interfaz documentada |
| AUP: declarar que se conversa con una IA | El panel se llama «AI Chat» y el aviso dice «Respuestas de IA» |
| AUP, alto riesgo: persona cualificada que revise y aviso a la persona afectada | El aviso lo recuerda para salud, leyes, dinero y empleo; cumplirlo es del usuario |
| AUP: no falsear qué producto o cliente se usa ni encaminar peticiones por suscripciones de consumo | No se alteran cabeceras ni identificación: es el propio programa quien se presenta. Sobre las suscripciones, duda 1 |
| AUP: no eludir restricciones del producto | Las opciones solo quitan capacidades; no se toca ningún límite ni control |

### Dudas sin resolver

No se dan por resueltas a favor de Binam. Conviene preguntarlas a Anthropic (el propio texto remite a ventas) antes de publicar.

1. **Suscripciones Free, Pro, Max y Ultra.** La página legal dice que no se permite a terceros «route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users», que los desarrolladores «should use API key authentication», y la AUP prohíbe «services that route requests through consumer subscriptions». La misma página dice que eso no impide que el usuario inicie sesión con su suscripción en el binario sin modificar, también cuando una plataforma lo aloja, y prohíbe restringir ese método. Binam no está claramente en ninguno de los dos casos: es su interfaz la que envía las peticiones al programa del usuario. **Es la duda que puede impedir publicar esta opción.**
2. **Si esto cuenta como «running Claude Code in your products».** Binam no lo preinstala ni lo aloja, pero sí lo ejecuta. Se asume que las condiciones se aplican; el autor tendría que aceptar los Commercial Terms, que además dicen que «are not for consumer use», mientras los usuarios con planes personales se rigen por los Consumer Terms (no revisados aquí).
3. **Uso ordinario.** Los límites anunciados de los planes suponen «ordinary, individual usage of Claude Code and the Agent SDK»; no está dicho si un chat de otra aplicación lo es.
4. **Dónde avisar (D.3).** Se avisa en el panel; no está claro si además debe figurar en la licencia o en condiciones de uso propias.
5. **Ajustar el comportamiento.** `--safe-mode`, `--tools ""` y el resto no modifican el binario ni la autenticación, pero la página no dice expresamente que un tercero pueda pasarlas.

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
4. **Nombre de la función**. El panel y los botones se llaman «AI Chat»; la categoría de Opciones sigue siendo «Asistente IA».
5. **Ajustes predefinidos** (solo nombre y dirección): OpenAI, Mistral, Gemini (interfaz compatible con OpenAI; se devuelve su `extra_content`, donde va la firma de razonamiento), DeepSeek, Qwen (DashScope internacional; Alibaba recomienda ya un dominio por espacio de trabajo, que se puede escribir a mano), Kimi, MiniMax, Ollama y Claude (Anthropic). Con `api.openai.com` se envía `max_completion_tokens`. Direcciones revisadas en la documentación oficial de cada proveedor el 2026-12-28.
