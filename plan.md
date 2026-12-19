# Plan de desarrollo de Atlas 2.0

## Objetivo y estado

Convertir Atlas en una suite integral de administración de Windows con Atlas Files, Atlas Task Manager y un centro de control común. Mantener las interfaces propias de ambos módulos y utilizar Rust como lenguaje principal. El analizador de almacenamiento será una implementación propia completamente en Rust, con GPUI para la interfaz.

- Versión de referencia publicada: Atlas 1.0.1.
- Repositorio: https://github.com/yexg08/Atlas
- Estado: fase 1 autorizada y en validación. Fases 2 a 7 pendientes.
- Santiago autorizó el inicio de la fase 1 y los commits y push del repositorio Atlas.
- Actualizar las casillas y el registro de avances al terminar cada fase, indicando qué se verificó y qué queda pendiente. Leer este documento al retomar el proyecto después de una compactación de sesión.

## Fase 1 — Instalación e integración con Windows

- [x] Detectar el explorador de archivos y el administrador de tareas predeterminados actuales durante la primera instalación, incluidas integraciones de terceros y el estado de Windows.
- [x] Mostrar una pantalla con cuatro opciones: solo Atlas Files, solo Atlas Task Manager, ambos o ninguno (conservar las aplicaciones actuales).
- [x] Guardar de forma segura la configuración anterior para restaurarla al desinstalar o desactivar una integración.
- [x] Permitir cambiar la selección desde el centro de control de Atlas.
- [ ] Conservar la selección de usuarios existentes durante las actualizaciones y comprobar las cuatro opciones, la desinstalación y la restauración. Implementación y pruebas aisladas completadas. Pendiente prueba completa de instalación y desinstalación en Windows con UAC y la versión publicada.

## Fase 2 — Seguridad y estabilidad

- [ ] Incorporar auditorías automatizadas de las dependencias de Rust en GitHub Actions, revisar los avisos y controlar las vulnerabilidades antes de publicar.
- [ ] Ampliar y verificar la recuperación de actualizaciones fallidas, conservando una versión funcional y las preferencias del usuario. Probar los fallos de descarga, firma, instalación y arranque.
- [ ] Registrar las operaciones privilegiadas con fecha, componente, operación, resultado y errores, protegiendo datos sensibles y permitiendo consultar el historial.
- [ ] Revisar la separación entre procesos normales y auxiliares administrativos, aplicar privilegio mínimo y validar las solicitudes de elevación.
- [ ] Revisar la integración con PawnIO, las comprobaciones de firma y versión del controlador, el acceso al kernel y las operaciones autorizadas. Mantener las funcionalidades existentes.
- [ ] Configurar la firma Authenticode de los ejecutables y del instalador cuando se disponga de un certificado confiable. Conservar la verificación actual Ed25519 y SHA-256 de las actualizaciones. Gestionar las claves mediante secretos protegidos.

## Fase 3 — Optimización y pruebas automatizadas

- [ ] Medir tiempos de compilación, consumo en segundo plano y rendimiento como línea base.
- [ ] Implementar caché de dependencias y artefactos de Rust en GitHub Actions, con invalidación según toolchain, código y dependencias.
- [ ] Compilar selectivamente los módulos afectados y reutilizar artefactos compatibles de módulos sin cambios, verificando la integridad del paquete final.
- [ ] Automatizar pruebas de regresión de archivos, integraciones de Windows, permisos, configuración, integridad del instalador, firmas y recuperación de actualizaciones.
- [ ] Reducir el consumo en segundo plano con eventos del sistema, monitorización adaptativa y carga bajo demanda, conservando las funcionalidades que requieren actividad continua.
- [ ] Comparar las mediciones con la línea base y documentar los resultados.

## Fase 4 — Centro de control de Atlas

- [ ] Rediseñar la aplicación principal con identidad visual de Atlas y navegación clara.
- [ ] Inicio: resumen del estado del equipo y recursos en tiempo real.
- [ ] Atlas Files: configuración del explorador y Dock.
- [ ] Atlas Task Manager: configuración del módulo.
- [ ] Integraciones: aplicaciones predeterminadas, selección de módulos y arranque de Windows.
- [ ] Seguridad: estado de permisos, auxiliares administrativos, PawnIO y registro de operaciones.
- [ ] Actualizaciones: versión actual, búsqueda de actualizaciones, progreso e historial.
- [ ] Diagnóstico y reparación: estado de componentes, detección de problemas y acciones de recuperación.

Las interfaces nativas de Atlas Files y Atlas Task Manager permanecen independientes. Usar las capacidades existentes de los módulos y del actualizador para evitar duplicar lógica.

## Fase 5 — Atlas Files

### Analizador visual de almacenamiento

Implementación propia inspirada en las funcionalidades de WizTree, integrada como pestaña independiente y accesible desde el menú contextual de una unidad.

- [ ] Implementar el analizador íntegramente en Rust y su UI con GPUI.
- [ ] Lectura de la MFT de NTFS para escaneos rápidos mediante mecanismos de Windows y gestión segura de permisos cuando sean necesarios.
- [ ] Escaneo convencional de FAT32, exFAT y otros sistemas compatibles, incluidas unidades externas.
- [ ] Procesar datos en paralelo con control del consumo de memoria, progreso y cancelación del análisis.
- [ ] Mostrar un treemap interactivo de archivos y carpetas que permita navegar por los elementos según su tamaño.
- [ ] Clasificar por tamaño, extensión y porcentaje ocupado, identificar los archivos más grandes y mostrar resultados por unidad.
- [ ] Abrir archivos y carpetas desde el analizador y permitir su eliminación mediante las operaciones existentes de Atlas Files, con las confirmaciones correspondientes.
- [ ] Validar precisión, rendimiento y comportamiento ante archivos inaccesibles, enlaces y otros casos especiales.

### Búsqueda optimizada

- [ ] Aprovechar el índice de Windows cuando esté disponible y evaluar un índice propio actualizado en segundo plano si es necesario.
- [ ] Mantener resultados correctos y actualizados, con búsqueda convencional como alternativa.
- [ ] Medir velocidad y consumo en búsquedas sobre unidades grandes.

### Operaciones en segundo plano

- [ ] Crear un panel para mostrar operaciones activas y pendientes de copia, movimiento y transferencia.
- [ ] Mostrar progreso, velocidad, tiempo estimado, errores y resultado final.
- [ ] Implementar pausa, reanudación y cancelación donde la operación lo permita, protegiendo la integridad de los archivos.

### Temas personalizados

- [ ] Añadir un editor de temas con colores, transparencias, fondos y bordes.
- [ ] Permitir guardar, activar, importar y exportar temas.
- [ ] Validar formatos y preservar legibilidad y accesibilidad.

## Fase 6 — Atlas Task Manager

### Administrador avanzado de inicio

- [ ] Detectar aplicaciones, servicios y tareas programadas relevantes para el arranque de Windows.
- [ ] Mostrar ubicación, estado, editor e impacto de inicio cuando existan datos fiables.
- [ ] Permitir activar y desactivar entradas con permisos adecuados y restauración del estado anterior.

### Perfiles de rendimiento por aplicación

- [ ] Crear, editar y eliminar perfiles asociados a aplicaciones identificadas por su ejecutable.
- [ ] Aplicar las prioridades y afinidades de CPU configuradas cuando se ejecuten las aplicaciones.
- [ ] Mostrar reglas activas, errores de aplicación y permitir desactivar o restaurar los ajustes.

### Inspector detallado de procesos

- [ ] Mostrar ubicación del ejecutable, firma digital, usuario, proceso padre y permisos.
- [ ] Mostrar módulos cargados y consumo histórico de recursos cuando sea posible.
- [ ] Gestionar correctamente procesos terminados, protegidos o inaccesibles.

## Fase 7 — Validación y publicación

- [ ] Ejecutar todas las comprobaciones locales y automatizadas aplicables a los módulos.
- [ ] Validar compatibilidad con Windows 10 y Windows 11, instalaciones limpias y actualizaciones.
- [ ] Validar seguridad, estabilidad, rendimiento, integración con Windows y recuperación.
- [ ] Reservar las pruebas en VM para actualizaciones pesadas o cambios importantes de configuración, permisos o kernel. No crear snapshots sin autorización de Santiago.
- [ ] Verificar el instalador, actualizador, manifiesto firmado y los artefactos publicados.
- [ ] Publicar actualizaciones incrementales tras validar las fases y preparar Atlas 2.0 cuando se complete la hoja de ruta.

## Prioridades

| Fase | Prioridad | Complejidad |
| --- | --- | --- |
| 1. Instalación e integración | Alta | Media |
| 2. Seguridad y estabilidad | Alta | Alta |
| 3. Optimización | Alta | Media |
| 4. Centro de control | Media | Media |
| 5. Atlas Files | Alta | Muy alta |
| 6. Atlas Task Manager | Media | Alta |
| 7. Validación y publicación | Alta | Alta |

## Registro de avances

| Fecha | Fase | Estado | Validaciones y pendientes |
| --- | --- | --- | --- |
| Inicial | Planificación | Completa | Hoja de ruta documentada. Implementación pendiente de autorización. |

| 2026-12-19 | Fase 1 | En curso | Selector inicial de cuatro opciones, lanzamiento con la cuenta de escritorio y acceso desde el centro. Pendientes las comprobaciones de recuperación, instalador y actualizaciones. |
| 2026-12-19 | Fase 1 | Implementación y validación local | Se añadió el selector inicial, acceso desde el centro, recuperación de comandos previos, integración de restauración desde los módulos y pruebas aisladas de las cuatro opciones, actualización, fallos y cambios de terceros. NSIS y las comprobaciones de compilación Rust superadas. Pendiente verificar el instalador real y las cuentas desconectadas. |
