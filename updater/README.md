# Atlas Update

Este componente prepara y verifica paquetes de actualización de Atlas.

Un manifiesto JSON contiene el producto, versión, plataforma, nombre del instalador, longitud exacta y SHA-256. La firma Ed25519 abarca los bytes exactos del manifiesto con un prefijo de dominio exclusivo de Atlas. El verificador exige una versión superior a la instalada, una plataforma coincidente y una firma válida con la clave de publicación confiable. La apertura del paquete comprueba nuevamente sus bytes y mantiene el archivo abierto sin compartir escritura ni eliminación en Windows.

## Herramienta de publicación

La clave privada se debe generar y guardar mediante un procedimiento de publicación seguro fuera del repositorio y de OneDrive. El formato de entrada es una semilla Ed25519 de 32 bytes codificada como 64 caracteres hexadecimales. La clave pública de confianza tiene el mismo formato hexadecimal y debe integrarse de forma inmutable en la futura aplicación.

```powershell
cargo run --release -- sign C:\ruta-segura\atlas-private.key 1.1.0 windows-x64 Atlas-1.1.0-x64.exe manifest.json manifest.sig
cargo run --release -- verify atlas-public.key 1.0.0 windows-x64 manifest.json manifest.sig .
```

El comando de firma crea los manifiestos y firmas sin sobrescribir archivos existentes. La firma no incluye la clave privada.

La biblioteca ofrece `verify_manifest` y `verified_package`. El segundo método recibe solamente un manifiesto previamente verificado. La futura integración de Atlas debe conservar el handle devuelto hasta que el instalador haya iniciado desde un directorio de staging protegido.

La URL de publicación, la clave pública de producción y el instalador de Atlas se configurarán durante la integración. Las pruebas emplean una clave de fixture distinta de una clave de producción.
