# Atlas — auditoría profunda de privilegios y kernel

**Fecha:** 17 de diciembre de 2026. **Estado:** revisión estática priorizada concluida, correcciones y pruebas dinámicas pendientes. El objetivo es decidir qué código puede entrar en Atlas y qué debe sanearse antes de autorizar permisos elevados.

## 1. Referencias reproducibles

| Componente | Revisión auditada |
|---|---|
| RustyFiles | `a807d878532e3226792e5a581c3687ff081d8f6a` (manifest 1.3.0) |
| Argus | `d1eb52f1881bd058fcfb7fe315e56465c82bba59` (manifest 0.9.1) |
| PawnIO, código fuente del driver | `5cdf470831fdfff3f7f1d06363ca6b230f3bf35a`, etiqueta 2.2.0 |
| PawnIO.Modules | 0.2.12, fuente declarada `40a95f0c812b09f78e05b2d5aa4614cbcef67b0a` |

Los archivos referenciados en este informe están bajo cada repositorio. Las líneas corresponden a las revisiones anteriores. El driver upstream se obtuvo para inspección, en el espacio temporal de trabajo, sin inicializar sus submódulos. Los resultados de comparación y firma están adjuntos en JSON.

## 2. Arquitectura y superficies de confianza

### Argus

- Aplicación de usuario. Puede ejecutarse con permisos normales o solicitar una ejecución elevada. Con el modo elevado, activa `SeDebugPrivilege` (`src-gpui/src/lib.rs:292`). La opción de administrador configura una tarea de Windows y sus copias protegidas (`crates/argus-service/src/admin/mod.rs`, `admin/task.rs`).
- Servicio opcional de Windows, arranque automático, identidad LocalSystem (`install/scm.rs:443-469`). Al arrancar, valida directorios protegidos, lee el SID autorizado, activa `SeDebugPrivilege` y escucha un pipe local (`server.rs:80-103`). La interfaz ordinaria no requiere elevación para consultar el rendimiento común.
- IPC con instrucciones tipadas, sin operación genérica de ejecutar una orden del sistema o proporcionar binarios de kernel. `protocol.rs:15-93` declara todas las operaciones: ping, restaurar Task Manager, red, sensores, memoria, disco, información de bloqueos de archivos, reglas de procesos, terminación, prioridades, afinidad, suspensión, control y eliminación de servicios, cambios de inicio y cierre de conexión TCP. El servicio aplica las operaciones con sus propios permisos después de autenticar al cliente.
- PawnIO es un driver externo, opcional, usado para sensores de hardware. La interfaz entrega snapshots, no nombres de funciones ni direcciones de hardware arbitrarias. La instalación del driver se gestiona por otra entrada que solicita UAC.
- El reemplazo de Task Manager modifica `Image File Execution Options` de `taskmgr.exe` en el registro. Tiene recuperación dedicada y compara el comando de depuración antes de restaurarlo (`taskmgr/registry.rs:25-27,297-359`). Es una función persistente sensible y requiere pruebas de recuperación.

### RustyFiles

- Aplicación normal con un auxiliar elevado pequeño, `crates/rf-elevate`. Usa Windows, Rayon y el parser de MFT compilado mediante referencia a `rf-win/src/mft.rs`; no incorpora bibliotecas de imágenes ni archivos comprimidos en ese auxiliar (`rf-elevate/Cargo.toml`).
- La activación del auxiliar solicita UAC, copia un ejecutable a `Program Files`, crea una tarea con `HighestAvailable`, usuario interactivo, inicio bajo demanda y límite de una hora (`rf-elevate/src/lib.rs:93-142`; `win.rs:146-175`). En una cuenta ordinaria sin derechos administrativos, la tarea mantiene los derechos disponibles.
- Pipe local con lista cerrada de operaciones: versión, lectura MFT, edición de `.lnk` compartidos, borrado de elementos del escritorio público, deshabilitación y reactivación USB (`rf-elevate/src/lib.rs:171-192`). Además existen rutas de elevación puntual para red y borrado, verbos del shell y cambios de sistema. La búsqueda dirigida en `crates` no mostró un cargador de driver de kernel propio ni operaciones `NtLoadDriver`/`SERVICE_KERNEL_DRIVER`; sí hay `DeviceIoControl` contra interfaces nativas existentes, algo habitual en acceso a almacenamiento y brillo. La búsqueda por nombres de API no prueba ausencia universal de código equivalente.
- Funciones de integración no elevadas: sustitución de shell mediante `HKCU\...\Winlogon\Shell`, y diálogos Open/Save mediante registro COM per-user `InprocServer32` (`rf-win/src/shell_switch.rs:58-67`, `dialog_reg.rs:25-42`). Hay hooks de teclado de bajo nivel para Quick Look, cambio de ventana y atajos del shell. Se inspeccionaron sus rutas de eventos; la captura se utiliza para acciones de la interfaz. No se identificó en esas rutas código que almacene o envíe las teclas; falta prueba dinámica de privacidad.

## 3. Hallazgos técnicos

Las prioridades describen riesgo para incorporar el componente en Atlas, no puntuaciones CVSS ni exploits demostrados. La confirmación estática acredita una propiedad concreta del código. La prueba dinámica debe determinar su alcance en Windows.

| ID | Prioridad | Estado | Hallazgo y corrección propuesta |
|---|---|---|---|
| P-01 | Alta | Confirmado en código, abuso no ensayado | **Argus: autoridad demasiado amplia por cliente.** `security.rs:222-286` autentica SID, token no confinado e integridad media o superior; `pipe_server.rs:261-283` despacha la operación. `operations.rs:126-183` permite terminar/suspender procesos, controlar o eliminar servicios y cerrar conexiones bajo LocalSystem, sin autorización específica adicional en el servidor. `protocol.rs:243-301` protege PID, tiempo de creación y servicio propio, pero no vincula una mutación sensible a una intención del usuario. Crear una política en el servidor por clase de operación; mantener consultas automáticas y exigir autorización de cada modificación delicada por un canal de confianza. |
| P-02 | Alta | Confirmado en código | **Argus: SeDebugPrivilege activo durante toda la vida del servicio.** `server.rs:92` lo habilita antes del bucle IPC. `privilege.rs:79-110` comprueba correctamente si Windows lo asignó. La capacidad de gestionar procesos es legítima; el problema es el ámbito permanente. Aplicar activación limitada a operaciones y procesos que la necesiten, reducir el contexto del servicio y proteger procesos de seguridad. Si se requieren privilegios para investigación de bloqueos, usar un worker aislado con un token de mínimos derechos. |
| P-03 | Alta | Confirmado en código, abuso no ensayado | **RustyFiles: permisos excesivos del pipe.** `rf-elevate/src/lib.rs:145-147` da `GENERIC_ALL` al SID del usuario y a SYSTEM; el cliente pide lectura/escritura genérica (`win.rs:993-1004`). Microsoft advierte que el acceso genérico de escritura a un pipe incluye permisos para crear instancias. La primera instancia y el límite de una, `win.rs:871-881`, y la verificación de ruta de servidor `win.rs:1019-1028` reducen amenazas, pero no equivalen a una ACL de acceso mínimo. Adoptar permisos individuales como Argus, revisar propietario y usar SID de sesión cuando convenga. |
| P-04 | Alta | Confirmado en código | **RustyFiles: el servidor no verifica la identidad del cliente en todas las operaciones.** `win.rs:908-939` despacha según el contenido de la línea. La suplantación del cliente ocurre para MFT (`win.rs:328-341,428`), no para todas las acciones. El mismo SID puede abrir el pipe y disparar USB sin confirmación propia del helper. Autenticar cada conexión con SID, integridad, restricciones y contexto de sesión, y permitir solo el subconjunto autorizado. |
| P-05 | Alta | Riesgo por confirmar en VM | **RustyFiles: instalación de auxiliar menos robusta que Argus.** `win.rs:82-89` utiliza variables de entorno para determinar Program Files y `win.rs:146-175` crea/copía/reemplaza por rutas, sin el recorrido de ACL, reparse points, propietario y fijación de handles que usa Argus. No se ha demostrado que un usuario ordinario pueda controlar el destino efectivo del proceso elevado. Usar Known Folder API, directorios y archivos nuevos con ACL protegida, anclar los directorios mediante handles, rechazar reparse points y reemplazar de forma transaccional. |
| P-06 | Alta | Riesgo por confirmar en VM | **RustyFiles: escrituras y borrados elevados tras validar una ruta.** `win.rs:676-746` comprueba padre canónico y metadatos; luego usa rutas otra vez para borrar o editar. `rf-win/src/desktop/shared_delete.rs:103-141` también utiliza ruta tras UAC. Existe una ventana entre la comprobación y la acción ante cambios del árbol o enlaces. La explotación exige rutas que otro proceso pueda modificar, aún sin demostrar. Revalidar identidad de objeto por handle, bloquear sustitución, comprobar reparse points y mantener el límite del escritorio público. |
| P-07 | Media-alta | Confirmado en código | **RustyFiles: USB reactivable por un ID genérico.** `lib.rs:198-203` valida formato, `win.rs:817-863` comprueba el prefijo USB y aplica la acción. La deshabilitación deriva del disco; la reactivación acepta cualquier identificador USB sintácticamente válido sin acreditar que es un nodo previamente deshabilitado por el propio auxiliar. Mantener una autorización de operación temporal, asociada al dispositivo y al usuario, y confirmar cambios físicos fuera del flujo ordinario. |
| P-08 | Media | Confirmado en código | **RustyFiles: disponibilidad del helper.** `win.rs:235-250,870-912` usa una sola conexión síncrona y la lectura espera hasta completar línea o desconexión; el límite de tamaño no es un timeout de lectura. Hay watchdog de inactividad y límite de tarea. Introducir plazos de I/O, longitud estricta, número limitado de clientes y cancelación de cada operación. |
| P-09 | Media-alta | Confirmado en código, exposición concreta por validar | **RustyFiles: SeBackupPrivilege habilitado para explorar MFT.** `win.rs:347-415` activa el privilegio en el token del proceso y no restaura el estado previo. Filtra directorios con `AccessCheck` y ancestría (`lib.rs:376-447`), lo cual es positivo y corrige un problema de privacidad documentado internamente. El resultado todavía depende de ACL que pueden cambiar durante el escaneo. Restringir privilegio al bloque imprescindible, proteger los datos intermedios y probar perfiles y ACL cambiantes; mantener parser NTFS aislado. |
| P-10 | Media | Confirmado en código | **RustyFiles: manejo del fin de suplantación.** `win.rs:328-341` descarta el resultado de `RevertToSelf()`. Argus aborta si esa operación falla (`security.rs:273-277`). Si Windows no revierte, la identidad efectiva del hilo queda incierta. Adoptar limpieza RAII o abortar de manera controlada en caso de error. |
| P-11 | Alta | Hallazgo de diseño, verificación de hardware pendiente | **Argus/PawnIO: superficie de hardware y driver más amplia que la telemetría de Atlas.** El driver oficial tiene carga de módulos firmados e IOCTL de ejecución/exportación, y sus nativas permiten operación de hardware incluyendo mapas de memoria y escritura de registros (`PawnIO/src/natives_impl_windows.cpp:132,455`; `vm.cpp:761-829`). Argus incorpora módulos fijos y ninguna operación IPC expone llamadas crudas; sin embargo, los módulos y el driver siguen siendo código kernel de terceros. Mantener dispositivo limitado a administradores/SYSTEM, exigir edición restringida firmada, lista explícita de módulos y operaciones y comprobar integridad en hardware real. Prohibir el modo developers/unrestricted, que el código upstream habilita solo mediante compilación opcional (`CMakeLists.txt:55`, `vm.cpp:790-793`). |
| P-12 | Media-alta | Confirmado en código | **Argus: telemetría de hardware no es literalmente solo lectura.** `sensors/cpu/board.rs:22-140` usa escrituras a selectores de Super I/O y configuración temporal de chips; implementa restauración y locks. `cpu/smu.rs:84,112` solicita transferencia de tablas térmicas; SMBus se restringe a combinaciones concretas de lectura en `memory/thermal.rs:21-30`. Mantener inicialmente métricas CPU/memoria sencillas; separar ventiladores y bus de hardware como módulos explícitos con listas de operaciones y pruebas de restauración. No se observó llamada desde el código Argus a ajuste de PWM o `ioctl_write_msr`; falta prueba sobre placas compatibles. |
| P-13 | Media-alta | Confirmado en código | **Argus: volcados de memoria.** `crates/argus-core/src/dump.rs:237-287` genera archivos DMP completos en la carpeta temporal con los permisos del proceso; rechaza el nombre `lsass.exe`, PID 0/4 y comprueba espacio. No aparece como operación del pipe privilegiado en `protocol.rs` y las herramientas MCP son de lectura. Aun así, la interfaz elevada puede crear volcados de otras aplicaciones, que pueden contener datos privados. Excluir o mantener como módulo manual independiente, escribir en carpeta privada con ACL explícita y aplicar autorización por acción. |
| P-14 | Media | Confirmado en código | **Persistencia y recuperación.** Argus reemplaza Task Manager mediante IFEO; RustyFiles puede registrar shell/componente COM de terceros. Mantener estos modos desactivados en los primeros builds, restaurar solo registros cuya identidad exacta corresponda a Atlas, proteger integridad del ejecutable referenciado y conservar recuperación independiente del propio programa. |

## 4. Controles de seguridad observados que merece la pena conservar

- Argus: el pipe rechaza conexiones remotas, valida SID y niveles de integridad y tokens de AppContainer/restringidos; limita entrada a 16 KiB, salida a 1 MiB, operaciones tipadas y campos desconocidos rechazados; comprueba la versión del protocolo y los tiempos de creación de los procesos para evitar PID reutilizados. `actions.rs:127-212` rechaza procesos críticos para finalización por el servicio y verifica el mismo handle antes de ejecutar.
- Argus: instalación protegida por owner y ACL (`security.rs:539-674`), Known Folder API (`layout.rs:46`), rechazo de reparse points y uso de handles; copia y escritura sincronizadas (`install/tx.rs:84-103`); protección del servicio propio. El escaneo de archivos bloqueados limita entradas a rutas locales y utiliza `OBJ_DONT_REPARSE` para evitar una conexión SMB inducida a través de junctions (`argus-core/src/handles.rs:233-268`); worker con gate y plazo (`argus-service/src/handles.rs:57-100`).
- RustyFiles: helper separado, sin bibliotecas multimedia, pipe que rechaza remotos y comprueba ruta del ejecutable servidor, tarea con permisos de lectura/ejecución para el usuario. El helper solicita confirmación propia previa a borrar elementos públicos o cambiar destinos/argumentos de accesos directos compartidos (`win.rs:528-569,676-702`). Impide habilitar la bandera RunAs de un enlace si antes estaba apagada. Filtra metadatos de MFT con los permisos reales del cliente y descarta los directorios sin descriptor.
- PawnIO fuente 2.2.0: archivo INF con `PnpLockdown=1` y DACL para SYSTEM y administradores (`PawnIO/PawnIO.inf.in:12,39`), `FILE_DEVICE_SECURE_OPEN` y `DO_BUFFERED_IO` (`driver.cpp:109-135`), tres IOCTL declarados y módulo vinculado al handle del archivo (`driver.cpp:230-277`). El driver calcula SHA-256 y verifica la firma con una clave pública de proveedor (`vm.cpp:761-793`, `signature.cpp:150`). El código ejecuta únicamente funciones públicas con prefijo previsto y valida longitud y terminación (`vm.cpp:893-930`), con mutex de acceso al intérprete. Los IOCTL se declaran `FILE_ANY_ACCESS`; por ello la ACL real del dispositivo y el aislamiento del handle son parte esencial de la frontera de confianza. No se ha verificado equivalencia binaria del driver firmado con ese commit.

## 5. Verificación independiente de PawnIO

Se contrastaron los datos que Argus incluye con los releases de `namazso/PawnIO.Modules` y `namazso/PawnIO.Setup`. Se descargaron únicamente para comprobar bytes y firmas, sin ejecutar archivos.

| Elemento | Resultado |
|---|---|
| Nueve módulos binarios `*.bin` incluidos por Argus | 9/9 coinciden exactamente con los archivos del ZIP oficial 0.2.12 y con sus hashes locales declarados |
| Fuente vendorizada `source-0.2.12.tar.gz` | Hash local coincide con el manifiesto; los 44 archivos ordinarios del tar coinciden por hash con el archivo de fuente oficial, sin diferencias |
| Instalador oficial 2.2.0 | 3.410.960 bytes, SHA-256 `1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032`, coincide |
| Instalador oficial 2.0.1 (migración) | 5.254.344 bytes, SHA-256 `3a34b5df231f10f252c4b50d3c777534b2a2cec5e1df9466ab2dca401c068c44`, coincide |
| Authenticode de instalador oficial 2.2.0 | Estado `Valid` en Windows, firmante `CN=namazso.eu`, thumbprint `F380DCC9F706E2756A5047B832FFE719E1BC35F5` |

Argus descarga el instalador desde HTTPS, limita hosts de redirección, longitud y timeout, compara SHA-256 completo, valida Authenticode con revocación de cadena y conserva el handle de lectura durante la ejecución (`driver/package.rs:71-210`, `driver/mod.rs:386-430`). Emplea argumentos de instalación normales `-install -silent`, sin activar el modo de desarrolladores (`driver/mod.rs:79-80`). El instalador legado está previsto para migración; no se verificó su Authenticode independientemente. El origen de los módulos se ha comprobado, pero los módulos no se han reconstruido ni su semántica exhaustiva auditado función por función. La firma de un instalador tampoco certifica la ausencia de vulnerabilidades del controlador. No se ha inspeccionado ni sustituido un driver instalado localmente.

## 6. Prioridades de saneamiento de Atlas

### Antes de habilitar permisos elevados

1. Diseñar un servicio Atlas con capacidades limitadas por operación. Las consultas ordinarias podrán ejecutarse sin elevación. Autenticación local con derechos de pipe mínimos, contexto de sesión y autorización explícita de operaciones de alto impacto. Evitar comandos genéricos, consola privilegiada o exposición de IOCTL arbitrarios.
2. Corregir P-01 a P-06, P-09 y P-10. Unificar el modelo de instalación siguiendo el patrón protegido de Argus y conservar confirmaciones de RustyFiles. Mantener separada la GUI/archivos de los componentes administrativos. Desactivar el helper persistente y el modo permanente de administrador durante desarrollo.
3. Resolver los avisos identificados en la auditoría inicial (actualizador ZIP, `heapless`, hash/firma de actualización, componentes sin mantenimiento; consultar informe anterior). No reutilizar sin saneamiento los canales de actualización originales ni complementos remotos con código ejecutable.
4. Definir configuración segura para PawnIO. Edición restringida y firmada, lista fija de módulos, driver compartido solo si su identidad y ACL efectivas son aceptables, nunca desactivar integridad de memoria, Secure Boot, bloqueo de drivers o firma. P-11 y P-12 son puertas separadas respecto al servicio administrativo. La telemetría estándar funcionará aun si los sensores de kernel están desactivados.
5. Excluir de builds preliminares la sustitución de Explorer/Task Manager, componentes de diálogos y volcados de memoria. Reincorporar cada función con pruebas y una identidad independiente, sin tocar las instalaciones actuales.

### Pruebas concretas pendientes en VM desechable

| Prueba | Resultado esperado |
|---|---|
| Cliente de otra cuenta, integridad baja, AppContainer y sesión distinta | Acceso rechazado de acuerdo con la política de IPC |
| Cliente ordinario ya autorizado intenta acciones destructivas sin confirmación | Operación rechazada y registrada localmente, sin llevarla a cabo |
| Pipe con propiedades anómalas, timeout, mensajes grandes y protocolo desconocido | Rechazo seguro; otras conexiones siguen disponibles |
| Reparse points, junctions, rutas modificadas entre validación y uso, destino de instalación writable | Sin escritura o borrado fuera del objeto autorizado; instalación aborta limpiamente |
| MFT con ACL denegada, herencia cambiante y volumen corrupto | Sin metadatos protegidos, sin bloqueo permanente, sin fallo del proceso privilegiado |
| Driver: módulo alterado o fuente no aprobada | Rechazo; sin cambios a las protecciones de Windows |
| Driver oficial con ACL permisiva o identidad inesperada | Funciones del kernel desactivadas y diagnóstico explícito |
| Sensor bloqueado, timeout, error en restauración de Super I/O | Servicio sigue accesible y función de hardware se detiene o degrada |
| Reversión de shell/Task Manager y actualizaciones fallidas | El entorno nativo se recupera, los procesos instalados siguen seguros |

## 7. Alcance y límites

Esta entrega cubre la frontera privilegiada y los puntos de acceso al kernel, inspecciona los protocolos y los caminos principales hasta operaciones del sistema, revisa controles de instalación, el diseño del driver y comprueba procedencia de sus componentes. También identifica riesgos de shell, diálogos y hooks que interesan a la futura fusión. No constituye una revisión línea por línea de todo RustyFiles, Argus, el kernel de Windows ni las dependencias. No se ejecutaron aplicaciones, drivers, instaladores, pruebas ofensivas, lecturas físicas, ni cambios en configuración del sistema. Las pruebas de alcance, el análisis de todos los módulos PawnIO y sus subdependencias, reproducibilidad binaria, revisión de toda la red y el resto de código `unsafe` quedan pendientes. No se acredita ausencia de malware o vulnerabilidades. El código original de ambos repositorios quedó sin modificaciones.

## 8. Documentación externa utilizada

- [Microsoft: seguridad y permisos de named pipes](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)
- [Microsoft: Mandatory Integrity Control](https://learn.microsoft.com/en-us/windows/win32/secauthz/mandatory-integrity-control)
- [Microsoft: lista de verificación de seguridad de controladores](https://learn.microsoft.com/en-us/windows-hardware/drivers/driversecurity/driver-security-checklist)
- [Microsoft: lista de drivers vulnerables](https://learn.microsoft.com/en-us/windows/security/operating-system-security/driver-security/malicious-and-vulnerable-driver-blocklists)
- [PawnIO: código fuente 2.2.0](https://github.com/namazso/PawnIO/tree/2.2.0)
- [PawnIO.Setup 2.2.0](https://github.com/namazso/PawnIO.Setup/releases/tag/2.2.0)
- [PawnIO.Modules 0.2.12](https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.12)
