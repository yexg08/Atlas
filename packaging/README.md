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
- Probar en una segunda versión de Atlas la detección, firma, descarga y ejecución del actualizador con dos paquetes reales. El instalador bloquea versiones iguales o inferiores. Durante una actualización, los comandos y tareas de inicio de Atlas se vuelven a vincular a la nueva versión. El shell sustituido y los diálogos COM requieren desactivarse antes de actualizar.

## Publicación automática y prueba de actualización

El flujo .github/workflows/atlas-release.yml ejecuta las compilaciones por componente, las pruebas del actualizador y centro, y el empaquetado sin secretos. El trabajo de publicación firma el manifiesto en el entorno atlas-release de GitHub, restringido a main, comprueba la clave pública y publica los tres archivos juntos. La versión se indica explícitamente al iniciar el flujo. `publish=false` crea artefactos de validación y `publish=true` habilita la publicación firmada. La clave de firma se conserva también localmente con DPAPI.

Para la primera prueba, instalar la versión local 0.1.1 y abrir el centro cuando exista una versión superior en GitHub. Verificar descarga, confirmación, UAC, instalación sin asistente, reinicio y versión registrada. Repetir rechazando UAC, con módulos abiertos y finalmente con las integraciones desactivadas. Ante un fallo de instalación, se intenta restaurar la versión registrada y los auxiliares anteriores. Si esa restauración también falla, se conservan ambas carpetas para reparación. La recuperación ante un corte de energía y la funcionalidad del nuevo programa siguen pendientes de prueba en VM.

## Cambio de las aplicaciones principales

El script de mantenimiento atlas-migrate-primary.ps1 se ejecuta desde el repositorio después de instalar Atlas 1.0.0. Plan inspecciona el inicio, los reemplazos de explorador y las tareas originales. Prepare guarda una copia específica de esas entradas. DisableTasks desactiva las tareas originales que coinciden con rutas verificadas y puede requerir UAC. Apply pide el cierre normal de RustyFiles original, retira sus entradas de inicio y sus comandos de carpetas y activa el explorador, inicio y Dock de Atlas Files. Restore y RestoreTasks permiten restaurar las entradas y tareas originales.

El reemplazo del Administrador de tareas se configura mediante Atlas Task Manager. La migración exige que ya esté activo. No cambia las asociaciones de extensiones protegidas por Windows ni sustituye Explorer como shell.

## Selector de aplicaciones predeterminadas (fase 1)

La primera instalación interactiva muestra las aplicaciones registradas para la cuenta de escritorio y ofrece Atlas Files, Atlas Task Manager, ambos o ninguno. Se puede cambiar la selección desde **Configuración y permisos > Predeterminadas** del centro. Las instalaciones silenciosas conservan los valores existentes. Las actualizaciones vuelven a vincular los comandos de las cuentas cargadas a la nueva carpeta sin repetir el selector.

Atlas conserva los valores originales de los comandos de carpetas y del reemplazo del Administrador de tareas antes de modificarlos. La integración de Files se configura con el token normal de la cuenta de escritorio y la de Task Manager requiere elevación. El reemplazo utiliza el servicio y las comprobaciones nativas de Argus, sin instalar PawnIO, activar el Dock ni sustituir el shell. Los filtros IFEO avanzados se conservan y se informa si impiden activar Atlas Task Manager. Los valores reemplazados por otra aplicación después de la selección no se sobrescriben al restaurar.

`test-integrations.ps1` comprueba las cuatro opciones, la restauración de comandos y tipos de registro, la conservación durante una actualización y el rechazo de cambios IFEO conflictivos mediante claves temporales aisladas. La comprobación completa del asistente, UAC y desinstalación con aplicaciones reales debe realizarse en Windows antes de considerar verificada la fase.