# Atlas — auditoría inicial de seguridad

Fecha: 17 de diciembre de 2026. Alcance: inspección estática priorizada y consulta de dependencias Rust declaradas en Cargo.lock. Estado: fase inicial completada; aptitud para instalación privilegiada pendiente de validación.

## Repositorios de referencia

| Proyecto | Identificador Git | Versión en Cargo.toml | Origen |
|---|---|---|---|
| RustyFiles | `a807d878532e3226792e5a581c3687ff081d8f6a` | 1.3.0 | https://github.com/gelenmedya/rustyfiles |
| Argus | `d1eb52f1881bd058fcfb7fe315e56465c82bba59` | 0.9.1 | https://github.com/Ray-lea/Argus |

Ambos se clonaron con historial en `Atlas`. Se comprobó el origen y el estado limpio de Git. Estas versiones corresponden al código `main` clonado, no necesariamente al ejecutable instalado. RustyFiles es MIT y Argus AGPL-3.0-or-later. Antes de distribuir Atlas, conservar los avisos de ambos y verificar las obligaciones de AGPL y las licencias transitivas.

## Hallazgos priorizados

| ID | Prioridad | Componente y evidencia | Decisión propuesta |
|---|---|---|---|
| A-01 | Alta | RustyFiles contiene `zip 8.6.0` por Velopack 1.2.161 (`Cargo.lock`, `vendor/velopack/src/bundle.rs:16,44,156`). OSV reporta avisos de escritura fuera del destino, agotamiento y discrepancias del parser. El Zip de uso directo es 9.9.0. El actualizador usa extracción propia, por lo que la explotabilidad de cada aviso está pendiente. | Subir la versión transitiva a una versión compatible corregida (al menos 9.0.5 para los avisos encontrados), comprobar la extracción y mantener el actualizador fuera del primer prototipo privilegiado. |
| A-02 | Alta | RustyFiles/Velopack verifica SHA-256 cuando el feed lo proporciona, pero admite SHA-1 como fallback (`vendor/velopack/src/manager.rs:556-580`). No se identificó en ese recorrido la firma de publicación equivalente a la de Argus. | Requerir SHA-256 y firma del publicador sobre paquete y versión al diseñar el canal de Atlas. Desactivar el canal de actualización original en Atlas. |
| A-03 | Alta | Argus ejecuta un servicio privilegiado con operaciones de terminar procesos y eliminar servicios; la autenticación acepta el SID autorizado, integridad media o superior y un token no confinado (`crates/argus-service/src/security.rs:222-286`, `protocol.rs:34,77`). Esto incluye programas ordinarios de la misma cuenta que cumplan esas condiciones. | Mantener el servicio aislado; exigir autorización por operación sensible, usar ACL de instalación, probar clientes indebidos y proteger la escritura de binarios. |
| A-04 | Alta | RustyFiles tiene un helper `rf-elevate` con pipe local, lectura de MFT, gestión USB, edición de accesos directos y borrado público. `win.rs:676-746,867-940` emplea algunas comprobaciones y confirmaciones; otros caminos requieren revisión individual. Las rutas validadas por nombre pueden cambiar antes de la operación. | Auditar las operaciones, los permisos del pipe y carreras de archivos/reparse points; validar mediante handles y usar pruebas aisladas. Mantener separados los decodificadores de archivos de las funciones elevadas. |
| A-05 | Media-alta | `heapless 0.8.0` entra por `flacenc 0.5.1` en RustyFiles. Nueve avisos OSV describen invariantes rotas, memoria y concurrencia. Ruta de conversión en `crates/rf-convert/src/audio.rs:591-636`. | Actualizar o sustituir `flacenc` después de confirmar las APIs usadas y ejecutar el conversor sin elevación. Verificar la alcanzabilidad concreta. |
| A-06 | Media | Argus configura proxies externos `gh-proxy.com`, `gh-proxy.org`, `ghfast.top` (`crates/argus-app/src/config.rs:3-5`); la firma del actualizador valida Minisign, versión y firma poscuántica según configuración (`src-gpui/src/update_signature.rs:64-109`). Actualización automática habilitada de origen. | Quitar los proxies preconfigurados en Atlas y establecer una fuente propia firmada. Conservar verificación criptográfica. |
| A-07 | Media | RustyFiles obtiene manifiestos de complementos y temas desde `main`; `addons.rs:505,606` permite HTTP y HTTPS. Se verifica SHA-256 con el manifiesto remoto. | Preferir HTTPS, dominio autorizado, catálogo versionado y firmado y módulos externos desactivados inicialmente. |
| A-08 | Media | Argus tiene dependencias sin mantenimiento y RustyFiles igual (véase tabla OSV). Los flujos CI de Argus revisados fijan acciones a SHA; algunos de RustyFiles usan etiquetas flotantes (`.github/workflows/ci.yml:14-16`). RustyFiles fija dependencias Git a revisiones concretas, pendientes de revisar. | Renovar dependencias activamente mantenidas según impacto, fijar acciones y generar SBOM de la compilación Windows y revisar código vendorizado. |
| A-09 | Riesgo arquitectónico | RustyFiles `rf-dialog` carga código dentro de aplicaciones ajenas; `rf-shellguard` afecta el shell. Argus tiene un mecanismo de sustitución del Administrador de tareas, servicio y controlador opcional. | Conservar mecanismos de recuperación y desinstalación. Evitar reemplazar el shell, instalar servicios o habilitar sensores durante las primeras pruebas. |

Estos hallazgos son vulnerabilidades conocidas de bibliotecas y áreas de riesgo que requieren investigación. No se ha demostrado malware, exfiltración o explotación del sistema en ninguna aplicación. Los avisos de dependencia no equivalen automáticamente a vulnerabilidades alcanzables en Atlas.

## Controles positivos comprobados en código

- Argus: `pipe_server.rs:42-53,261-263` usa `PIPE_REJECT_REMOTE_CLIENTS`, autenticación y límites; `security.rs:260-286` comprueba identidad, integridad, tokens y ACL. `protocol.rs:10` limita marcos a 16 KiB. Existen pruebas de autenticación y solicitudes inválidas.
- Argus: el paquete PawnIO se verifica por SHA-256 fijado y `WinVerifyTrust` (`driver/package.rs:63,152-204`); sensores y acceso IA se inicializan apagados (`settings.rs:333-335`); el protocolo de IA ofrece consultas de solo lectura (`automation/tools.rs`, prueba en línea 456).
- RustyFiles: `rf-elevate/src/win.rs:875` rechaza clientes remotos; `win.rs:403-428` verifica acceso a directorios con el token del cliente para MFT; los instaladores de complementos comprueban SHA-256. La restauración del shell debe seguir siendo una prioridad de pruebas.

## Bug de los iconos duplicados comunicado por Santiago

El código clonado contiene `crates/rf-win/src/desktop/explorer_icons.rs`, introducido por `d4757f7d` el 16 de diciembre de 2026, asunto “Explorer's icons no longer show under a see-through desktop (2782)”. Su descripción coincide con el síntoma: el escritorio transparente permite ver los iconos nativos debajo de los propios; solo los propios reciben clics. RustyFiles sigue el ajuste global de mostrar iconos. La corrección actúa sobre la ventana de iconos nativa y contempla reparación tras cierre o fallo. El commit está contenido en las etiquetas locales `v1.3.0-beta.2` y `v1.3.0`. Hay que reproducirlo en pruebas de Atlas antes de darlo por resuelto.

## Fase siguiente antes de integrar

1. Aislar los componentes privilegiados y documentar todas las operaciones del IPC, sus entradas y los permisos requeridos. Revisar cada `unsafe` de esa frontera y sus dependencias.
2. Resolver las dependencias con avisos relevantes para Windows, revisar la procedencia del controlador firmado y verificar la cadena de actualización local. Eliminar proxies/remotos originales del diseño de Atlas.
3. Revisar la DLL de diálogos, sustitución de Explorer y Task Manager, complementos, red local, indexación, parsers y rutas con symlinks/reparse points. Auditar scripts de instalación, build.rs y artefactos distribuidos.
4. Construir dos módulos de usuario con IPC limitado y un servicio opcional con operaciones concretas; la interfaz y el manejo de archivos seguirán con permisos normales. Adoptar una identidad independiente y configuración propia. Mantener respaldos, reversión y UAC para acciones privilegiadas.
5. Compilar en una VM desechable, ejecutar pruebas funcionales, fuzzing de archivo/IPC, validar ACL, manipulación de rutas, red y actualización. Solo entonces elaborar el instalador y considerar pruebas en el equipo habitual.

## Límites de esta fase

Se consultó OSV por todas las versiones crates.io en ambos lockfiles de Cargo. Incluye dependencias de plataformas distintas, desarrollo y transitivas, por lo que falta resolver el grafo específico de Windows. No cubre dependencias Git o vendorizadas, paquetes pnpm, binarios externos ni la revisión integral de todos los archivos. No se ejecutó código de los repositorios, instaladores ni drivers; tampoco se verificaron los binarios que Santiago tiene instalados. Cargo-audit y osv-scanner no estaban disponibles. La consulta OSV fue directa por API, sin instalar herramientas. La auditoría no acredita seguridad absoluta ni ausencia de código malicioso.

## Resultados de la consulta OSV

Se consultaron 1236 combinaciones únicas de nombre y versión (crates.io), todas respondieron. Hay 15 combinaciones con avisos y 34 IDs únicos, incluidos algunos avisos duplicados entre RustSec y GHSA.

| Biblioteca | Versión | Proyecto | Avisos |
|---|---|---|---|
| bincode | 1.3.3 | rustyfiles | [RUSTSEC-2025-0141](https://osv.dev/vulnerability/RUSTSEC-2025-0141) |
| chrono | 0.4.45 | argus | [RUSTSEC-2026-0543](https://osv.dev/vulnerability/RUSTSEC-2026-0543) |
| chrono | 0.4.46 | rustyfiles | [RUSTSEC-2026-0543](https://osv.dev/vulnerability/RUSTSEC-2026-0543) |
| derivative | 2.2.0 | rustyfiles | [RUSTSEC-2024-0388](https://osv.dev/vulnerability/RUSTSEC-2024-0388) |
| heapless | 0.8.0 | rustyfiles | [RUSTSEC-2026-0574](https://osv.dev/vulnerability/RUSTSEC-2026-0574), [RUSTSEC-2026-0575](https://osv.dev/vulnerability/RUSTSEC-2026-0575), [RUSTSEC-2026-0576](https://osv.dev/vulnerability/RUSTSEC-2026-0576), [RUSTSEC-2026-0577](https://osv.dev/vulnerability/RUSTSEC-2026-0577), [RUSTSEC-2026-0578](https://osv.dev/vulnerability/RUSTSEC-2026-0578), [RUSTSEC-2026-0579](https://osv.dev/vulnerability/RUSTSEC-2026-0579), [RUSTSEC-2026-0580](https://osv.dev/vulnerability/RUSTSEC-2026-0580), [RUSTSEC-2026-0581](https://osv.dev/vulnerability/RUSTSEC-2026-0581), [RUSTSEC-2026-0582](https://osv.dev/vulnerability/RUSTSEC-2026-0582) |
| instant | 0.1.13 | argus | [RUSTSEC-2024-0384](https://osv.dev/vulnerability/RUSTSEC-2024-0384) |
| paste | 1.0.15 | argus, rustyfiles | [RUSTSEC-2024-0436](https://osv.dev/vulnerability/RUSTSEC-2024-0436) |
| rustls-pemfile | 2.2.0 | argus | [RUSTSEC-2025-0134](https://osv.dev/vulnerability/RUSTSEC-2025-0134) |
| rustybuzz | 0.20.1 | rustyfiles | [RUSTSEC-2026-0206](https://osv.dev/vulnerability/RUSTSEC-2026-0206) |
| ttf-parser | 0.25.1 | argus, rustyfiles | [RUSTSEC-2026-0192](https://osv.dev/vulnerability/RUSTSEC-2026-0192) |
| yaml-rust | 0.4.5 | rustyfiles | [RUSTSEC-2024-0320](https://osv.dev/vulnerability/RUSTSEC-2024-0320) |
| zbus_names | 4.3.5 | argus, rustyfiles | [RUSTSEC-2026-0371](https://osv.dev/vulnerability/RUSTSEC-2026-0371) |
| zip | 8.6.0 | rustyfiles | [GHSA-8hxf-qr8p-62x4](https://osv.dev/vulnerability/GHSA-8hxf-qr8p-62x4), [GHSA-9hj8-73fh-9963](https://osv.dev/vulnerability/GHSA-9hj8-73fh-9963), [GHSA-hjqx-j4rw-g7xv](https://osv.dev/vulnerability/GHSA-hjqx-j4rw-g7xv), [GHSA-m665-v7pm-7grj](https://osv.dev/vulnerability/GHSA-m665-v7pm-7grj), [GHSA-q7v9-x93c-xqv3](https://osv.dev/vulnerability/GHSA-q7v9-x93c-xqv3), [RUSTSEC-2026-0367](https://osv.dev/vulnerability/RUSTSEC-2026-0367), [RUSTSEC-2026-0368](https://osv.dev/vulnerability/RUSTSEC-2026-0368), [RUSTSEC-2026-0369](https://osv.dev/vulnerability/RUSTSEC-2026-0369), [RUSTSEC-2026-0429](https://osv.dev/vulnerability/RUSTSEC-2026-0429), [RUSTSEC-2026-0545](https://osv.dev/vulnerability/RUSTSEC-2026-0545), [RUSTSEC-2026-0546](https://osv.dev/vulnerability/RUSTSEC-2026-0546), [RUSTSEC-2026-0547](https://osv.dev/vulnerability/RUSTSEC-2026-0547), [RUSTSEC-2026-0548](https://osv.dev/vulnerability/RUSTSEC-2026-0548) |
| zvariant | 5.15.1 | argus, rustyfiles | [RUSTSEC-2026-0370](https://osv.dev/vulnerability/RUSTSEC-2026-0370) |
| zvariant_derive | 5.15.1 | argus, rustyfiles | [RUSTSEC-2026-0372](https://osv.dev/vulnerability/RUSTSEC-2026-0372) |

Fuentes adicionales: [RustyFiles Security](https://github.com/gelenmedya/rustyfiles/security), [Argus](https://github.com/Ray-lea/Argus), [Privacidad de Argus](https://argustask.com/es/privacy/).
