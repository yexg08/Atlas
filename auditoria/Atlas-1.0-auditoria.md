# Atlas 1.0 — rendimiento, integración y seguridad

## Rendimiento e identidad

Atlas utiliza la marca monocromática seleccionada por Santiago. Los ejecutables de Atlas, Atlas Files y Atlas Task Manager incluyen recursos de icono de Windows y nombres de producto propios. Las atribuciones originales se conservan en los recursos y las licencias.

El centro mide CPU y memoria mediante GetSystemTimes y GlobalMemoryStatusEx. Se elimina la dependencia de Argus Core del espacio de trabajo de Files y se reduce la frecuencia de las muestras de dos a cinco segundos. La comprobación periódica de actualizaciones pasa a un temporizador del centro, que ejecuta el monitor de PowerShell durante cada consulta, dejando de mantenerlo residente durante sus 30 minutos de espera.

La medición local comparó tres arranques de los centros release anterior y nuevo, sin ejecutar los módulos ni los monitores de actualización. Se informa la mediana de cada serie. El CPU se midió durante diez segundos tras cinco segundos de estabilización.

| Métrica | Centro anterior | Centro 1.0.0 |
| --- | --- | --- |
| CPU total del equipo, atribuible al proceso | 0,078 % | 0,026 % |
| Memoria física (working set) | 86,72 MiB | 86,36 MiB |
| Memoria privada | 123,03 MiB | 127,63 MiB |
| Tiempo hasta aparecer la ventana | 1.409 ms | 1.722 ms |

El muestreo más ligero redujo el CPU observado aproximadamente un 67 %. La memoria física se mantuvo similar. El centro nuevo consumió 4,60 MiB adicionales de memoria privada y la mediana de arranque fue 313 ms mayor; por tanto, esta prueba no demuestra una mejora de memoria privada o de tiempo de arranque. El ahorro de memoria correspondiente al monitor de actualización que ya no permanece residente no está incluido en esta medición.

## Configuración e integración

- El centro muestra los estados del explorador, el inicio de Files, la sustitución del Administrador de tareas y la existencia del servicio privilegiado. Las acciones administrativas siguen entrando por las configuraciones específicas de los módulos.
- Atlas Files utiliza su propio ProgID, clave de capacidades, entrada de inicio y tarea de inicio. La retirada de sus asociaciones comprueba la identidad del propietario de los comandos. Las pruebas usan claves temporales de HKCU y verifican que un explorador ajeno permanece registrado.
- Atlas, Atlas Files y DirectLook tienen identificadores de aplicación de Windows propios para evitar agruparse con los accesos anclados de la instalación original.
- La actualización vincula los comandos propios, las tareas de arranque y las entradas de registro a la nueva carpeta y trata de revertirlos si falla la instalación. El Dock y Files pueden cerrarse con su protocolo normal y reanudarse en segundo plano después de la actualización. El actualizador espera a que los procesos terminen, sin forzarlos.
- La migración de la instalación original requiere una copia de las entradas anteriores y comprueba rutas y acciones de tareas antes de desactivarlas. El reemplazo de Task Manager utiliza el mecanismo existente de Atlas y el instalador conserva la separación de sus servicios, auxiliares y perfiles. La migración no cambia el shell Winlogon ni las asociaciones de extensiones protegidas por Windows. [Windows app defaults platform](https://learn.microsoft.com/windows/apps/develop/windows-integration/default-apps-platform).

## Dependencias y privilegios

La consulta de OSV de los cuatro archivos Cargo.lock cubrió 1.241 combinaciones de nombre y versión de dependencias del registro crates.io. Se registraron 14 coincidencias, correspondientes a 13 avisos únicos. Doce avisos se refieren al mantenimiento de dependencias. El aviso RUSTSEC-2026-0620 afecta al backend AVX-512 de curve25519-dalek. Atlas usaba Rust estable, que evita ese backend en 4.1.3. Se añadió también una configuración explícita que selecciona el backend serial del actualizador. Las pruebas de firma e integridad se volvieron a ejecutar con esa configuración. [OSV Query Batch](https://google.github.io/osv.dev/post-v1-querybatch/), [RustSec RUSTSEC-2026-0620](https://rustsec.org/advisories/RUSTSEC-2026-0620).

El manifiesto firmado mediante Ed25519, la clave de verificación incorporada, el hash del instalador y la comprobación de versiones se mantienen. El instalador solicita UAC y el centro permanece en un proceso de usuario. Se comprobó el test de confirmación individual de operaciones sensibles de Argus. El acceso de PawnIO sigue siendo explícito y se conserva la separación de los componentes privilegiados ya auditados en las fases anteriores.

El inventario detallado se encuentra en `osv-final.json`. Las dependencias de Git, el código del kernel de terceros y las operaciones reales con privilegios requieren las comprobaciones específicas descritas en las auditorías anteriores. La ausencia de coincidencias adicionales en OSV no demuestra ausencia de vulnerabilidades desconocidas.

## Comprobaciones y aceptación

- Comprobación Cargo de los ejecutables de Atlas Files y Atlas Task Manager.
- Siete pruebas de registro del explorador aprobadas en un espacio temporal, con una comprobación de preservación del registro de otro explorador.
- Prueba de confirmación individual de operaciones administrativas de Argus y dos pruebas del actualizador aprobadas.
- Compilación de una muestra NSIS 1.0.0, validación de sintaxis de scripts y prueba de los comandos de migración de rutas exactas.
- La prueba en modo Plan identificó las entradas originales de inicio y las tareas que corresponden a la cuenta actual sin modificar el equipo.
- GitHub Actions completó las compilaciones de los tres componentes, las pruebas, la creación del instalador y la publicación firmada de [Atlas 1.0.0](https://github.com/yexg08/Atlas/releases/tag/v1.0.0). El actualizador instalado de 0.1.2 detectó y verificó el paquete de producción y la instalación de 1.0.0 terminó con código cero.
- En el equipo autorizado, los recursos de Windows confirman los tres nombres de producto. Se comprobó que la invocación del Administrador de tareas inicia Atlas Task Manager, que el centro abre y que el servicio privilegiado permanece activo. Atlas Files reemplaza los comandos de carpetas y Win+E; su proceso Dock se encuentra en ejecución. Los dos módulos tienen entradas de arranque propias y los auxiliares elevados de Atlas están habilitados. Las tres tareas originales quedaron desactivadas, sus dos entradas de inicio se retiraron y se comprobó que no quedan procesos de las instalaciones originales en ejecución. Se conserva localmente la copia de recuperación previa a la migración.
- No se repitió la prueba en VM por decisión del usuario. No se reinició el equipo para comprobar el siguiente inicio de sesión. Queda por probar una actualización posterior con el Dock activo y la recuperación bajo fallo inducido en una instalación real.
