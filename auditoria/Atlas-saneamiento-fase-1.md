# Atlas — saneamiento de seguridad, fase 1

## Cambios aplicados en Argus

- El servicio autentica el token primario de proceso y el token recibido por el pipe, comprueba ambos contra el SID autorizado y rechaza conexiones cuya identidad no puede verificar. Referencias: `crates/argus-service/src/security.rs`, `pipe_server.rs`.
- SeDebugPrivilege se activa en el hilo únicamente durante operaciones de procesos y se revierte al terminar. Se conserva el worker específico de diagnóstico de archivos. Referencias: `security.rs`, `operations.rs`, `server.rs`.
- El envoltorio de PawnIO exige un nombre de función permitido y tamaños específicos de entrada/salida. Mantiene las operaciones de telemetría y las escrituras temporales de configuración requeridas por sensores. Referencia: `sensors/cpu.rs`.
- En instalaciones con configuración nueva, las comprobaciones automáticas se desactivan y la ruta de actualización predeterminada es GitHub directo. Los usuarios podrán activar de nuevo las comprobaciones y elegir la ruta automática o un proxy. La preferencia explícita de una configuración existente se conserva. Referencia: `crates/argus-app/src/settings.rs`.

## Cambios aplicados en RustyFiles

- El auxiliar elevado v8 utiliza una ACL de acceso mínimo para el pipe, verifica el SID y el nivel de integridad del token de la petición y del proceso, y rechaza tokens restringidos o AppContainer. La nueva sintaxis de protocolo impide enviar operaciones administrativas antiguas al auxiliar vulnerable y mantiene la consulta de versión para detectar actualizaciones.
- Las solicitudes del cliente disponen de un plazo de lectura de diez segundos y un límite estricto de tamaño. SeBackupPrivilege se limita al hilo mientras se consultan descriptores de acceso de MFT y se revierte antes de enviar resultados.
- La instalación usa la API de carpetas conocidas para Program Files, verifica propietario, ACL y reparse points en la ruta protegida, crea nuevos binarios con permisos restringidos, y prepara la copia antes de reemplazar la anterior, con intento de restauración ante errores.
- Las operaciones USB solicitan confirmación en la ventana del auxiliar y revalidan el identificador del dispositivo antes de operar. Se conservan ambas funciones de activar y desactivar.
- El actualizador Velopack usa `zip 9.9.0`. Se eliminó `zip 8.6.0` del lockfile y se exige SHA-256 en las descargas. La extracción valida el confinamiento de rutas, los nombres reservados de Windows y los destinos de enlaces. Se desactiva por defecto la descarga automática de futuras versiones para las configuraciones nuevas.

## Verificación

| Área | Resultado |
|---|---|
| Argus, `cargo check -p argus-service -p argus-app` | Correcto |
| Argus, pruebas de autenticación, reversión del privilegio, IPC, operaciones permitidas de PawnIO y configuración | 6 pruebas distintas aprobadas. La prueba de token primario se ejecutó fuera del sandbox de Codex con un token de usuario normal, sin UAC. |
| RustyFiles, `cargo check -p rf-elevate --all-targets` | Correcto |
| RustyFiles, `cargo test -p rf-elevate --lib` | 37 pruebas aprobadas |
| Velopack, `cargo check -p velopack` | Correcto |
| Velopack, pruebas filtradas de paquetes en una copia temporal idéntica del código fuente | 7 pruebas aprobadas, incluidas las tres de SHA-256 y confinamiento de rutas y enlaces |
| Formato de Argus y `git diff --check` de ambos | Correcto |

Las pruebas de Velopack se efectuaron desde una copia temporal porque el paquete vendorizado está excluido del workspace principal de Cargo y no puede ejecutar sus dev-dependencies desde ese workspace.

## Pendientes para considerar la instalación privilegiada

- Argus todavía permite que programas de la misma cuenta autorizada invoquen las operaciones del servicio. Falta autorización individual de las mutaciones sensibles y una política de capacidades que conserve el funcionamiento del gestor de tareas.
- La identidad de rutas de accesos directos y borrados del escritorio público necesita una revisión adicional por handles y pruebas contra sustitución concurrente de objetos. La validación de instalación requiere probar actualización de auxiliares antiguos y recuperación de fallos en una VM.
- Las firmas del publicador de Atlas y su canal de actualización independiente siguen pendientes. SHA-256 comprueba la integridad con respecto al feed; la autenticidad del publicador requiere una firma independiente. Flacenc 0.5.1 sigue dependiendo de heapless 0.8.0; es la versión más reciente publicada al consultar el registro. Se requiere actualizar o sustituir el encoder sin perder conversión FLAC.
- Faltan compilación completa de las interfaces, pruebas administrativas reales, pruebas con USB, MFT y hardware PawnIO, y verificación de las rutas de recuperación de Windows en una máquina virtual. No se ha ejecutado ni instalado el servicio, auxiliar, aplicación o driver en el sistema habitual.

El trabajo está aplicado en las copias de código fuente locales. Las operaciones existentes de administración, monitorización, indexación, archivos, USB y actualización manual siguen presentes. No se han generado commits ni se han publicado cambios.
