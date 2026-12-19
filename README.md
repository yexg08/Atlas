# Atlas

Proyecto de integración y revisión de seguridad de Argus y RustyFiles para Windows.

## Código de origen

- [Argus](https://github.com/Ray-lea/Argus), revisión `d1eb52f1`, AGPL-3.0-or-later.
- [RustyFiles](https://github.com/gelenmedya/rustyfiles), revisión `a807d878`, MIT.

Se conservan los avisos, licencias y atribuciones de ambos proyectos en sus carpetas. La carpeta `updater` contiene el componente de actualización firmado de Atlas.

El código de integración de Atlas se distribuye bajo AGPL-3.0-or-later. Véase `LICENSE` y las licencias originales de cada componente.

## Compilación e integración

En Windows, desde la raíz:

```powershell
.\build.ps1 -Action check
.\build.ps1 -Action build -Release
```

El segundo comando reúne el centro de Atlas (`atlas.exe`), el explorador, el módulo de sistema y los auxiliares en una carpeta nueva de `dist/`. El centro permite acceder a los dos módulos y el Dock puede abrir el gestor de procesos de Atlas. Las interfaces nativas continúan en sus propios procesos para conservar sus funciones y la compatibilidad con las versiones distintas de GPUI. El servicio de sistema y el auxiliar de archivos usan identidades y rutas independientes de las instalaciones originales. No se realiza ninguna instalación ni se inicia un controlador al ejecutar el script de compilación.

## Instalador de Windows

Con el paquete de producción generado y NSIS 3.13 disponible, construir el instalador desde la raíz:

```powershell
.\packaging\package-installer.ps1 -Bundle <carpeta-release> -MakeNsis <ruta-makensis.exe> -Version 0.1.0
```

El instalador de 64 bits crea una carpeta de versión en `Program Files\Atlas`, accesos directos y la entrada de desinstalación. El centro sigue ejecutándose con permisos normales. El servicio del sistema y el auxiliar de archivos se configuran desde Atlas cuando el usuario lo solicita. El instalador no activa el Dock, cambia el shell ni instala PawnIO automáticamente.

Antes de actualizar o desinstalar, cerrar Atlas, Sistema, Archivos y DirectLook y desactivar el Dock y las integraciones del shell. El mantenimiento comprueba las rutas de la instalación y ejecuta los auxiliares específicos de Atlas. PawnIO es un componente compartido y su desinstalación se gestiona por separado. Los archivos personales y las configuraciones de usuario se conservan.

Cada paquete de instalación incluye un manifiesto firmado que se verifica mediante la clave pública incorporada en `atlas-update.exe`. El instalador y el manifiesto se distribuyen juntos. Una firma Authenticode de Windows requiere un certificado de publicación confiable y puede configurarse pasando `-SignTool` y `-CodeSigningCertificateThumbprint`.

## Estado

La auditoría y los cambios previos a la integración se encuentran en `auditoria/`. La versión portátil fue probada en una VM de Windows 10, incluidos los componentes elevados y la carga de iconos corregida. La prueba del nuevo instalador y del mecanismo completo de actualización se realizará en ese entorno antes de la primera publicación.
