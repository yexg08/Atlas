# Instalador de Atlas para Windows x64

Atlas utiliza NSIS 3.13. La copia portátil de desarrollo de NSIS procede del archivo publicado en [SourceForge](https://sourceforge.net/projects/nsis/files/NSIS%203/3.13/nsis-3.13.zip/download). SHA-256 del archivo: `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8`.

## Construcción

1. Compilar `build.ps1 -Action build -Release`. El build de Argus compila primero los auxiliares que incorpora su ejecutable de producción.
2. Ejecutar `package-installer.ps1` con la carpeta de distribución, la versión y la ruta de `makensis.exe`.
3. El resultado contiene el instalador `Atlas-<versión>-x64-setup.exe`, `manifest.json`, `manifest.sig` y la clave pública. Solo se publica ese conjunto una vez terminada la validación.

La clave privada de publicación permanece cifrada con DPAPI en el perfil local de Windows, fuera del repositorio. La clave pública se incorpora al verificador. El certificado Authenticode para firmar el ejecutable de instalación es opcional y requiere un certificado de firma de código válido.

## Pruebas de laboratorio antes de usar el instalador habitual

- Restaurar el snapshot de Windows anterior a las pruebas portátiles. Instalar Atlas y comprobar que el menú Inicio, el acceso directo y la entrada de aplicaciones instaladas apuntan a `Program Files\Atlas\app-<versión>`.
- Abrir Atlas con permisos normales y probar ambos módulos, los iconos, las funciones de archivos y el Dock. Activar de forma explícita los componentes administrativos y comprobar los servicios y sensores disponibles.
- Desactivar el Dock y las integraciones de Windows, cerrar los módulos y desinstalar desde Configuración. Comprobar la desaparición de `AtlasSystemPrivileged`, las tareas `Atlas Files helper <SID>`, los accesos directos y la entrada de desinstalación. Si un binario está abierto por otra aplicación, Windows puede terminar su limpieza al reiniciar.
- Comprobar que el escritorio, los archivos y las configuraciones de usuario se conservan. PawnIO se gestiona por separado al poder estar en uso por otros programas.
- Probar en una segunda versión de Atlas la detección, firma, descarga y ejecución del actualizador con dos paquetes reales. El instalador bloquea versiones iguales o inferiores, y solicita cerrar Atlas y desactivar las integraciones antes de actualizar archivos que están en uso.

## Publicación automática y prueba de actualización

El flujo .github/workflows/atlas-release.yml ejecuta las compilaciones por componente, las pruebas del actualizador y centro, y el empaquetado sin secretos. El trabajo de publicación firma el manifiesto en el entorno atlas-release de GitHub, restringido a main, comprueba la clave pública y publica los tres archivos juntos. La versión de publicación sigue 0.1.<numero-de-ejecucion + 1>. La clave de firma se conserva también localmente con DPAPI.

Para la primera prueba, instalar la versión local 0.1.1 y abrir el centro cuando exista una versión superior en GitHub. Verificar descarga, confirmación, UAC, instalación sin asistente, reinicio y versión registrada. Repetir rechazando UAC, con módulos abiertos y finalmente con las integraciones desactivadas. Ante un fallo de instalación, se intenta restaurar la versión registrada y los auxiliares anteriores. Si esa restauración también falla, se conservan ambas carpetas para reparación. La recuperación ante un corte de energía y la funcionalidad del nuevo programa siguen pendientes de prueba en VM.
