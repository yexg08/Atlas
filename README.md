# Atlas

![Marca de Atlas](branding/atlas-logo.png)

Centro de trabajo de Windows con Atlas Files y Atlas Task Manager, integrado a partir de Argus y RustyFiles.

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


## Actualizaciones automaticas

A partir de Atlas 0.1.1, el centro instalado busca una version publicada al abrirse y cada 30 minutos mientras permanece abierto. Descarga el instalador, verifica el manifiesto Ed25519 y el SHA-256, muestra el progreso y pide confirmacion antes de cerrar el centro. Windows solicita la elevacion para instalar y Atlas se vuelve a abrir con los permisos normales. Si hay modulos abiertos o integraciones activas, la instalacion puede aplazarse para proteger la sesion y el escritorio.

La compilación y publicación de Atlas se solicitan desde GitHub Actions mediante `workflow_dispatch`, con una versión explícita. El parámetro `publish=false` genera un candidato para validación y `publish=true` publica la actualización firmada después de superar los controles. El entorno de publicacion solo admite main y contiene la clave cifrada de firma. Las versiones se publican con todos sus archivos de actualizacion juntos. Si falla la configuración administrativa o el registro de una actualización, el instalador intenta restaurar los componentes y accesos anteriores. El instalador comprueba la integridad y conserva una versión de recuperación.

## Estado

La auditoría y los cambios previos a la integración se encuentran en `auditoria/`. La versión portátil fue probada en una VM de Windows 10, incluidos los componentes elevados y la carga de iconos corregida. La instalación y actualización de 0.1.1 a 0.1.2 fueron comprobadas por Santiago en Windows 10 y en su equipo principal. La identidad, el rendimiento y los cambios de integración de 1.0 se validan independientemente.
