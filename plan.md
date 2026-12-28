# Plan de desarrollo de Atlas 2.0

## Objetivo y estado

Convertir Atlas en una suite integral de administración de Windows con Atlas Files, Atlas Task Manager y un centro de control común. Mantener las interfaces propias de ambos módulos y utilizar Rust como lenguaje principal. El analizador de almacenamiento será una implementación propia completamente en Rust, con GPUI para la interfaz.

- Versión pública actual: Atlas 2.0.5.
- Repositorio: https://github.com/yexg08/Atlas
- Estado: Atlas 2.0.5 integra RustyFiles 1.3.4 y vuelve a comprobar el escritorio para que los iconos no queden tapados tras Win + D (causa probable, sin confirmar). Se publicó a petición de Santiago tras la compilación, las regresiones y la prueba de arranque en GitHub Actions, sin prueba previa de instalación.
- Santiago autorizó continuar todas las fases y los commits y push de Atlas. Publicar únicamente 2.0 después de las validaciones.
- Actualizar las casillas y el registro de avances al terminar cada fase, indicando qué se verificó y qué queda pendiente. Leer este documento al retomar el proyecto después de una compactación de sesión.
- Por decisión de Santiago, realizar todas las compilaciones pesadas (builds de release, empaquetado, pruebas que requieran reconstrucciones amplias) en GitHub Actions. En su PC ejecutar solo comprobaciones ligeras de código, sintaxis y pruebas acotadas que no reconstruyan los módulos grandes. Evitar recrear las cachés target locales de Atlas Files y Atlas Task Manager; conservar las cachés de dependencias y borrar artefactos temporales locales cuando Santiago lo solicite.

## Fase 1 — Instalación e integración con Windows

- [x] Detectar el explorador de archivos y el administrador de tareas predeterminados actuales durante la primera instalación, incluidas integraciones de terceros y el estado de Windows.
- [x] Mostrar una pantalla con cuatro opciones: solo Atlas Files, solo Atlas Task Manager, ambos o ninguno (conservar las aplicaciones actuales).
- [x] Guardar de forma segura la configuración anterior para restaurarla al desinstalar o desactivar una integración.
- [x] Permitir cambiar la selección desde el centro de control de Atlas.
- [ ] Conservar la selección de usuarios existentes durante las actualizaciones y comprobar las cuatro opciones, la desinstalación y la restauración. Implementación y pruebas aisladas completadas. Pendiente prueba completa de instalación y desinstalación en Windows con UAC y la versión publicada.

## Fase 2 — Seguridad y estabilidad

- [x] Incorporar auditorías automatizadas de las dependencias de Rust en GitHub Actions, revisar los avisos y controlar las vulnerabilidades antes de publicar.
- [ ] Ampliar y verificar la recuperación de actualizaciones fallidas. Implementado control de integridad del candidato, prueba de recursos embebidos, retención de una versión anterior y recuperación ante salida prematura del centro. Prueba aislada de candidato alterado aprobada; falta el ensayo real de arranque y recuperación con UAC.
- [x] Registrar las operaciones privilegiadas con fecha, componente, operación, resultado y errores, protegiendo datos sensibles y permitiendo consultar el historial.
- [x] Revisar la separación entre procesos normales y auxiliares administrativos, aplicar privilegio mínimo y validar las solicitudes de elevación.
- [x] Revisar la integración con PawnIO, las comprobaciones de firma y versión del controlador, el acceso al kernel y las operaciones autorizadas. Mantener las funcionalidades existentes.
- [ ] Firma Authenticode de ejecutables, DLL e instalador implementada como opción de empaquetado local; falta un certificado confiable y comprobar la firma real. Conservar la verificación actual Ed25519 y SHA-256 de las actualizaciones. Gestionar las claves mediante secretos protegidos.

## Fase 3 — Optimización y pruebas automatizadas

- [x] Medir tiempos de compilación, consumo en segundo plano y rendimiento como línea base (Atlas 1.0, auditoría de rendimiento y compilación previa de GitHub).
- [x] Implementar caché de dependencias y artefactos de Rust en GitHub Actions, con invalidación según toolchain, código y dependencias.
- [x] Compilar selectivamente los módulos afectados y reutilizar artefactos compatibles de módulos sin cambios, verificando la integridad del paquete final.
- [ ] Automatizar y ejecutar pruebas de regresión. Añadidas pruebas de candidato, integraciones, exactitud de perfiles y auditoría OSV al flujo de compilación; pendientes ejecución completa y prueba de recuperación real.
- [x] Reducir consumo con monitorización adaptativa del centro (5 s en Inicio, 15 s en las demás secciones), carga bajo demanda de historial y cola de transferencias. Falta medición comparativa.
- [ ] Comparar las mediciones con la línea base y documentar los resultados.

## Fase 4 — Centro de control de Atlas

- [x] Rediseñar la aplicación principal con identidad visual de Atlas y navegación clara.
- [x] Inicio: resumen del estado del equipo y recursos en tiempo real.
- [x] Atlas Files: configuración del explorador y Dock.
- [x] Atlas Task Manager: configuración del módulo.
- [x] Integraciones: aplicaciones predeterminadas, selección de módulos y arranque de Windows.
- [x] Seguridad: estado de permisos, auxiliares administrativos, PawnIO y registro de operaciones.
- [x] Actualizaciones: versión actual, búsqueda de actualizaciones, progreso e historial.
- [x] Diagnóstico y reparación: estado de componentes, acceso a reparación/configuración nativa y verificación de actualizaciones.

Las interfaces nativas de Atlas Files y Atlas Task Manager permanecen independientes. Usar las capacidades existentes de los módulos y del actualizador para evitar duplicar lógica.

## Fase 5 — Atlas Files

### Analizador visual de almacenamiento

Implementación propia inspirada en las funcionalidades de WizTree, integrada como pestaña independiente y accesible desde el menú contextual de una unidad.

- [x] Implementar el analizador íntegramente en Rust y su UI con GPUI.
- [x] Lectura de la MFT de NTFS para escaneos rápidos mediante mecanismos de Windows y gestión segura de permisos cuando sean necesarios.
- [x] Escaneo convencional de FAT32, exFAT y otros sistemas compatibles, incluidas unidades externas.
- [x] Procesar datos en paralelo con control del consumo de memoria, progreso y cancelación del análisis.
- [x] Mostrar un treemap interactivo de archivos y carpetas que permita navegar por los elementos según su tamaño.
- [x] Clasificar por tamaño, extensión y porcentaje ocupado, identificar los archivos más grandes y mostrar resultados por unidad.
- [x] Abrir archivos y carpetas desde el analizador y permitir su eliminación mediante las operaciones existentes de Atlas Files, con las confirmaciones correspondientes.
- [ ] Validar precisión, rendimiento y comportamiento ante archivos inaccesibles, enlaces y otros casos especiales.

### Búsqueda optimizada

- [x] Aprovechar el índice de Windows cuando esté disponible y evaluar un índice propio actualizado en segundo plano si es necesario.
- [x] Mantener resultados correctos y actualizados, con búsqueda convencional como alternativa; se evita iniciar búsquedas adicionales tras alcanzar el límite y se aplica un tope a resultados combinados.
- [ ] Medir velocidad y consumo en búsquedas sobre unidades grandes.

### Operaciones en segundo plano

- [x] Crear un panel para mostrar operaciones activas y pendientes de copia, movimiento y transferencia.
- [x] Mostrar progreso, velocidad, tiempo estimado, errores y resultado final.
- [x] Implementar pausa, reanudación y cancelación donde la operación lo permita, protegiendo la integridad de los archivos.

### Temas personalizados

- [x] Editor de temas: guardado de paleta, editor de colores y transparencias con valores HEX, ajustes de fondo existentes. Pendiente prueba visual y exportación de imagen de fondo como parte del tema.
- [x] Permitir guardar, activar, importar y exportar temas.
- [ ] Validar formatos y preservar legibilidad y accesibilidad.

## Fase 6 — Atlas Task Manager

### Administrador avanzado de inicio

- [x] Detectar aplicaciones, servicios y tareas programadas relevantes para el arranque de Windows.
- [ ] Mostrar ubicación, estado, editor e impacto de inicio cuando existan datos fiables.
- [x] Permitir activar y desactivar entradas con permisos adecuados y restauración del estado anterior.

### Perfiles de rendimiento por aplicación

- [x] Crear, editar y eliminar perfiles asociados a aplicaciones identificadas por su ejecutable.
- [x] Aplicar las prioridades y afinidades de CPU configuradas cuando se ejecuten las aplicaciones.
- [ ] Mostrar reglas activas y errores de aplicación; activar/desactivar y eliminar existen. Falta confirmar restauración automática de la afinidad/prioridad anterior al retirar una regla.

### Inspector detallado de procesos

- [x] Mostrar ubicación, firma Authenticode local, usuario, proceso padre y permisos (la comprobación local no incluye revocación en línea).
- [x] Mostrar módulos cargados y consumo histórico de recursos cuando sea posible.
- [x] Gestionar correctamente procesos terminados, protegidos o inaccesibles.

## Fase 7 — Validación y publicación

- [ ] Ejecutar todas las comprobaciones locales y automatizadas aplicables a los módulos.
- [ ] Validar compatibilidad con Windows 10 y Windows 11, instalaciones limpias y actualizaciones.
- [ ] Validar seguridad, estabilidad, rendimiento, integración con Windows y recuperación.
- [ ] Reservar las pruebas en VM para actualizaciones pesadas o cambios importantes de configuración, permisos o kernel. No crear snapshots sin autorización de Santiago.
- [x] Verificar el instalador, actualizador, manifiesto firmado y los artefactos publicados.
- [x] Publicar una única versión Atlas 2.0 después de completar y validar todas las fases. Evitar las publicaciones intermedias.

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
| 2026-12-19 | Publicación | Plan actualizado | Santiago prefiere agrupar las siete fases en Atlas 2.0. Se solicitó cancelar la compilación de la versión intermedia 1.0.2. |

| 2026-12-19 | Fases 2–6 | Implementación | Auditoría OSV (1241 dependencias, 14 avisos previos revisados, 51 dependencias Git inventariadas), recuperación de candidatos, registro privilegiado, publicación manual, caché, centro de siete secciones, análisis por extensión, cola de transferencias, temas, reglas por ruta y CPU sets, firma local de procesos. Falta verificar compilación final, rendimiento, recuperación real, accesibilidad y VM. |

| 2026-12-19 | Fases 2–6 | Comprobaciones locales | Rust check de Atlas Files y centro, Argus y pruebas de tipos; NSIS y PowerShell válidos; pruebas aisladas de cuatro selecciones y candidato alterado superadas. Quedan validaciones reales, mediciones y certificado Authenticode. |
| 2026-12-20 | Fase 7 | Candidato generado | Commit 9cccbff, ejecución GitHub 50551846240: auditoría, compilación de los tres componentes, regresiones y empaquetado correctos. Publicación omitida. Instalador privado descargado y compartido en modo solo lectura con la VM Windows 10. Se requiere iniciar sesión en la VM. |
| 2026-12-20 | Fase 7 | Correcciones del candidato | Navegación del centro de control (incluido el inicio elevado), fondo del explorador, indicador de búsqueda de actualizaciones, nombres traducidos y acceso al analizador. Las comprobaciones de compilación de ambos módulos y del centro fueron correctas. Nueva compilación privada y validación visual en VM pendientes por Santiago. |
| 2026-12-20 | Fase 7 | Candidato corregido generado | GitHub Actions 50575299854, commit 9d00232: auditoría, tres compilaciones y empaquetado superados; publicación omitida. Instalador privado descargado y verificado, 59846053 bytes, SHA-256 379f78daeb2c486eedeB0b1e333d8512ddf4a009ad84358323277aa0b267762c. Pendiente prueba de Santiago en VM. |
| 2026-12-20 | Fase 7 | Candidato aprobado en VM | Santiago instaló el candidato de la ejecución 50575299854 en Windows 10 y confirmó que funciona correctamente. La publicación de Atlas 2.0 queda pendiente de su autorización. |
| 2026-12-20 | Fase 7 | Atlas 2.0 publicado | Santiago autorizó la publicación. GitHub Actions 50586152137 completó la auditoría, reutilización de componentes validados, empaquetado, firma del manifiesto y pruebas del actualizador. Se verificó que v2.0.0 es la versión pública más reciente y contiene los tres artefactos. |
| 2026-12-20 | Mantenimiento posterior a 2.0 | Duplicados | Se corrigió el diseño de la cabecera para ventanas estrechas, se eliminaron las selecciones iniciales y se añadieron advertencias y comprobación de la copia conservada. Compilación local correcta. Pendiente validación visual y publicación de una versión posterior. |
| 2026-12-20 | Optimización de compilación | Caché por compilador | Se añadió sccache con versión fija y estadísticas, manteniendo la caché exacta por módulos y las auditorías. Modo de medición de edición de Atlas Files aislado del empaquetado y publicación. Pendiente medir ejecución privada fría y posterior recompilación con caché. Referencia previa: Atlas Files 72 min 34 s, Task Manager 21 min 56 s y actualizador 36 s en la ejecución 50575299854. |
| Pendiente | Versión posterior a 2.0.1 | Fondos animados en Atlas Files | Santiago solicitó conservar los fondos estáticos actuales y permitir elegir archivos GIF animados como fondo del explorador. Implementar después de publicar 2.0.1, en Ajustes → Apariencia → Tema y colores → Fondo. Sustituir las opciones limitadas de visibilidad (10, 20, 35 y 50 %) por un deslizador de 0 a 100 % con vista previa inmediata para imágenes estáticas y GIF, retirar la limitación de opacidad del renderizado y comprobar legibilidad, persistencia, consumo y fluidez. |
| Pendiente | Versión posterior a 2.0.1 | Novedades después de actualizar | Abrir automáticamente el centro de control de Atlas tras una actualización instalada correctamente y mostrar la versión y sus cambios en una ventana de novedades. Mostrar una sola vez por versión, con la opción de cerrar y consultar el historial posteriormente. |
| Pendiente | Versión posterior a 2.0.1 | Sincronización segura con RustyFiles | Detectar versiones estables oficiales, verificar la revisión upstream, importar únicamente código fuente mediante comparación de tres vías con la revisión base, revisar cambios y dependencias en un entorno sin secretos ni privilegios de publicación, ejecutar regresiones de Atlas y autoaplicar cambios compatibles de bajo riesgo. Conflictos, cambios privilegiados, nuevas dependencias sensibles, resultados sospechosos o fallos requieren revisión humana; publicación y firma permanecen en el flujo de Atlas. |
| Pendiente | Integraciones de Windows | Diálogo heredado de RustyFiles | En el equipo de Santiago, el RustyFiles original seguía siendo invocado con --pick desde una aplicación pese a tener deshabilitadas sus tareas de inicio. Revisar la integración de Abrir/Guardar y evitar avisos del actualizador original. |
| Pendiente | Versión posterior a 2.0.1 | Iconos independientes | Santiago eligió F1 (carpeta blanca con marca Atlas) para Atlas Files y T1 (A blanca con gráfica cian) para Atlas Task Manager. Se prepararon PNG e ICO multirresolución independientes. Incorporar los dos iconos al empaquetado y a cada módulo; conservar el icono actual del centro de Atlas. |
| Pendiente | Versión posterior a 2.0.1 | Apariencia de Atlas Task Manager | Santiago solicitó personalización de la interfaz similar a Atlas Files. Incorporar un apartado Apariencia con temas, color de acento, materiales de ventana y transparencia, imagen estática y fondo GIF cuando sea compatible y opciones equivalentes a HyperGlass según viabilidad del motor gráfico. Mantener la estructura de navegación y las funciones del administrador de tareas; comprobar legibilidad, fluidez y consumo. |
| 2026-12-20 | Optimización de compilación | Medición completada | Ejecución previa sin sccache 50575299854: Atlas Files 72 min 34 s (paso Build and test). Ejecución privada 50588254714, mismo flujo con sccache inicialmente frío: Atlas Files 54 min 24 s, Task Manager 19 min 50 s, actualizador 40 s; ejecución completa 58 min 07 s, auditoría y empaquetado correctos. Recompilación controlada del mismo commit db302a4, ejecución 50588282963, con un comentario añadido solo en el runner, sin reutilizar el ejecutable final: Atlas Files 44 min 29 s, 18,23 % menos frente a la caché fría y 38,70 % menos frente a la referencia histórica. Duración activa de la prueba 45 min 51 s (excluye la espera de concurrencia); 779 aciertos y 76 fallos de caché, de los cuales 762 aciertos Rust y 76 fallos Rust (90,93 % de aciertos Rust), 0 errores de lectura/escritura o timeouts. Las cifras de la referencia histórica pueden variar por hardware del runner. Validaciones y auditorías superadas; Atlas 2.0.1 no publicado. |
| 2026-12-20 | Atlas 2.0.1 | Publicado | Santiago autorizó la publicación. Ejecución 50598035028 completada en 3 min 32 s, reutilización exacta de los tres módulos, auditoría, empaquetado, firma y pruebas del actualizador correctos. Verificada la publicación pública de v2.0.1 como más reciente, con instalador, manifiesto y firma. Pendiente visto bueno de Santiago para iniciar el desarrollo de 2.0.2. |
| 2026-12-20 | Atlas 2.0.2 | Implementación inicial | Iconos F1 y T1 integrados manteniendo el original de la central; GIF y control de visibilidad completo en Atlas Files, novedades de actualización, apariencia de Task Manager con colores, Mica/Acrílico y fondos con visibilidad, diálogos aislados y sincronización upstream con revisión automática de cambios de bajo riesgo. HyperGlass específico queda pendiente de viabilidad del motor de Task Manager. Validaciones ligeras de sintaxis Rust, catálogos y política Python correctas. Pendiente compilación privada y prueba visual de Santiago. |
| 2026-12-20 | Atlas 2.0.2 | Validación upstream | Ejecución de prueba 50603645894 del monitor: detectó la versión oficial RustyFiles 1.3.1, revisión cf1e6f4d2c095ae1126db73103535cc452da8bcd, con 319 archivos modificados. El control de seguridad exigió revisión humana y omitió la compilación y aplicación del código upstream. Candidato privado propio de Atlas 2.0.2, ejecución 50603643528, en compilación desde 457f78c. |
| 2026-12-20 | Atlas 2.0.2 | Candidato privado generado | Ejecución 50603643528, commit 457f78c: auditoría, regresiones, compilaciones de ambos módulos y actualizador, y empaquetado superados. Instalador descargado y verificado: 60073616 bytes, SHA-256 d6fdfde214e23434b8c0b54da21440826e42dc7511507d8c43984bd43d95d65c. Publicación omitida. Pendientes las pruebas visuales y funcionales de Santiago en la VM; HyperGlass refractivo completo de Task Manager y la revisión humana de RustyFiles 1.3.1 permanecen abiertos. |
| 2026-12-20 | Atlas 2.0.2 | Publicado | Santiago autorizó publicar. GitHub Actions 50648119340 completó la publicación en 3 min 09 s con reutilización exacta de los tres módulos, auditoría, empaquetado, firma del manifiesto y pruebas del actualizador correctos. Verificada la versión pública más reciente v2.0.2, con instalador, manifiesto, firma y notas de la versión. |
| Pendiente | Atlas 2.0.3 | Actualizaciones en segundo plano | Búsqueda al iniciar sesión, cada 30 minutos y al abrir ambos módulos o el centro, mediante tarea de Windows por usuario con permisos normales. Comprobaciones automáticas limitadas a una cada 10 minutos por versión instalada, búsqueda manual inmediata, manifiesto firmado y confirmación antes de descargar e instalar. Comprobaciones ligeras del runtime Rust, sintaxis PowerShell y pruebas de frecuencia e identificación de tareas superadas. Pendientes compilación en GitHub Actions y prueba funcional de Santiago, incluida la instalación, búsqueda sin módulos abiertos, actualización y desinstalación. |
| 2026-12-20 | Atlas 2.0.3 | RustyFiles 1.3.1 integrado y validado | Revisión de la etiqueta oficial v1.3.1 (cf1e6f4d2c095ae1126db73103535cc452da8bcd), 319 rutas y 69 solapamientos; fusión de código y catálogos preservando integración de Atlas, fondos, analizador, firma y permisos. Se excluyeron los cambios del flujo de publicación upstream y del catálogo de binarios externos (HyperTask, inalterm y rustyeq); Atlas utiliza su catálogo incluido, mantiene Ctrl+Shift+Esc para Windows/Atlas Task Manager y el terminal elevado de Windows. Historial del portapapeles opcional, en memoria y sin elevación, con controles de privacidad reforzados. Se integró el manejo de Drive con restauración de asociaciones y protección frente a cambios de terceros. Inventario Windows sin nuevas identidades de paquetes externos; auditoría OSV de 1241 paquetes: 14 hallazgos ya revisados, 0 sin revisar, 51 dependencias Git inventariadas. Sintaxis de los 171 archivos Rust modificados y metadatos de manifiestos, catálogos y PowerShell correctos; 20 pruebas ligeras de privacidad y límites de memoria del portapapeles superadas y prueba aislada del registro de integraciones y recuperación de unidades correcta. La ejecución inicial 50661275318 (b5bda33) fue sustituida tras reforzar la parada del capturador del portapapeles y la alineación de la lectura del token. La ejecución privada 50661749081 (ee012e7) finalizó correctamente en 70 min 54 s: auditoría, compilación de los tres componentes, 67 pruebas de regresión de Files, pruebas de integraciones y empaquetado superados. Artefacto atlas-release-candidate 17383002952 disponible (61 626 392 bytes empaquetado). Publicación omitida. Pendiente validación funcional de Santiago en VM antes de publicar la versión final. |

## Atlas 2.0.3 — ampliacion acordada

- [x] Atlas Files: limpieza inteligente de temporales, caches de aplicaciones, juegos y desarrollo; exclusiones de duplicados; favoritos de busqueda; validar comparacion y paneles dobles.
- [x] Atlas Task Manager: HyperGlass en sistemas compatibles sin modo experimental de Windows 10; alertas de CPU/RAM/temperatura; historial local de siete dias mientras se ejecuta; perfiles automaticos.
- [x] Centro: salud, consumo por modulo, exportacion/importacion segura y recuperacion de versiones.
- [x] Rendimiento: medir arranque y Dock antes/despues y limitar trabajo en segundo plano.
- [x] Argus: monitor de versiones oficiales; revision humana obligatoria para permisos, servicios y PawnIO.
- [x] Priorizar Rust en nuevas funciones, inventariar tecnologias restantes, compilar en Actions y preparar candidato sin publicar.

### Estado de la ampliación (código local)

- Atlas Files: limpieza con selección manual, límite de antigüedad y verificación de identidad antes de reciclar; exclusiones temporales y persistentes de duplicados; favoritos por carpeta y consulta. Comparación y panel doble ya existen y quedan pendientes de regresión visual.
- Task Manager: HyperGlass refractivo compartiendo el motor Rust con Files, solo sistema compatible y captura propia; alertas sostenidas con umbral configurable y enfriamiento; historial local predeterminado de siete días con pausa al ocultar la ventana; perfiles automáticos con restauración condicionada a la identidad y estado exacto del proceso, sin ampliar las rutas privilegiadas. La restauración se omite ante falta de acceso local, cambios externos o estado no verificable.
- Centro: CPU, RAM y disco; consumo de Files/Dock agrupados, Task Manager y centro por ruta de ejecutable instalada; accesos a las herramientas existentes de importación/exportación de cada módulo; recuperación desde Actualizaciones con confirmación. Pendiente un archivo de configuración combinado y separar métricas de Dock y auxiliares.
- Dock: frecuencia de comprobación del tono con ajuste adaptativo desactivado de 250 ms a 1 s (75 % menos comprobaciones en ese estado). Medición real de arranque y consumo antes/después pendiente en entorno de pruebas.
- Argus: monitor oficial cada seis horas, solo cambios de traducción existentes con estructura y marcadores idénticos pueden pasar automáticamente a la validación; código, privilegios, kernel, dependencias y conflictos requieren intervención humana. No se descargan ejecutables externos.
- Comprobaciones ligeras: análisis sintáctico Rust, manifiestos Cargo bloqueados sin dependencias, pruebas del runtime y política de importación. Pendiente compilación completa de ambos módulos, regresiones de interfaz y revisión de operaciones privilegiadas antes de publicar. Santiago revisará el candidato personalmente.
- Política de compilación: GitHub Actions para compilaciones pesadas; evitar regenerar las carpetas target grandes en el equipo local. No se ha publicado la ampliación.

### Revisión técnica antes de publicación

- Comprobaciones completadas en esta sesión: 26 archivos Rust analizados sintácticamente, metadatos Cargo de Argus, RustyFiles y runtime válidos; 2 pruebas del runtime, 2 pruebas Rust aisladas de alertas y límites de caché, 3 pruebas de política upstream. Sin errores de diferencias Git.
- Las compilaciones completas de los módulos y pruebas adicionales se ejecutarán en GitHub Actions. La huella de caché de Task Manager ahora incluye el motor rf-glass y sus manifiestos compartidos para impedir reutilizar un binario desactualizado.
- Inventario para una posterior migración a Rust: los módulos principales y el actualizador firmado ya están en Rust. Quedan los scripts PowerShell de búsqueda y despacho de actualizaciones, integraciones de Windows y recuperación (prioridad de migración); auditoría y sincronización upstream en Python (prioridad secundaria); NSIS para el instalador y YAML para orquestación de CI son formatos de infraestructura. No se recomienda convertir los catálogos JSON, TOML o recursos gráficos a código Rust.
- Pendientes antes de dar la versión por lista: validación de tipos y compilación completa en Actions, revisión manual de restauración de perfiles y motor de captura, medición empírica de rendimiento, exportación conjunta de configuración y métricas independientes del Dock y auxiliares. La versión no está publicada.

### Cierre de los seis puntos pendientes

- Configuración conjunta: copia JSON versionada con lista de ajustes portátiles de Files, Task Manager y preferencias de interfaz (apariencia, escala, alertas, vistas). Importación validada y confirmada desde el centro con ambos módulos cerrados; combina los campos permitidos, conserva copias locales de recuperación y comprueba que los archivos no cambien antes de escribir. Permisos, reglas de procesos, rutas, programas, historiales y credenciales permanecen fuera de la copia conjunta. Los respaldos completos por módulo continúan disponibles.
- Métricas: Dock identificado por su servidor IPC de instancia y ruta del ejecutable, sin requerir elevación; DirectLook, centro y auxiliares separados, servicio de sistema sujeto a permisos de lectura. Si un proceso protegido es inaccesible la métrica aparece sin datos.
- Rendimiento: comparación de tres muestras de Files y Dock contra ejecución privada validada 50661749081, en el mismo runner de GitHub Actions con configuraciones aisladas y sin sustituciones de shell. Indicadores: tiempo hasta inactividad inicial del bucle de mensajes, CPU promedio y conjunto de trabajo promedio. La preparación del escritorio gráfico de Actions puede limitar la medición; registrar faltantes explícitamente. Esta prueba no mide la primera pintura de la ventana ni la interacción visual.
- Seguridad: HyperGlass de Task Manager permite únicamente sesión de captura compatible y falla a Mica si no se puede usar; no habilita afinidad de exclusión de capturas ni modifica PawnIO. Restauración de perfiles usa identidad PID + nacimiento, lectura del estado previo y comprobación exacta del estado aplicado, sin rutas nuevas de elevación ni reintento ante cambios externos. Los estados no verificables o cuyo acceso falla se conservan para revisión. La importación conjunta no permite configurar ejecutables o permisos.
- Pendiente: validar el candidato en Actions, revisar sus métricas y reportar cualquier error; Santiago confirmó nuevamente que los commits y push de Atlas están autorizados. Publicación sigue pendiente de visto bueno.

- Revisión adicional del limpiador: TEMP solo se admite dentro del directorio esperado LocalAppData/Temp; las compilaciones de Cargo requieren el encabezado auténtico de CACHEDIR.TAG, Cargo.toml y comprobación individual antes de reciclar. Se descartó confiar en un TEMP redirigido a una carpeta personal.
- Auditoría del runtime restante: `updater/src/lib.rs` y `install.rs` ya verifican manifiesto Ed25519, SHA-256 y paquete. La prioridad futura de Rust es reemplazar la descarga/planificación e historial de `atlas-check-updates.ps1` y `atlas-update-dispatch.ps1`, después trasladar la selección, registro/restauración de asociaciones y tareas programadas de `atlas-integrations.ps1`, y finalmente la recuperación y mantenimiento de `atlas-recovery.ps1` y `atlas-maintenance.ps1`, preservando sus pruebas de registro y permisos. La lectura de eventos privilegiados desde el centro puede migrar a la API Windows Event Log. La migración de scripts de compilación, firma, pruebas, NSIS y YAML es secundaria al código que se ejecuta en el PC del usuario.
- Candidato privado inicial 50688063127, commit 0b59988: auditoría y actualizador completaron correctamente. El test Rust aislado de la lista de configuración portátil rechazó permisos, fondo remoto y campos desconocidos. Compilación de módulos en curso.

- Inventario de revisión: 1810 archivos Rust rastreados fuera de vendor, website y macos; los seis C++ detectados fuera de esos directorios pertenecen a `argus/tools/window-probe`, útiles para pruebas y no incluidos en el instalador Atlas. Los scripts JavaScript de Argus son herramientas de desarrollo, documentación y pruebas; la aplicación Swift de RustyFiles para macOS es un destino independiente. PawnIO y sus módulos firmados siguen siendo dependencias de telemetría de terceros, sin modificaciones de kernel en esta ampliación. Las métricas de ventanas de usuario se limitan a la sesión actual y muestran explícitamente cuando el Dock no se puede identificar.
- Prueba ligera añadida: el analizador de limpieza rechazó un CACHEDIR.TAG falso y aceptó la firma real; rechazó una carpeta Documents configurada como TEMP. Dos pruebas Rust aisladas correctas.

- Ejecución privada 50688063127: Files compiló su biblioteca y ejecutable principal; la compilación del centro falló por el atributo condicional aplicado a una expresión de asignación en el botón de recuperación (E0658). Corregido mediante bloque condicional soportado por Rust estable. El candidato 50689581704 se canceló antes de iniciar para evitar repetir el error. Auditoría y actualizador correctos; seguimiento de Argus continúa.

- Ejecución 50691111513: auditoría, Task Manager y actualizador correctos; Files y centro compilaron y superaron 62 pruebas iniciales (centro 4, integración 8, clipboard Windows 18, comparación 12, clipboard core 20). La macro de prueba de GPUI se importaba accidentalmente con `super::*` en limpieza. Se sustituyó por importaciones explícitas, siguiendo el patrón ya usado por duplicados, antes de repetir la validación privada.

- Candidato privado 50721330598, commit a276bc9, en ejecución con publicación desactivada y comparación de rendimiento contra 50661749081. Auditoría, actualizador y Task Manager correctos; Files en compilación y pruebas. No se debe publicar antes de la revisión y prueba de Santiago.

### Validación privada final de la ampliación

- Ejecución 50721330598 (commit a276bc94b873e09aa9ec02bfd19598b621fbd45a): éxito. Auditoría, tres módulos, regresiones, empaquetado y medición de rendimiento completados. Publicación omitida expresamente. Files superó 83 pruebas (centro 4, integración 8, portapapeles Windows 18, comparación 12, portapapeles core 20, limpieza 2, detección de duplicados 13, interfaz lógica de duplicados 5, catálogo 1). La revisión de permisos y captura está documentada; falta validación visual/funcional de Santiago, incluida la copia conjunta, HyperGlass y perfiles en un sistema compatible.
- Instalador privado: `C:/Users/santi/Documents/Codex/2026-12-13/ey/work/atlas-2.0.3-candidate-50721330598/Atlas-2.0.3-x64-setup.exe` (61639753 bytes), SHA-256 `9e1f6ce2bad757a22679cecee2e69752fea2e7b47a9e2a3d0ab698d1823c7181`. Incluye notas, actualizador y clave pública. No instalar automáticamente en el equipo de Santiago.
- Medianas de tres muestras por versión en el mismo runner Windows, frente a 50661749081: Files, tiempo hasta la inactividad inicial del bucle de mensajes 36.73 → 30.23 ms (-17.7%), conjunto de trabajo 77.13 → 76.73 MiB (-0.52%), CPU 0.078 → 0.156% (+0.078 puntos porcentuales). Dock, 21.12 → 22.33 ms (+5.7%), 61.74 → 61.71 MiB (-0.05%), CPU 0.117 → 0.194% (+0.077 puntos porcentuales). CPU muy baja y variable entre muestras, sin evidencia de una reducción empírica sostenida; la reducción de frecuencia de comprobación del tono con modo adaptativo desactivado sigue siendo del 75%. Las mediciones no son equivalentes a tiempo de primera pintura ni a una sesión de uso real. Datos en `runtime-measurements.json` del artefacto privado `atlas-runtime-measurements`.
- Los seis puntos solicitados han sido implementados y verificados hasta el alcance de automatización disponible. Pendiente que Santiago pruebe el instalador y autorice la publicación de Atlas 2.0.3.

- **Atlas 2.0.3 publicado.** Santiago confirmó la validación del candidato y autorizó la publicación. GitHub Actions 50729724757 finalizó correctamente con reutilización de los módulos validados, auditoría, empaquetado, firma y verificación del manifiesto, simulación de detección de actualización y publicación. Verificada v2.0.3 como la última versión estable pública (21/12/2026 04:44 UTC). Instalador público: 61646769 bytes, SHA-256 e73409fa23c30d74c837dec03a2065d03605b5d983a3385866dbc531e8838f1b. Disponibles instalador, manifest.json y manifest.sig. Las versiones anteriores pueden detectar la actualización mediante el actualizador de Atlas.

## Atlas 2.0.4

- RustyFiles 1.3.2 (revisión 2916fe123fb08b455ebc0698363e7d6c8fc4a197) integrado a mano. Se mantuvieron el catálogo de complementos de Atlas (sin hypersnip), una sola confirmación USB en el ayudante de administrador y el nombre Atlas Files en los textos nuevos. La exportación de temas de Atlas todavía no copia las fuentes propias.
- La tarea de búsqueda de actualizaciones usa `conhost.exe --headless` para no abrir una ventana. La actualización y la desinstalación exigen cerrar Atlas Task Manager desde la bandeja.
- Candidato privado 51748962944 (commit 2e83c6c): auditoría, tres módulos, regresiones y empaquetado correctos.
- **Atlas 2.0.4 publicado** a petición de Santiago. GitHub Actions 51755571950, mismo commit. Verificada v2.0.4 como la versión estable más reciente (25/12/2026 08:33 UTC). Instalador: 62362677 bytes, SHA-256 42cff43beea0e4ded776d5e80e5b9f35c92def77378780749a888a0d24f08976, con manifest.json y manifest.sig.
- Pendiente prueba de instalación y uso: tarea de actualizaciones sin ventana (también en Windows 10), temas, USB, centro y Task Manager. Volver a la 2.0.3 conserva la tarea nueva, que esa versión no reconoce.

## Atlas 2.0.5

- RustyFiles 1.3.4 (revisión 2b7940947639e814be8354182bf47145d4df56d2, incluye la 1.3.3) integrado a mano. Cambia la librería de interfaz; el centro de control y la limpieza se portaron a ella. DirectLook pasa a ejecutarse dentro de rustyfiles.exe.
- Se mantuvieron el catálogo de complementos de Atlas, el límite de dos transferencias simultáneas dentro de la cola nueva y la comprobación de la copia conservada en duplicados. La pestaña de novedades de RustyFiles queda desactivada dentro de Atlas. El ayudante de administrador pasa a la versión 9.
- Escritorio: el orden de las ventanas se revisa varias veces tras cada cambio y cada segundo mientras el escritorio está delante.
- Candidato privado 51816387014 (commit 46035c1): auditoría, tres módulos, regresiones, empaquetado y arranque de Files y Dock medidos en las tres muestras.
- **Atlas 2.0.5 publicado** a petición de Santiago. GitHub Actions 51832319571, mismo commit. Verificada v2.0.5 como la versión estable más reciente (25/12/2026 18:57 UTC). Instalador: 49455562 bytes, SHA-256 e88f2f30c34e0824c1ffc1a7942a26f63dc33fabeefef75085fc1ce84f8b14c0, con manifest.json y manifest.sig.
- Pendiente prueba de instalación y uso: centro de control, Task Manager, limpieza, duplicados, favoritos, temas, Dock, DirectLook y Win + D.

## Versión 2.0.6 (publicada)

Publicada como estable el 2026-12-25 (`v2.0.6`, commit `8762cbe`, ejecución 51845952837). La primera ejecución (51842997390) pasó pruebas y compilación y se detuvo en la prueba de arranque: `--test` exige `--identifier`. "Sin probar" indica que el código está escrito pero nadie lo ha visto funcionar.

- [x] Novedades detalladas por módulo, con las notas de 2.0.5 y 2.0.6 escritas. (Sin probar en pantalla.)
- [x] Aviso de versiones nuevas: los monitores abren un issue cuando una versión requiere revisión. (Sin verificar en Actions.)
- [x] Integrar Argus 0.9.2. Santiago aprobó el 2026-12-25 los cambios privilegiados (servicio, permisos de administrador, instalación y sensores). La limpieza portátil y el botón «Obtener instalador», nuevos en 0.9.2, quedan ocultos dentro de Atlas: borrarían su ejecutable o instalarían un segundo Task Manager.
- [x] El actualizador cierra Atlas Task Manager tras la confirmación de Windows y lo vuelve a abrir. (Sin probar. La actualización de 2.0.5 a 2.0.6 todavía la hace el script antiguo: hay que cerrar Task Manager a mano.)
- [ ] Canal de prueba para publicar primero a un solo equipo antes de liberar la versión. (Código y workflow listos, sin probar en una publicación real.)
- [x] Prueba de arranque en CI para el centro de control y Task Manager. (Verificada en la ejecución 51845952837.)
- [x] Traducidos al español los 263 textos que faltaban en los catálogos `es-419` y `es-ES`.
- [x] Compilación: `rf-app/build.rs` ya no vigila `directlook.rc`, que obligaba a recompilar `rf-app` en cada paso de pruebas.
- [x] Compilación: pruebas sin optimizar, una sola selección de paquetes y en un trabajo paralelo que debe pasar antes de empaquetar. Solo se omiten si esas mismas fuentes ya pasaron.
- [x] Compilación: `CARGO_BUILD_JOBS` sube de 2 a 4.
- [x] Compilación: sccache revisado y conservado. Las cero peticiones se debían a que su servidor se apagaba; con `SCCACHE_IDLE_TIMEOUT` en 0 reporta 784 peticiones y 599 aciertos en Atlas Files (ejecución 51845952837, completa en 28 minutos).
- [x] Compilación: Task Manager con `lto = "thin"`: sin cambio, el workflow ya lo aplica con `CARGO_PROFILE_RELEASE_LTO`.
- [x] Compilación: revisión rápida aparte en `atlas-check.yml`, de ejecución manual.
- [x] DirectLook opcional desde la página Funciones del centro. (Sin probar.)
- [ ] Búsqueda de actualizaciones más liviana y en Rust (sobre `updater/`), sin arrancar PowerShell cada 30 minutos. (`atlas-updater.exe` cubre la tarea programada; el botón del centro y el acceso del menú siguen con el script. Falta probar la tarea y una actualización reales.)
- [ ] Errores repetidos de Atlas Files (Papelera y ventanas). Desde la instalación de 2.0.5 no se han repetido (16 líneas de registro, 2 avisos sin importancia): revisar de nuevo tras varios días de uso antes de tocar código.
- [x] Página Funciones en el centro de control. (Sin probar.)
- [x] Copia automática semanal de los ajustes, con las últimas 8. (Sin probar.)
- [x] hypersnip 0.2.3 en el catálogo de complementos, opcional y experimental.

Orden de publicación:

1. Compilar un candidato privado (workflow sin publicar) e instalarlo.
2. Comprobar que la tarea programada ejecute `atlas-updater.exe dispatch` y que avance `LastCheckUtc`.
3. Publicar la versión siguiente con `channel=test` en este equipo (`atlas-updater.exe channel test`).
4. Promoverla: `gh release edit vX.Y.Z --repo yexg08/Atlas --prerelease=false --latest`.

Prioridad del proyecto (indicada por Santiago): Rust. El código nuevo se escribe en Rust siempre que sea posible.

## Próxima versión: camino a 3.0.0

Acordado con Santiago el 2026-12-25. Sin empezar. Atlas pasa de reunir dos programas a ser un entorno propio. Las entregas 2.1 a 2.4 salen por el canal de prueba; 3.0.0 es la versión estable completa. Las correcciones urgentes para estable siguen como 2.0.x.

### Reglas para todas las entregas

- El código nuevo va en Rust y, siempre que se pueda, en archivos o crates propios de Atlas. Cada parche dentro de `rustyfiles/` o `argus/` complica las integraciones siguientes.
- Todo lo que se quede ejecutándose en segundo plano viene desactivado.
- Antes de construir un reemplazo, revisar que RustyFiles o Argus no lo tengan ya ni lo acaben de publicar. Sus versiones nuevas se integran al empezar cada entrega, no a mitad.
- Novedades separadas por módulo y prueba en pantalla de Santiago antes de pasar a la siguiente.

### Antes de empezar

- [ ] Probar la 2.0.6 en pantalla: página Funciones, copia en Documentos «Atlas Copias», novedades por módulo, Task Manager 0.9.2 con el servicio actualizado, sensores sin congelar el equipo y complemento hypersnip.
- [x] El actualizador en Rust registra sus búsquedas: la tarea de las 00:25:57 UTC del 2026-12-26 dejó `LastCheckUtc` con esa misma hora y resultado 0.
- [ ] Activar el canal de prueba en el equipo (`atlas-updater.exe channel test`). Nunca se ha usado y todas las entregas dependen de él.
- [ ] Confirmar Win + D.

### 2.1: aspecto y ajustes

Escrita el 2026-12-25 y enviada al canal de prueba como 2.1.0. Santiago la probó y todo funciona salvo Apariencia, que cerraba el centro porque faltaba el tema de controles de rf_ui. Corregido en 2.1.1, con una prueba que dibuja cada página del centro.

- [x] 1. Mecanismo de apariencia: el tema se guarda en `%APPDATA%\Atlas\theme.txt` (`atlas-runtime/src/theme.rs`, sin dependencias). El centro lo escribe junto con los ajustes de Atlas Files; el Dock sigue ese archivo y Files abierto y Task Manager aplican cada revisión nueva con su propio código, una sola vez. Lo que se cambie después dentro de un programa se respeta.
- [x] 2. Página Apariencia en el centro: modo, acento (12 colores, el de Windows o uno escrito), material, tinte del cristal del Dock con intensidad y miniatura del escritorio. Sin tema previo parte de lo que Files ya tiene. Un tema de carpeta de Files se deja de usar al elegir en el centro.
- [x] 3. Centro de control rediseñado: colores del tema, navegación con Heroicons (`branding/heroicons/`, MIT) e Inicio con la miniatura.
- [x] 4. Siete temas listos, guardar y abrir archivos `.atlas-theme`. No reutiliza los paquetes de temas de Files: describen solo ese programa.
- [x] 5. Acento sacado del fondo de pantalla (avisa si el fondo no tiene un color que destaque).
- [x] 6. Enlaces directos desde Funciones, con la fila resaltada. El error de la 2.0.6 era apuntar a General: portapapeles y emojis están en Teclado y entrada. Nube y hypersnip abren Complementos sin resaltar.
- [x] 7. Complementos por defecto (`atlas_defaults.rs`): pregunta al instalar y se deshace en Funciones. inalterm responde a `cmd` y añade «Abrir en inalterm aquí» en el Explorador (en Windows 11 aparece dentro de «Mostrar más opciones»); hypersnip toma Impr Pant y arranca con Windows.
  - [ ] Win + Shift + S para hypersnip (no hecho).
  - [ ] inalterm como terminal predeterminada de Windows (no investigado; no se secuestra `cmd.exe`).
- [x] 8. El botón «Buscar actualizaciones» usa `atlas-updater.exe check`. El acceso del menú Inicio sigue con el script porque la recuperación lo valida.
- [x] Probada por Santiago en la 2.1.1 (canal de prueba): todo funciona. La estable sigue en 2.0.6.

### 2.2: Dock decorado

Pedido por Santiago: personalizar la barra con adornos y mascotas de estilo tierno, sin perder el cristal. Parte de lo que ya hay: nieve y escarcha de temporada en las islas (`seasonal.rs`, `dock/snow_strip.rs`). Se entrega en dos pasos: primero la capa con imágenes propias, y el resto cuando Santiago confirme que se ve bien.

- [x] Dónde vive: un proceso aparte (`rustyfiles.exe --atlas-decor`) que arranca el Dock y termina con él, para que un fallo no tumbe la barra. Dibuja ventanas transparentes encima de cada isla, localizadas por su región visible, sin parchear `rf-app/src/dock/`. (Sin probar en pantalla.)
- [x] Importar imágenes propias (PNG, APNG, GIF, WEBP, JPEG; hasta 16 MB y 2048 px). Se copian a `%APPDATA%\Atlas\Decor`. Atlas no incluye ni imita personajes con dueño (Pusheen, Chiikawa, Cinnamoroll): el repositorio y el instalador son públicos.
- [x] Editor en la página Adornos, con el propio Dock como vista previa: isla, posición X e Y, ancho y alto con candado, opacidad, giro, volteo, velocidad y pausa, orden, duplicar, quitar y restablecer. (Sin probar en pantalla.)
- [x] Desactivado hasta añadir una imagen. Se retira a pantalla completa y con la sesión bloqueada, y con ahorro de batería deja de animarse. El proceso solo existe mientras hay adornos.
- [ ] Arrastrar un adorno con el ratón sobre el Dock.
- [ ] Elegir monitor. Hoy se repite en cada monitor con Dock.
- [ ] Dock a los lados o arriba: hoy solo se muestran con el Dock abajo.
- [ ] Partículas en cualquier época: nieve, pétalos, estrellas, brillos, corazones y burbujas, con intensidad y color.
- [ ] Mascotas originales que caminan, duermen y reaccionan al pasar el puntero.
- [ ] Guardar la decoración junto con el tema en un pack de un solo archivo. Los packs vienen de otras personas: validar tamaños y no aceptar rutas.
- [ ] Modo juego (con la 2.3).
- [ ] Medir el consumo en el equipo.
- «Detrás de los iconos» no es posible desde fuera: iconos y cristal son una misma ventana. El orden se elige entre adornos.

### 2.3: ventanas y programas

Se entrega en dos partes: 2.3.0 trae lo que no necesita nada ejecutándose de fondo.

- [x] 2.3.0. Barras arrastrables en el editor de Adornos (Santiago probó la 2.2.0, funciona bien, y pidió menos botones).
- [x] 2.3.0. Desinstalador: programas del registro (máquina y usuario), cada uno con su desinstalador y sin modo silencioso. Después ofrece solo la carpeta que el programa declaró, si es segura, y la manda a la Papelera tras confirmar. No se buscan restos por nombre. (Probado por Santiago en la 2.3.0.)
- [ ] Apps de Microsoft Store en el desinstalador.
- [ ] Zonas para acomodar ventanas, con atajos de teclado y sin ganchos de ratón. No existe nada parecido (las «disposiciones» de Atlas Files son vistas de carpeta). Las ventanas de administrador no se pueden mover.
- [ ] Modo juego: revisar antes lo que el Dock ya hace a pantalla completa.
- [ ] Perfiles (Trabajo, Juego, Noche): tema, adornos y unos pocos ajustes, con atajo. El horario, después.

### 2.4: reemplazos

- [ ] Visor de fotos con girar, recortar y redimensionar, partiendo de la vista previa actual (DirectLook).
- [ ] Editor de notas con pestañas.
- [ ] Cuentagotas y regla. Mantener el equipo despierto ya existe en los ajustes rápidos del Dock.
- [ ] Grabador de pantalla o ventana con audio. Es lo más costoso.
- Windows no permite que un programa se ponga como visor o editor predeterminado por su cuenta: se abre Configuración para que la persona lo elija.

### 3.0.0: cierre

- [ ] Widgets de escritorio.
- [ ] Bienvenida de primer uso.
- [ ] Pasar a Rust lo que queda en PowerShell (integraciones, tareas, mantenimiento y recuperación).
- [ ] Errores repetidos de Atlas Files, si vuelven a aparecer.
- [ ] Pulido y publicación estable.

### Camino final a la 3.0.0 (escrito el 2026-12-26)

Santiago pidió construir todo lo que faltaba y dejarlo como 3.0.0, que él prueba primero en el canal de prueba. La estable sigue en 2.0.6 hasta que lo diga. Las correcciones salen como 3.0.x. Las pruebas pasan; nada de esto se ha visto en pantalla.

- [x] Partículas, tres mascotas originales (Mochi, Nube, Brote) y packs `.atlas-pack` con las imágenes validadas y renombradas.
- [x] Zonas (Ctrl + Alt + Shift + número, sin ganchos de ratón), modo juego y tres perfiles (Ctrl + Alt + Shift + F1 a F3). Todo vive en el proceso auxiliar del Dock.
- [x] Apps de Microsoft Store en el desinstalador (se ocultan las del sistema y las piezas compartidas).
- [x] Notas, cuentagotas y regla, y visor de fotos (girar, voltear, recortar, escalar; nunca sobrescribe).
- [x] Grabación: se abre hypersnip, que ya graba GIF de 3 a 30 segundos. No se hizo un grabador propio de video (su autor anuncia ese complemento).
- [x] Widgets (reloj y estado) y bienvenida en instalaciones nuevas.
- [ ] Reescribir en Rust los scripts de instalación, desinstalación y recuperación. Fuera de la 3.0.0 por ser la red de seguridad; decide Santiago.
- [ ] Probar en pantalla cada función y medir el consumo del proceso auxiliar.
- [ ] Arrastrar adornos con el ratón, elegir monitor y Dock a los lados o arriba.
- [x] 3.0.1. Aviso en el centro (Inicio y Atlas Files) cuando un RustyFiles suelto tiene las carpetas, con botón para desinstalarlo. Sin verlo en pantalla.
- [x] 3.0.1. La restauración del explorador anterior (`Restore-Files`) ya no devuelve un programa que no está en el disco. Cubierto en `test-integrations.ps1`.

### 3.1.0: widgets interactivos y estilos (propuesta del 2026-12-26, sin empezar)

Pedido por Santiago con dos capturas (controles tipo Centro de control y un reproductor con barras al fondo): widgets en el escritorio, uno solo para Spotify con animación según la música, y estilos que no sean de cristal con color propio para widgets y pastillas del Dock.

Punto de partida: los widgets de la 3.0.0 (reloj y estado) no reciben clics (`WS_EX_TRANSPARENT`) ni son de cristal (panel oscuro dibujado en CPU). Los interactivos necesitan ventanas nuevas; `rf-glass` se puede usar en ellas, no sobre la superficie actual.

Entrega 1 (se ve y se mueve), escrita el 2026-12-26. Las pruebas pasan; nada visto en pantalla, sin commit ni publicar.
- [x] Proceso propio `rustyfiles.exe --atlas-widgets` (`atlas_widgets/`), lo arranca el Dock; ventana sobre el escritorio que se arrastra.
- [x] Widget de Spotify: carátula, título, anterior, pausa, siguiente y barra de avance. Se activa en Ventanas.
- [x] Barras según el volumen (historia con topes que caen, color de la carátula), medidor de la sesión de Spotify (`rf-win/src/atlas_meter.rs`). Sin espectro por frecuencias.
- [x] Estilo Cristal, Sólido o Degradado en Apariencia (`theme.txt`), para widgets y, si se marca, pastillas del Dock. Los paneles del Dock siguen de cristal.
- [ ] Probar en pantalla (arrastre, Win + D, cristal, barras con Spotify) y medir el consumo de los dos procesos.

Ampliación del widget (2026-12-27), pedida por Santiago. Sin commit publicado ni ver en pantalla.
- [x] Ya no es solo de Spotify: muestra el reproductor que esté sonando (Riff, Spotify, YouTube en el navegador, el reproductor de Windows). El que suena va antes que el que está en pausa y, si hay varios, un clic en el nombre pasa al siguiente.
- [x] Un programa que suena sin decirle a Windows qué reproduce (un juego, VLC) sale con su nombre y su icono, sin controles.
- [x] Barras por frecuencias, las mismas de la barra inferior de Riff: cada una se queda en su sitio y sube desde abajo. Sustituyen a la historia de volumen que se desplazaba.
- [x] El sonido se escucha en la salida predeterminada (`rf-win/src/atlas_sound.rs`), solo mientras el widget se ve y algo suena. Se guarda menos de una décima de segundo en memoria; no se graba ni se envía nada.
- [x] Sin nada sonando, el botón abre Riff si está instalado y si no Spotify.
- [ ] Probar en pantalla y medir el consumo.

Entrega 2 (controles)
- [ ] Reales: volumen y salida, brillo, modo oscuro, mantener despierto, modo de energía y Bluetooth.
- [ ] Atajos (Windows no deja activarlos desde un programa): concentración, luz nocturna, modo avión, transmitir y proyectar.
- [ ] Atajos propios: compartir en cercanía (Ferry), captura y GIF (hypersnip).

Condiciones: animar solo mientras suena y el widget se ve, pausar en pantalla completa y ahorro de batería, y medir el consumo antes de darlo por hecho. Sin logo de Spotify (carátula de la canción).

### Por definir

- Otros cambios que Santiago va a enviar.

### 3.2.0: Atlas Clips

Grabadora de clips en Rust que reemplaza a Xbox Game Bar. Su plan, resultados y pendientes están en [clips/PLAN.md](clips/PLAN.md).

### Próxima actualización: ofrecer Riff

Pedido por Santiago el 2026-12-28. Sin empezar.

- [ ] Ofrecer instalar Riff a quien instala Atlas por primera vez (en la bienvenida) y, una sola vez, a quien ya lo usa y no lo tiene. Es opcional: si dice que no, no se vuelve a preguntar y queda un botón en el centro para instalarlo después.
- [ ] Antes hace falta que Riff se pueda descargar: `yexg08/Riff` es público pero no tiene ninguna versión publicada (hoy se instala con `cargo install`). Publicar un instalador o binario de Windows, con su firma o huella, que Atlas verifique antes de ejecutarlo.
- [ ] Atlas solo reconoce Riff en `.cargo\bin` (`riff_program` en `atlas_widgets/mod.rs`). Debe reconocer también donde lo deje la nueva instalación.
- [ ] Decidir cómo se actualiza Riff después (su actualizador propio sigue apagado).
- [ ] Decir en la oferta que cada quien entra con su cuenta de Spotify y que hace falta Premium (lo pide el README de Riff).
