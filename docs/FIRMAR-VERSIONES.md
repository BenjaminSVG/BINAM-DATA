# Firmar versiones de Binam Data

Genera las claves en persona desde la raíz del repositorio. Usa dos ubicaciones independientes, como un gestor de contraseñas y un USB separado. Mantén los archivos privados fuera del repositorio, OneDrive, `D:\obi-build` y GitHub Actions.

Compila la herramienta **antes** de conectar el USB o abrir el gestor. Compilar ejecuta código de las dependencias, que podría leer la clave si está accesible.

```powershell
cargo build --locked -p binam --example firmar_version
$firmar = Join-Path $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }) "debug\examples\firmar_version.exe"
```

Conecta ahora el destino y genera cada clave.

```powershell
& $firmar generar E:\binam-principal.pk8
& $firmar generar F:\binam-reserva.pk8
```

El archivo `.pk8` no lleva contraseña: quien lo copie puede firmar versiones. Usa un USB cifrado (BitLocker To Go) o guárdalo como adjunto en el gestor de contraseñas, y desconéctalo al terminar.

Cada comando crea un archivo privado nuevo y muestra su clave pública en Base64 y como matriz para Rust. Copia únicamente las dos matrices públicas en `CLAVES_PUBLICAS` de `crates/binam/src/version_nueva.rs` antes de compilar el actualizador. Conserva las dos cadenas públicas en Base64 para comprobar las firmas. Con la lista vacía, la verificación rechaza todos los manifiestos.

Después de probar el instalador exacto que se publicará, firma y comprueba el manifiesto.

```powershell
& $firmar firmar E:\binam-principal.pk8 0.1.1 .\BinamData-Setup.exe "Correcciones de estabilidad" .\actualizacion.json
& $firmar comprobar <clave-publica-base64> .\actualizacion.json .\BinamData-Setup.exe
```

Sustituye `<clave-publica-base64>` por la cadena que imprimió `generar`. `firmar` y `comprobar` rechazan un instalador cuyo recurso `ProductVersion` no sea la versión indicada, para no publicar un Setup antiguo como nuevo. Antes de firmar, compara el SHA-256 del instalador con `SHA256SUMS.txt` del borrador. Si cambian los bytes del instalador, vuelve a firmar en una ruta nueva. Sube al borrador el instalador exacto y `actualizacion.json`. Guarda la clave de reserva para recuperar la capacidad de publicar si pierdes la principal.
