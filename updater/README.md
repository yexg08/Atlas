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

El acceso «Buscar actualizaciones» consulta los activos `manifest.json`, `manifest.sig` y el instalador indicado en la versión publicada de GitHub. Solo descarga el instalador después de autenticar el manifiesto y pedir confirmación. `apply-installed` abre el instalador verificado, conserva sus handles durante el lanzamiento y solicita la elevación mediante Windows. No realiza comprobaciones automáticas en segundo plano. La primera publicación y la prueba de actualización con dos versiones reales aún requieren validación en Windows. Las pruebas emplean una clave de fixture distinta de la clave de publicación.
