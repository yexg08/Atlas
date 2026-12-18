# Atlas

Proyecto de integración y revisión de seguridad de Argus y RustyFiles para Windows.

## Código de origen

- [Argus](https://github.com/Ray-lea/Argus), revisión `d1eb52f1`, AGPL-3.0-or-later.
- [RustyFiles](https://github.com/gelenmedya/rustyfiles), revisión `a807d878`, MIT.

Se conservan los avisos, licencias y atribuciones de ambos proyectos en sus carpetas. La carpeta `updater` contiene el componente de actualización firmado de Atlas.

## Estado

La auditoría y los cambios previos a la integración se encuentran en `auditoria/`. Las aplicaciones compilan y las pruebas de componentes indicadas en el informe han sido ejecutadas. Queda pendiente la validación de operaciones con privilegios administrativos y kernel en una máquina virtual.
