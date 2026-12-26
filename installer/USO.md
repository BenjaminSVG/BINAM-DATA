# Instalación de Binam Data en Windows

Abre `BinamData-Setup.exe` y sigue el asistente. El modo «Solo para mí» usa `%LOCALAPPDATA%\Programs\Binam Data`. El modo «Para todos los usuarios» usa `%ProgramFiles%\Binam Data` y solicita permisos de administrador si hacen falta. Si hay una instalación en el ámbito elegido, el asistente permite actualizarla, reparar sus archivos o desinstalarla. La actualización y la reparación usan la carpeta ya registrada. «Para todos los usuarios» solo admite `%ProgramFiles%\Binam Data` (`/D=` con otra ruta termina con código 5); una instalación anterior en otra carpeta se mueve allí al actualizar, sin ejecutar ni borrar los archivos antiguos.

El instalador comprueba WebView2. Si falta, el asistente ofrece abrir la página oficial de descarga y permite continuar. La comprobación silenciosa registra la ausencia si se usa `/LOG`.

## Línea de comandos

```bat
BinamData-Setup.exe /S /LANG=es /NOSHORTCUTS /NOASSOC /LOG /D=D:\Aplicaciones\Binam Data
BinamData-Setup.exe /S /ALLUSERS /LANG=en /LOG
Uninstall.exe /S
```

| Opción | Comportamiento |
| --- | --- |
| `/S` | Omite el asistente. En desinstalación conserva la configuración local. |
| `/D=ruta` | Fija la carpeta. Usa una ruta absoluta y pon este parámetro al final, sin comillas aunque tenga espacios. |
| `/ALLUSERS` | Instala para todos los usuarios. Para automatización sin avisos de UAC, ejecuta desde un proceso ya elevado. |
| `/NOSHORTCUTS` | Omite los accesos directos del escritorio y del menú Inicio. |
| `/NOASSOC` | Omite la asociación de proyectos .binam y las acciones contextuales para CSV, XLSX y TSV. |
| `/LANG=es` o `/LANG=en` | Selecciona el idioma del asistente. |
| `/LOG` | Añade el registro de instalación a `%TEMP%\BinamData-setup.log`. |

Usa los modificadores de NSIS `/S` y `/D` en mayúsculas. La opción interactiva para quitar los ajustes, las credenciales de Binam Data y el perfil WebView2 se aplica a la cuenta de Windows que ejecuta el desinstalador. Los informes y proyectos que estén en la carpeta de instalación se conservan.

| Código | Resultado |
| --- | --- |
| 0 | Operación completada. |
| 1 | Asistente cancelado por el usuario. |
| 2 | Elevación denegada o cancelada en modo silencioso. |
| 3 | Espacio libre insuficiente o unidad inaccesible. |
| 4 | Ejecutable de Binam Data en uso. |
| 5 | Ruta incompatible, error de copia o de registro. |
| 3010 | La desinstalación requiere reiniciar Windows. |

Al ejecutar `Uninstall.exe /S`, NSIS inicia una copia temporal para quitar el ejecutable original. El proceso inicial puede terminar antes de que finalice esa copia.

## Paquete portable y firma

`BinamData-portable.exe` extrae los binarios a una carpeta temporal, abre Binam Data y retira la carpeta cuando termina la aplicación. Puede recibir la ruta de un proyecto como argumento. La aplicación usa su perfil de Windows habitual.

Para firmar con NSIS, `SIGN_CMD` debe contener el comando de firma y sus opciones. NSIS añade la ruta al archivo entre comillas y comprueba el código de retorno. Con la variable ausente, la compilación genera ejecutables sin firma.

## Versiones nuevas

Abre **Opciones → Actualizaciones** para elegir si Binam Data puede buscar versiones en GitHub. GitHub verá tu dirección IP. Puedes usar **Buscar ahora** en cualquier momento con el permiso activo.

Si tu instalación admite **Actualizar y reiniciar**, termina o cancela primero las ediciones abiertas. Binam Data guarda una copia local del documento y de los cambios pendientes. La copia se ofrece al volver y se elimina al guardar o descartar. Si usas el portable o una instalación para todos los usuarios, abre la página de descargas e instala la versión manualmente.

Después de actualizar, vuelve a activar la red de los informes y aprueba sus orígenes. Si tienes el conector MCP abierto, reinicia la aplicación de IA para que vuelva a cargarlo.
