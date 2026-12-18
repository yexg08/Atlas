# Atlas — integración modular

## Arquitectura

El programa `atlas.exe` es el centro de acceso y muestra mediciones reales de CPU y memoria mediante `argus-core`. Esta biblioteca de Argus también se enlaza desde el workspace de RustyFiles, sin abrir la interfaz de Argus para obtener los datos. El muestreo se realiza en segundo plano mediante una cola acotada.

Los módulos completos siguen ejecutándose en procesos propios. Argus utiliza GPUI Kit 0.12 y RustyFiles utiliza GPUI Kit 1.0 con otro fork de GPUI. Mantener ambos hosts evita sustituir sus operaciones, motores gráficos y mecanismos de ventana en una sola intervención. El centro, el explorador y el administrador de sistema comparten navegación, rutas de lanzamiento permitidas y un proceso de distribución. Las interfaces completas de los módulos mantienen su estructura original.

El crate `atlas-runtime` centraliza las rutas de lanzamiento y los identificadores de los componentes administrativos. Solo se lanzan ejecutables de nombre fijo junto a Atlas, se rechazan puntos de reanálisis y la ejecución desde un token elevado. Los destinos de configuración de archivos, Dock y sistema utilizan argumentos predefinidos. No incorpora un nuevo canal capaz de ejecutar comandos arbitrarios.

## Privilegios

El servicio de sistema se registra bajo `AtlasSystemPrivileged` (o `AtlasSystemPrivilegedDev` en desarrollo), con su propio pipe y directorio protegido. El auxiliar de archivos tiene una tarea y un pipe específicos de Atlas y se instala en `atlas-files-helper`. Las solicitudes privilegiadas conservan las validaciones, ACL y confirmaciones de la auditoría anterior. Se mantienen separados los dos componentes administrativos para impedir que los permisos de archivos amplíen el acceso al kernel o viceversa. Las operaciones de control de servicio rechazan también los nombres protegidos de Argus original.

El centro se ejecuta con permisos normales y ofrece acceso a las opciones correspondientes de cada módulo. Se conserva el controlador PawnIO original dentro de su límite de operaciones auditado. La asignación de permisos reales, la coexistencia con programas originales y el comportamiento bajo diferentes cuentas requieren pruebas en una VM.

## Dock e iconos

El código anterior ocultaba Explorer únicamente cuando detectaba un fondo animado activo. Esto dejaba dos capas de iconos si la cobertura permitía ver Explorer en otro estado. Atlas verifica que todas las pantallas tengan una cobertura visible, oculta únicamente la lista de iconos del proceso shell y verifica periódicamente si Explorer volvió a mostrarla. La búsqueda también contempla ventanas `WorkerW` del propio shell. Al desactivar el escritorio, se restaura la lista original; si el archivo de recuperación no se puede escribir, no se ocultan los iconos. El ajuste de Windows «Mostrar iconos del escritorio» se conserva.

## Distribución

`build.ps1` comprueba las cuatro partes y puede compilar y reunir los binarios, licencias y un manifiesto SHA-256 en una carpeta nueva. El script no instala, eleva ni activa componentes. En el paquete integrado, las actualizaciones originales quedan deshabilitadas para evitar sustituir los ejecutables por las distribuciones anteriores. El verificador firmado de Atlas permanece disponible. Aún se necesitan una clave de publicación propia y el instalador definitivo antes de publicar actualizaciones de producción.

Los módulos se abren desde el centro; el explorador recibe un perfil específico de Atlas y el gestor de sistema usa el identificador `dev.atlas.system`. Windows permite que otros mecanismos de integración del sistema compartan registros y recursos entre instalaciones. La prueba de coexistencia con RustyFiles o Argus instalados y las funciones de shell predeterminado, inicio automático y sustitución de Task Manager se reservan al laboratorio.

## Validación automatizada

| Comprobación | Resultado |
|---|---|
| Compilación de comprobación de Argus y su servicio | Aprobada |
| Compilación de comprobación de Atlas, RustyFiles y sus auxiliares | Aprobada |
| Rutas fijas y argumentos de integración de `atlas-runtime` | 2 pruebas aprobadas |
| Protocolo de servicio de Argus | 10 pruebas aprobadas |
| Auxiliar de archivos de Atlas | 39 pruebas aprobadas |
| Cobertura de escritorio, recuperación e iconos de Explorer | 3 pruebas aprobadas |
| Verificador de actualizaciones firmado | 2 pruebas aprobadas |
| Compilación de ejecutables de desarrollo de Argus, RustyFiles, Atlas, auxiliares y actualizador | Aprobada |
| Empaquetado de desarrollo mediante `build.ps1`, con verificación de cada tamaño y SHA-256 | 14 archivos comprobados |
| Apertura y cierre de la ventana nativa Atlas con permisos normales | Aprobada; la ventana arrancó y se mantuvo activa durante la inicialización del muestreo |

Las pruebas de iconos comprueban las reglas de cobertura y recuperación con datos de prueba. La reproducción visual con el Dock, fondos animados, varios monitores y reinicio de Explorer requiere el laboratorio. No se ha modificado el escritorio real ni se han activado servicios, tareas elevadas o drivers en el equipo de trabajo.

El paquete de desarrollo se ha generado localmente. Las advertencias de código sin uso y de APIs obsoletas de la compilación de RustyFiles no impidieron completar el build. La prueba de arranque se limitó al centro de Atlas y no cubrió las operaciones de sus módulos. El instalador firmado de producción y la validación de las interfaces completas, el acceso administrativo, MFT, USB, PawnIO y el Dock continúan pendientes de una sesión aislada de Windows con la configuración correspondiente.
