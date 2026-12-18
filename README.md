# Atlas

Proyecto de integración y revisión de seguridad de Argus y RustyFiles para Windows.

## Código de origen

- [Argus](https://github.com/Ray-lea/Argus), revisión `d1eb52f1`, AGPL-3.0-or-later.
- [RustyFiles](https://github.com/gelenmedya/rustyfiles), revisión `a807d878`, MIT.

Se conservan los avisos, licencias y atribuciones de ambos proyectos en sus carpetas. La carpeta `updater` contiene el componente de actualización firmado de Atlas.

El código de integración de Atlas se distribuye bajo AGPL-3.0-or-later. Véase `LICENSE` y las licencias originales de cada componente.

## Compilación e integración

En Windows, desde la raíz:

```powershell
.\build.ps1 -Action check
.\build.ps1 -Action build -Release
```

El segundo comando reúne el centro de Atlas (`atlas.exe`), el explorador, el módulo de sistema y los auxiliares en una carpeta nueva de `dist/`. El centro permite acceder a los dos módulos y el Dock puede abrir el gestor de procesos de Atlas. Las interfaces nativas continúan en sus propios procesos para conservar sus funciones y la compatibilidad con las versiones distintas de GPUI. El servicio de sistema y el auxiliar de archivos usan identidades y rutas independientes de las instalaciones originales. No se realiza ninguna instalación ni se inicia un controlador al ejecutar el script de compilación.

## Estado

La auditoría y los cambios previos a la integración se encuentran en `auditoria/`. Las aplicaciones compilan y las pruebas de componentes indicadas en el informe han sido ejecutadas. Queda pendiente la validación de operaciones con privilegios administrativos y kernel en una máquina virtual.
