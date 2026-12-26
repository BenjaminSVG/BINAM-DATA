# Diseño de la red saliente de Binam Data (F6)

Estado de F6a/F6b (2026-11-30): web y OData admiten HTTPS mediante rustls con verificación de certificado, interruptor apagado por defecto y aprobación del origen por sesión. Antes de resolver DNS se bloquean los orígenes pendientes. «Seguridad» lista los orígenes detectados y la barra de estado da acceso al ajuste cuando hay intentos bloqueados. Se conservan las conexiones HTTP de bucle local sujetas a las restricciones de puertos existentes.

El alcance de las secciones siguientes incluye requisitos de diseño pendientes. Credential Manager está implementado como interfaz Rust interna con alta, lectura y borrado por origen y secretos que se limpian al soltar. Quedan pendientes la integración con M, los diálogos de credenciales, el borrado desde el desinstalador, DPAPI, HTTP remoto, SQL Server y ODBC remoto. Las IP privadas y de enlace local siguen bloqueadas aunque se apruebe el origen. Los documentos públicos describen lo disponible. Las aprobaciones se mantienen en memoria. De los ajustes de red, `settings.json` guarda el interruptor y la versión.

Principio: sin el interruptor, el comportamiento es el actual, byte a byte. Con él, cada conexión pasa por un único módulo de red (`net_policy`) que aplica las reglas de este documento; ningún conector abre sockets por su cuenta.

## 1. Interruptor «permitir red»

- Apagado por defecto en toda instalación nueva y tras actualizar.
- Estado en `%APPDATA%\Binam Data\settings.json` (clave `allow_network: bool`), junto a `window.json`. Solo el servidor local lo escribe, tras una acción explícita del usuario en la interfaz (Archivo > Opciones > Seguridad > «Permitir conexiones de red»), con confirmación la primera vez que se enciende (texto: qué se conecta, que los datos salen del equipo).
- Es global y no viaja dentro de proyectos: abrir un `.pbip`, `.pbids` u `.binam` jamás lo enciende. Un archivo no puede pedirlo ni cambiarlo.
- Variable de entorno `BINAM_NO_NETWORK=1` lo fuerza apagado (para CI y entornos gestionados), con prioridad sobre el archivo.
- Apagado: toda llamada remota devuelve el error M habitual de origen no accesible/permiso requerido, sin intentar resolver DNS. La interfaz muestra un aviso con atajo a la opción.
- Cada intento bloqueado se cuenta en memoria y se muestra en la interfaz; nada se registra en disco.

## 2. Almacén de credenciales

- Windows: Credential Manager mediante la API `CredWrite`/`CredRead` (credenciales genéricas, destino `Binam Data/<esquema>://<host>[:puerto]`), persistencia `CRED_PERSIST_LOCAL_MACHINE` limitada al usuario. Alternativa si Credential Manager no está disponible: blob cifrado con DPAPI (`CryptProtectData`, ámbito de usuario) en `%APPDATA%\Binam Data\credentials.bin`.
- Nada en claro: contraseñas, tokens, claves de API y cadenas de conexión con secretos nunca se escriben en `.pbip`, `.pbids`, `.binam`, TMDL, M, notas ni registros. En proyectos solo se guarda el destino y el tipo de autenticación (`Anonymous`, `Basic`, `Key`, `Windows`), nunca el secreto. Al exportar o guardar se eliminan secretos incrustados y se avisa.
- Las credenciales se piden en un diálogo al primer uso (como el «Editar permisos» de Desktop), por origen y nivel de ámbito; se pueden ver (sin revelar el secreto), cambiar y borrar. «Borrar permisos» elimina la entrada del almacén.
- En memoria: tipo `Secret` que se anula al soltar y no implementa `Debug`/`Display`. Nunca viaja a la página web: la interfaz solo recibe «hay credencial: sí/no».
- No se admiten autenticaciones interactivas de nube (OAuth de cuenta Microsoft) en esta fase.

Implementado (2026-12-25): destinos `Binam Data/tds://…`, `Binam Data/web/<origen>`, `Binam Data/apikey/<origen>` y `Binam Data/odbc/<cadena sin secretos>`. La clave de API va en el parámetro `ApiKeyName`, solo HTTPS, GET, con permiso de proyecto y sin seguir a otro origen. HTTPS a IP privada (RFC 1918, ULA) exige «red interna»; bucle local, enlace local y metadatos siguen bloqueados. Sin DPAPI de reserva.

## 3. TLS

### Mapas en línea

- El servidor local requiere el token de sesión, red activa y confirmación específica del proveedor. El permiso queda en memoria y solo habilita el descargador de mapas.
- Cada clave se guarda en el Administrador de credenciales de Windows. La de ArcGIS tiene el destino `Binam Data/maps/arcgis`. Solo se envía en `Authorization: Bearer` al origen fijo `https://static-map-tiles-api.arcgis.com`, mediante TLS y sin redirecciones.
- La clave de Azure Maps tiene el destino `Binam Data/maps/azure`. El servidor local usa la cabecera `subscription-key` en `https://atlas.microsoft.com`, mediante TLS y sin redirecciones. Pide los créditos al servicio de atribución usando el área delimitada por las teselas. Binam Data muestra esos créditos como texto y superpone burbujas, rutas y etiquetas del informe sobre las teselas. [API de atribución de Azure Maps](https://learn.microsoft.com/en-us/rest/api/maps/render/get-map-attribution) · [Condiciones de Azure Maps](https://www.microsoft.com/licensing/terms/en-US/product/MicrosoftAzure/all#AzureMaps)
- El navegador recibe imágenes incrustadas y atribución. El proveedor recibe las coordenadas de tesela, el zoom y la IP de la conexión. El servicio de mapas base no recibe el nombre, los valores ni las coordenadas originales de las filas.
- Los lotes tienen hasta 48 teselas. Un hilo separado coordina hasta cuatro descargas simultáneas y comparte las direcciones validadas de una resolución DNS. La caché de 64 MiB se guarda en memoria y respeta la vigencia HTTP. Cambiar de proveedor, cambiar o borrar la clave y apagar la red invalidan las descargas y la caché.
- El ajuste local reserva hasta 1.500.000 descargas para ArcGIS y 60.000 para Azure Maps por mes UTC en `settings.json`. Cuenta los intentos reservados de esta instalación aunque una descarga falle o se cancele.

- `rustls` con proveedor criptográfico `ring` o `aws-lc-rs` y raíces del sistema vía `rustls-native-certs` (licencias MIT/Apache-2.0/ISC; aceptables para el proyecto). Prohibido OpenSSL y `native-tls`.
- Solo TLS 1.2 y 1.3, verificación de certificado y de nombre de host siempre activas. Sin opción de «ignorar errores de certificado»; el error se muestra tal cual.
- `https` obligatorio para todo origen no loopback salvo que el usuario marque ese origen como «permitir http» (aviso visible). Loopback sigue permitiendo `http` (pruebas).
- Antes de añadir cada dependencia: `cargo deny`/revisión de licencias y de fuentes; se registran en `THIRD_PARTY` con versión fijada en `Cargo.lock`.

## 4. Orden de conectores

1. Web y OData (`Web.Contents`, `Web.Page`, `OData.Feed`, `Json.Document(Web.Contents(...))`): cliente HTTP síncrono mínimo sobre rustls, sin bibliotecas grandes; es lo más pedido y lo más fácil de probar contra un servidor local.
2. SQL Server por TDS (`Sql.Database`, `Sql.Databases`): cliente TDS propio o crate con licencia MIT/Apache; cifrado obligatorio (`Encrypt=true`), autenticación SQL; la integrada de Windows después.
3. ODBC remoto: el soporte ODBC local ya existe; se permite cuando el DSN apunta a un host no local, sometido a las mismas reglas (interruptor, límites, auditoría de la cadena de conexión).
4. El resto (PostgreSQL, MySQL, Oracle, SharePoint, Dataverse…) solo si hay demanda y medición contra Desktop; cada uno con su propia entrada en `PLAN-PARIDAD.md`.

Cada conector se mide contra Desktop (mensajes de error, comportamiento de credenciales, plegado de consultas) antes de implementarse, como el resto del proyecto.

## 5. Modelo de amenazas

Activos: datos locales del usuario, credenciales, red interna del usuario. Atacante: un `.pbip`/`.pbids`/`.binam` malicioso, un servidor remoto hostil, una página servida por el propio origen.

| Amenaza | Control |
|---|---|
| SSRF: una consulta apunta a `127.0.0.1`, `169.254.169.254`, `10.x`, `192.168.x`, `[::1]`, `fc00::/7`, `fe80::/10` | Tras resolver DNS se comprueba la IP real y se rechazan rangos privados, loopback, enlace local y metadatos de nube, salvo que el usuario apruebe ese origen concreto en un diálogo (y solo para esa sesión o esa entrada). Se fija la IP resuelta para la conexión (anti DNS rebinding). Excepción: el servidor de pruebas en loopback, solo con `BINAM_TEST_NET=1` |
| UNC/SMB: `\\host\share`, `file://host/…`, `//host/…` fuerzan autenticación NTLM saliente | Se rechazan rutas UNC y `file://` con host en todo el motor M y en la apertura de archivos; no se filtra el hash NTLM. Vale también para `.pbids` (ya sin rutas UNC) |
| Redirecciones | Máximo 5; no se sigue de `https` a `http`; cada salto vuelve a pasar por las reglas de SSRF y de esquema; las credenciales se quitan si cambia el host; esquemas distintos de `http`/`https` se rechazan |
| Tamaño | Tope por respuesta (por defecto 256 MiB, ajustable a la baja), tope de cabeceras (64 KiB) y de descompresión (ratio y tamaño); se corta en streaming, no tras descargar |
| Tiempo | Tiempo de conexión 30 s, tiempo sin datos 60 s, tope total por consulta 10 min; cancelable desde la interfaz |
| Exfiltración por consulta M ajena | Cualquier origen remoto nuevo pide confirmación (como la decisión 3 para rutas fuera del proyecto); la lista de orígenes aprobados es del usuario, no del archivo |
| Secretos en archivos o registros | Ver sección 2; las URL se registran sin la parte de consulta ni credenciales |
| Cabeceras y métodos | Lista cerrada de métodos (GET, POST para OData/Web.Contents con contenido); `Host`, `Authorization` y `Cookie` solo las pone el motor |
| Cookies, caché, proxy | Sin almacén de cookies persistente; se respeta el proxy del sistema solo si el usuario lo activa |
| Enlace WebView2 | El WebView no obtiene permiso de red; todo pasa por el servidor local (`connect-src 'self'`) |

## 6. Servidor local de pruebas para CI

- Binario de pruebas `binam-testnet` (solo `dev-dependencies`, no se distribuye): escucha en `127.0.0.1:0`, sirve fixtures desde `crates/**/tests/fixtures` y simula: JSON y CSV, OData con paginación, 301/302 (incluida una a `169.254.169.254` y otra de `https` a `http`), respuesta lenta, cuerpo enorme en streaming, cabeceras gigantes, 401 con desafío Basic y respuestas gzip/bomba de descompresión.
- TLS: autoridad de certificación efímera generada por la prueba (`rcgen`, MIT/Apache) y raíz inyectada solo en el proceso de prueba mediante `BINAM_TEST_CA`; nunca se añade al almacén del sistema.
- TDS: servidor mínimo de prueba que habla lo justo del protocolo (prelogin, login, consulta simple) para validar cifrado obligatorio y errores; no sustituye una medición contra SQL Server real.
- Regla de CI: con `BINAM_NO_NETWORK=1` una prueba que intente salir a una IP no loopback falla (pruebas de «cero conexiones externas»). Nada en CI toca internet.
- Las comprobaciones de SSRF usan nombres que resuelven a loopback (`localhost`) y resolutor inyectado para simular IP privadas sin red real.

## 7. Cambios exactos de `PRIVACY_ES.md` (y `PRIVACY.md`)

Aplicarlos solo cuando F6 se publique, y anotarlos en `CHANGELOG.md`.

1. Reemplazar el punto **Red** por:
   «**Red.** Por defecto Binam Data no hace conexiones salientes. Existe el interruptor «Permitir conexiones de red» (Archivo > Opciones > Seguridad), apagado de fábrica; solo lo enciendes tú, y ningún archivo de proyecto puede encenderlo. Con él encendido, Binam Data se conecta únicamente a los orígenes que tus consultas o tu configuración indican (web/OData, SQL Server y ODBC remoto), siempre por TLS salvo que marques lo contrario, y pide confirmación para cada origen nuevo. Binam Data no envía nada a sus autores. El navegador integrado (WebView2) sigue con la red en segundo plano, la sincronización y SmartScreen desactivados, y los enlaces de ayuda se abren en tu navegador predeterminado.»
2. Reemplazar «Sin cuentas» por: «**Sin cuentas de Binam Data.** No hay inicio de sesión ni servicio en la nube de Binam Data. Si una fuente de datos pide usuario y contraseña, se guardan en el Administrador de credenciales de Windows (o cifrados con DPAPI), nunca en tus proyectos, y puedes borrarlos desde la interfaz.»
3. En «Datos solo locales» añadir: «Cuando la red está permitida, los datos que consultas viajan entre tu equipo y el origen que elegiste; Binam Data no los copia a otro sitio.»
4. En «Archivos que escribe Binam Data» añadir: `%APPDATA%\Binam Data\settings.json` (preferencias, incluido el interruptor de red y la lista de orígenes aprobados) y, si se usa DPAPI, `%APPDATA%\Binam Data\credentials.bin` (credenciales cifradas para tu usuario de Windows).
5. En «Borrar tus datos» añadir: el desinstalador ofrece también borrar las credenciales de `Binam Data/…` del Administrador de credenciales.
6. Anotar la fecha del cambio en «Cambios» y en `CHANGELOG.md`; reflejar lo mismo en `docs/GUIA-USUARIO.md` (§4 filas `https` y bases remotas, §7) y en `SECURITY.md` (modelo de amenazas de la sección 5).

## 8. Fuera de alcance de este documento

Asistente de IA con clave propia (F7, depende de F6 y de las decisiones abiertas de `docs/AI.md`; reutiliza interruptor, almacén y límites), servicio de Power BI y cuentas Microsoft, y cualquier telemetría (sigue prohibida).


## 9. Scripts locales de Binam Queries

Cada lenguaje (Python y R) se inicia desactivado. Los ajustes se guardan junto al interruptor de red en `settings.json` y requieren una confirmación explícita para habilitar un lenguaje o cambiar su intérprete activo. Abrir un proyecto que use funciones de script pide una confirmación adicional. La apertura y las lecturas de metadatos se hacen sin ejecutar scripts.

El aviso al habilitar debe decir «Ejecutará código arbitrario con tus permisos». Un script puede abrir archivos y conexiones de red con los permisos del usuario, incluso con «Permitir conexiones de red» apagado. La política de red de Binam Data controla los conectores del motor y carece de control sobre las conexiones de estos procesos. El intérprete recibe un entorno nuevo sin variables de credenciales ni token de sesión. Binam Data limita el tiempo del proceso, el intercambio de tablas y los diagnósticos. Esos controles no constituyen un sandbox. Contrato y límites de scripting.
