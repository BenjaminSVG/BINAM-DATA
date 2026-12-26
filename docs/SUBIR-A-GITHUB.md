# Publicar Binam Data en GitHub

El repositorio de destino es `BenjaminSVG/BINAM-DATA`. Créalo primero como privado y cambia la visibilidad después de revisar la copia y la ejecución de CI.

## Preparar el único commit

Usa PowerShell y GitHub CLI con una sesión iniciada como `BenjaminSVG`. Genera `D:\BINAM-publico` con `tools/copia-publica.ps1` desde el commit final del repositorio de trabajo. Continúa cuando la auditoría de la copia termine correctamente. Mantén esa carpeta dedicada a la exportación.

```powershell
gh auth status --hostname github.com
Set-Location -LiteralPath 'D:\BINAM-publico'
if (Test-Path -LiteralPath '.git') { throw 'Usa una exportación nueva, sin historial Git.' }

git init -b main
git add --all
git status --short --ignored
git diff --cached --stat
git diff --cached --check
```

Revisa la lista de archivos antes de crear el commit. Si aparece algún archivo ignorado que pertenece a la exportación auditada, agrégalo por su ruta con `git add -f -- <ruta>`. Comprueba que el correo de autor sea el que quieres mostrar públicamente. Puedes usar el correo `noreply` que GitHub muestra en la configuración de tu cuenta.

```powershell
git var GIT_AUTHOR_IDENT
git commit -m "Publicación inicial de Binam Data"
git rev-list --count HEAD
git status --short
```

Continúa si el conteo es `1` y el estado está limpio.

## Crear el repositorio privado y subir la copia

Ejecuta este comando desde `D:\BINAM-publico`. Si el nombre ya está ocupado, revisa el repositorio existente antes de intentar otra operación.

```powershell
gh repo create BenjaminSVG/BINAM-DATA --private --source . --remote origin --push --description 'Binam Data Analysis'
gh repo view BenjaminSVG/BINAM-DATA --json visibility,defaultBranchRef
```

Verifica que la visibilidad sea `PRIVATE` y que la rama predeterminada sea `main`.

## Activar y verificar la seguridad

```powershell
$repo = 'BenjaminSVG/BINAM-DATA'
gh api --method PUT "repos/$repo/vulnerability-alerts"
gh api --method GET --include "repos/$repo/vulnerability-alerts"
gh repo edit $repo --enable-secret-scanning --enable-secret-scanning-push-protection
gh api "repos/$repo" --jq '.security_and_analysis'
```

La consulta de avisos de Dependabot debe devolver HTTP `204`. Comprueba que `secret_scanning` y `secret_scanning_push_protection` indiquen `enabled`. Si GitHub indica que el escaneo de secretos no está disponible para el repositorio privado con el plan o propietario actual, termina primero la revisión de la exportación y repite la activación y verificación inmediatamente después del cambio a público.

## Cambiar la visibilidad a pública

Revisa los archivos del commit, los resultados y registros de CI y los avisos de seguridad disponibles mientras el repositorio siga privado. Los registros de Actions serán visibles al publicar el repositorio.

```powershell
gh repo edit BenjaminSVG/BINAM-DATA --visibility public --accept-visibility-change-consequences
gh repo view BenjaminSVG/BINAM-DATA --json visibility,url
```

Comprueba que la visibilidad sea `PUBLIC` y vuelve a verificar los ajustes de seguridad. Las etiquetas `v*` generan un borrador de release para revisión manual.

[Crear un repositorio con GitHub CLI](https://cli.github.com/manual/gh_repo_create) · [Editar un repositorio con GitHub CLI](https://cli.github.com/manual/gh_repo_edit) · [API de repositorios](https://docs.github.com/en/rest/repos/repos)
