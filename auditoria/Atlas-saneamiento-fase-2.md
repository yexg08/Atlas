# Atlas — saneamiento de seguridad, fase 2

## Argus

- Se exige una confirmación individual a través de la sesión interactiva de Windows para las operaciones administrativas sensibles solicitadas al servicio. Se rechazan las solicitudes que caducan, las rechazadas por el usuario y las procedentes de una sesión sin escritorio interactivo.
- Las reglas automáticas de prioridad y eficiencia conservan su funcionamiento sin interrupciones para procesos de la misma cuenta con nivel de integridad medio o inferior. Las intervenciones sobre procesos con más privilegios requieren confirmación.
- Se incrementó la versión del protocolo del servicio a 15 para impedir que clientes antiguos utilicen el contrato anterior. Se vuelve a verificar la identidad del cliente antes de ejecutar la operación confirmada.

## RustyFiles

- Los borrados privilegiados del escritorio público conservan abiertos los objetos que se pretende borrar y emplean sus handles. Se evita atravesar puntos de reanálisis durante el borrado recursivo.
- La edición de accesos directos comunes comprueba la ruta real, evita puntos de reanálisis y enlaces duros, y conserva el mismo archivo abierto durante la lectura, modificación y escritura. Se mantiene la confirmación de cambios de destino y se intenta restaurar el contenido original si falla la escritura.
- Se incorporó el código publicado de flacenc 0.5.1 con su licencia y una actualización local de heapless a 0.9.4 para conservar el encoder FLAC sin la dependencia vulnerable.

## Actualización de Atlas

- Se creó una biblioteca y una herramienta de publicación independientes que verifican firmas Ed25519 de los manifiestos, SHA-256, longitud, plataforma, nombre de paquete y versión. Las claves de prueba son exclusivamente de pruebas.
- La clave pública de producción, la URL y el instalador definitivo se integrarán cuando se construya el producto Atlas. La clave privada deberá permanecer fuera del repositorio y del directorio sincronizado con OneDrive.

## Dependencias

El segundo análisis OSV cubrió 1.232 versiones únicas de dependencias de ambos proyectos. Las coincidencias de los avisos relacionados con zip y heapless de la revisión inicial desaparecieron. Quedan 13 coincidencias de mantenimiento abandonado que conviene revisar durante la integración. Este análisis se limita a las dependencias y avisos registrados en OSV.

## Pruebas confirmadas

- Argus: las comprobaciones del núcleo y del servicio y la prueba de autorización individual se completaron correctamente.
- Argus: `cargo check --locked -p argus --bin argus` terminó con código 0, incluyendo la interfaz completa.
- RustyFiles: 39 de 39 pruebas del auxiliar elevado aprobadas, incluyendo los nuevos casos de borrado por handle y guardado de accesos directos. La prueba de enlaces duros requirió un entorno con permisos normales de usuario, porque el entorno aislado de Codex impedía crear el enlace de prueba.
- RustyFiles: `cargo check --locked -p rf-app` terminó con código 0. Se registraron advertencias de compilación sobre APIs obsoletas y código sin uso.
- RustyFiles: `cargo test --locked -p rf-convert --lib flac_is_lossless_and_readable` aprobó la prueba de conversión FLAC sin pérdida y posterior lectura con el encoder modificado.
- Atlas Update: 2 de 2 pruebas de firma, integridad y rechazo de paquetes o versiones inválidos aprobadas.
- La comprobación `git diff --check` de ambos repositorios terminó sin errores.

## Validación pendiente en una máquina virtual

- Arranque, actualización y desinstalación del servicio Argus, incluidos escenarios con cuentas estándar y administrativas, denegación, caducidad y desconexión durante una confirmación.
- Efectividad de las confirmaciones administrativas frente a clientes de la misma cuenta, y resistencia de las ventanas a intentos de interacción de procesos sin privilegios. El diálogo WTS necesita validación real porque no es el escritorio seguro de UAC.
- Pruebas de PawnIO con hardware compatible, comprobaciones del driver y de la política de dispositivos, sensores y recuperación tras un error.
- Instalación y actualización del auxiliar elevado de RustyFiles, manipulación adversarial de rutas, accesos directos, puntos de reanálisis, MFT y operaciones USB.
- Pruebas funcionales de ambas interfaces, incluyendo las operaciones administrativas, el escritorio y el problema de iconos duplicados al activar el Dock.
- Instalación y recuperación de una actualización de Atlas auténticamente firmada cuando esté preparado el instalador integrado.

Las comprobaciones de laboratorio se aplazan por decisión de Santiago. No se han instalado servicios o drivers de las copias modificadas ni se han ejecutado las aplicaciones privilegiadas en el equipo principal. La revisión y el escaneo de dependencias reducen riesgos conocidos, pero todavía falta validar el comportamiento real bajo privilegios antes de utilizar Atlas con acceso administrativo.
