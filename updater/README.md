# Atlas Update

Este componente prepara y verifica paquetes de actualización de Atlas.

Un manifiesto JSON contiene el producto, versión, plataforma, nombre del instalador, longitud exacta y SHA-256. La firma Ed25519 abarca los bytes exactos del manifiesto con un prefijo de dominio exclusivo de Atlas. El verificador exige una versión superior a la instalada, una plataforma coincidente y una firma válida con la clave de publicación confiable. La apertura del paquete comprueba nuevamente sus bytes y mantiene el archivo abierto sin compartir escritura ni eliminación en Windows.

## Herramienta de publicación

El script `packaging/sign-release.ps1` genera y conserva la semilla Ed25519 en `%LOCALAPPDATA%\AtlasSigning\release.dpapi`, cifrada mediante DPAPI para la cuenta de publicación. Solo la clave pública se guarda en `packaging/release-public.key` y se incorpora al ejecutable. El script utiliza la entrada estándar para entregar la semilla al firmante mientras está en memoria.

```powershell
cargo run --release -- sign C:\ruta-segura\atlas-private.key 1.1.0 windows-x64 Atlas-1.1.0-x64.exe manifest.json manifest.sig
cargo run --release -- verify atlas-public.key 1.0.0 windows-x64 manifest.json manifest.sig .
```

El comando de firma crea los manifiestos y firmas sin sobrescribir archivos existentes. La firma no incluye la clave privada.

La biblioteca ofrece `verify_manifest` y `verified_package`. El segundo método recibe solamente un manifiesto previamente verificado. El comando de usuario lee la versión instalada y comprueba un manifiesto y paquete de actualización con la clave pública incorporada:

```powershell
atlas-update.exe verify-installed manifest.json manifest.sig <carpeta-del-paquete>
```

El acceso «Buscar actualizaciones» consulta los activos `manifest.json`, `manifest.sig` y el instalador indicado en la versión publicada de GitHub. Descarga el instalador después de autenticar el manifiesto, con un límite de tamaño y comprobación SHA-256. `apply-installed` abre el instalador verificado, conserva sus handles durante el lanzamiento y solicita la elevación mediante Windows. El centro inicia una comprobación al abrirse y cada 30 minutos mientras permanece abierto. La actualización pide confirmación para cerrar y reiniciar Atlas, solicita UAC y ejecuta el instalador en modo silencioso. La publicación automática está configurada en GitHub Actions y la actualización entre versiones reales requiere validación en VM. Las pruebas emplean una clave de fixture distinta de la clave de publicación.

## Comprobación automática en Rust

`atlas-updater.exe` es el programa sin consola que ejecuta la tarea `Atlas Updates`. La copia de `Program Files\Atlas` arranca con `dispatch` el de la versión instalada, o el script de PowerShell si esa versión todavía no lo trae. El botón del centro y el acceso «Buscar actualizaciones» siguen usando `atlas-check-updates.ps1` como respaldo.

`atlas-updater.exe check-only` consulta y muestra el resultado sin descargar ni instalar.

## Canal de prueba

```powershell
& "$env:ProgramFiles\Atlas\atlas-updater.exe" channel test | Out-Host
```

El botón del centro y el acceso del menú Inicio solo ven versiones estables. Para buscar la versión de prueba en el momento:

```powershell
& "$env:ProgramFiles\Atlas\app-<versión>\atlas-updater.exe" check | Out-Host
```

El canal se guarda por usuario. Con `test` se toma la versión más nueva entre la estable y la de prueba, firmada con la misma clave. Con `stable` se vuelve a las versiones normales.

Para publicar una versión de prueba se ejecuta el workflow con `publish=true` y `channel=test`: queda como *prerelease* y su manifiesto se copia al lanzamiento fijo `canal-prueba`. Para liberarla sin recompilar:

```powershell
gh release edit v<versión> --repo yexg08/Atlas --prerelease=false --latest
```

Una versión de prueba defectuosa se corrige publicando otra con un número mayor.
