# Atlas Clips

Grabadora de clips para Windows, en Rust, dentro de Atlas. Reemplaza a Xbox Game Bar y cubre lo que Santiago usa de Medal: guardar los últimos segundos, audio por separado, biblioteca con recorte y orden por juego.

Estado: **fases 0 a 5 escritas en la PC de Santiago** (2026-12-27) y enviadas al canal de prueba como 3.2.0 el 2026-12-28. Las pruebas automáticas pasan. Falta que Santiago lo use: ninguna ventana se ha visto en pantalla y no se ha probado con un juego real.

## 1. Qué es y qué no es

**Sí**

- Guardar los últimos 30 s (configurable, 15 a 180) con un atajo.
- Grabación manual: empezar y parar con otro atajo.
- Pistas de audio separadas: juego, chat de voz y micrófono, más una mezcla.
- Biblioteca con miniaturas, búsqueda, favoritos y orden por juego.
- Reproducir y recortar dentro de Atlas Clips.
- Compartir el archivo (Ferry de Atlas Files, o exportado a un tamaño que quepa en Discord).

**No** (decidido)

- Clips automáticos por eventos del juego.
- Nube, enlaces, perfiles, red social.
- Nada dibujado ni inyectado dentro del juego.
- Mac, Linux, transmisión en vivo.

## 2. Metas

Son metas, no resultados. Cada una se mide antes de dar una fase por hecha, con las demás cargas de la PC cerradas.

| Qué | Meta | Cómo se mide |
|---|---|---|
| Guardar 30 s | menos de 1 s desde el atajo hasta el archivo completo | el grabador anota ambos momentos en su registro |
| FPS perdidos en un juego | menos de 5 % | mismo juego y escena, con y sin grabar |
| Procesador del grabador | menos de 3 % del total (12 hilos) | Atlas Task Manager |
| Memoria del grabador | menos de 300 MB con 30 s a 1080p60 | Atlas Task Manager |
| Disco sin guardar nada | 0 bytes escritos (el registro solo escribe al guardar o ante un error) | contadores del proceso durante 10 min |

## 3. Datos de la PC de referencia

Comprobados el 2026-12-27.

- Windows 11 (compilación 26300), 16 GB de RAM, 12 hilos.
- Pantalla 1920x1080 a 144 Hz conectada a **Intel UHD**. La RTX 3050 es la gráfica de los juegos.
- Windows registra codificadores por hardware H.264 de **Intel Quick Sync** y de **NVIDIA**, y HEVC de ambos. Hay codificador AAC de Microsoft y un H.264 por software de respaldo.
- Se codificó una prueba con ffmpeg usando Media Foundation por hardware: eligió el de NVIDIA. El de Intel **no se ha probado** a través de Media Foundation.
- La carpeta Videos no está dentro de OneDrive (los clips no se subirían solos).
- **El SSD (WD SN810) está en "fallo previsto" y quedan 33 GB libres de 476.** Condiciona el diseño (ver 4.7) y conviene tener respaldo y cambiarlo, con o sin Atlas Clips.

## 4. Diseño

### 4.1 Dos programas

| Programa | Qué hace | Interfaz |
|---|---|---|
| `atlas-clips-recorder.exe` | Captura, codifica, mantiene el búfer, atiende atajos y guarda | Ninguna, solo un aviso pequeño. Sin GPUI ni cristal |
| `atlas-clips.exe` | Biblioteca, reproducción, recorte, ajustes | GPUI, igual que el resto de Atlas |

El grabador va aparte para que sea liviano, siga funcionando con la biblioteca cerrada y un fallo en la interfaz no pare la grabación. Tiene su propio arranque con Windows (apagado por defecto) y **no depende del Dock**.

Se comunican con un archivo de ajustes (`%APPDATA%\Atlas\clips.toml`) y una tubería con nombre para órdenes (guardar, grabar, parar, estado).

### 4.2 Recorrido de la grabación

```
pantalla o ventana ─> textura D3D11 ─> escala y NV12 ─> codificador H.264 por hardware ─┐
audio del sistema ──┐                                                                   ├─> búfer en RAM ─> (atajo) ─> MP4
audio del juego ────┤─> 48 kHz ─> codificador AAC por pista ───────────────────────────┘
chat de voz ────────┤
micrófono ──────────┘
```

Todo con el crate `windows`, sin ffmpeg ni SDK de fabricante. Así funciona también en las gráficas de los amigos y no suma dependencias a la auditoría.

- **Captura:** Windows.Graphics.Capture, sin borde amarillo cuando Windows lo permite (desde la compilación 20348). `rf-glass/src/wgc.rs` ya captura así y sirve de referencia.
- **60 fps:** la pantalla va a 144 Hz; la captura se limita a 60 con `MinUpdateInterval`, como ya hace `wgc.rs`, para no gastar de más. Según un reporte de terceros (OBS), pasar de 60 necesita ese mismo ajuste y la compilación 26100: por confirmar.
- **Color y tamaño:** procesador de video de D3D11. El tamaño de salida es fijo: si el juego cambia de resolución, se escala y el codificador no se reinicia.
- **Video:** transformadas de Media Foundation. Un fotograma clave por segundo y sin fotogramas B (simplifica el recorte y los tiempos).
- **Audio:** WASAPI. `rf-win/src/atlas_sound.rs` ya escucha la salida en bucle y sirve de base.

### 4.3 En qué gráfica

La pantalla está en la Intel, así que la imagen ya existe ahí. La hipótesis es **capturar y codificar en la Intel**: se evita copiar entre gráficas y la RTX queda para el juego. La entrega 0 la compara contra codificar en NVIDIA. La regla general será: usar el codificador de la gráfica que muestra el monitor capturado, con las otras como respaldo.

### 4.4 Reloj y huecos

- Un solo reloj (contador de alto rendimiento de Windows) para video y todas las pistas. Es lo que evita que el audio se desfase.
- La captura no entrega nada si la pantalla no cambia: se repite el último fotograma para mantener 60 fps constantes.
- El audio en bucle no entrega nada en silencio: se rellena con silencio según el reloj.
- Un clip empieza siempre en un fotograma clave, así que "30 s" son entre 30 y 31.

### 4.5 Pistas de audio

| Pista | Contenido | Requisito |
|---|---|---|
| 1. Mezcla | todo lo que suena + micrófono | cualquiera |
| 2. Juego | solo el proceso del juego | compilación 20348 o posterior |
| 3. Chat | solo Discord (u otro elegido) | compilación 20348 o posterior |
| 4. Micrófono | solo el micrófono | cualquiera |

**Qué se oye** (pedido el 2026-12-28): «Solo el juego», «Juego y chat de voz» o «Todo lo que suena», con el micrófono aparte. En las dos primeras la mezcla se arma solo con esos programas; lo demás no llega a escucharse, ni en memoria. Con «Siempre, toda la pantalla» se usa el último juego que estuvo delante mientras siga abierto. El chat de voz propio de un juego forma parte del sonido del juego y no se puede quitar.

La mezcla va **primero** porque casi todos los reproductores, Discord incluido, solo tocan la primera pista. En Windows 10 quedan la mezcla y el micrófono. Una pista "todo lo demás" no es viable: Windows solo permite incluir o excluir un programa por captura.

Riesgo conocido: hay reportes de captura por proceso que sale en silencio con algún programa (Teams). Si una pista sale muda, la mezcla sigue teniendo ese sonido.

**Sin resolver:** según lo encontrado, el escritor de MP4 de Windows admite una sola pista de audio (no está en la documentación oficial). La entrega 0 lo prueba; si no sirve, se escribe un escritor de MP4 propio en `clips-core`, que además hace falta para recortar. `rustyfiles/crates/rustdecoder/src/mp4.rs` ya **lee** MP4 con varias pistas, pero `rf-player` no lo usa (ver sección 5).

### 4.6 Búfer y guardado

- Cola en memoria de muestras **ya codificadas** por pista. Se descarta lo que pase de la duración más un segundo, con un tope de bytes.
- Al guardar: se toma una instantánea (sin copiar los datos), un hilo aparte escribe `nombre.tmp` y lo renombra al terminar. No se vuelve a codificar y la grabación no se detiene.

| Calidad | Video | 30 s pesa aprox. | 2 min en RAM |
|---|---|---|---|
| Ligera | 720p60, 8 Mbps | 32 MB | 125 MB |
| Normal (por defecto) | 1080p60, 20 Mbps | 77 MB | 300 MB |
| Alta | 1080p60, 35 Mbps | 133 MB | 530 MB |

Cada pista de audio suma unos 0,7 MB por cada 30 s.

### 4.7 Disco

- El búfer vive **solo en RAM**. Mientras no se guarda, no se escribe nada.
- Carpeta por defecto `Videos\Atlas Clips\<Juego>\<fecha y hora>.mp4`, con opción de elegir otra unidad (recomendable mientras el SSD esté así).
- Tope de tamaño para la biblioteca (por defecto 10 GB, unos 130 clips normales) y aviso cuando queden pocos GB libres.
- El borrado automático de los más viejos viene **apagado**. Si se activa, respeta favoritos y manda a la papelera.

### 4.8 Cuándo graba

| Modo | Qué captura |
|---|---|
| **Solo con un juego delante** (por defecto) | la ventana del juego; si no se puede, el monitor |
| Siempre | el monitor completo |
| Apagado | nada |

Por defecto solo con juego: gasta menos y no guarda por accidente chats ni notificaciones. Con batería se pausa (se puede cambiar). El micrófono viene apagado hasta que se active.

Si el juego pierde el foco (Alt + Tab), el búfer **se conserva** y se puede guardar: la captura sigue fija en la ventana del juego durante 30 s y después se pausa. Si se estaba capturando el monitor porque la ventana no se pudo, la captura se pausa de inmediato para no grabar otra cosa. Se descarta al cerrar el juego.

### 4.9 Reconocer el juego

Por la ruta del ejecutable en primer plano: bibliotecas de Steam (nombre real desde sus `appmanifest`), Epic, Riot, Roblox y carpeta de Xbox; además de una lista propia donde se añade o renombra cualquiera. A pantalla completa sin reconocer, se usa el nombre del programa.

### 4.10 Atajos y aviso

- Guardar: **Alt + F8**. Grabar o parar: **Alt + F7**. Los dos cambiables.
- `RegisterHotKey`, sin ganchos de teclado. Si otro programa ya tiene el atajo, se dice cuál acción quedó sin él.
- Hay que comprobar que respondan con juegos a pantalla completa y con juegos abiertos como administrador.
- Comprobar que no choquen con los atajos de la superposición de NVIDIA (puede estar activa) ni de otros programas.
- Aviso al guardar: sonido corto y un recuadro que no roba el foco (a pantalla completa exclusiva puede no verse; el sonido sí).
- Game Bar la apaga Santiago en Configuración; Atlas no la toca. Si después se quiere usar Win + Alt + G, hay que comprobar que quede libre.

### 4.11 Antitrampas y privacidad

- Solo captura y audio del sistema. Sin inyección, sin ganchos y sin leer memoria de juegos.
- Es el enfoque de menor riesgo, pero **no se puede garantizar** que ningún antitrampas lo marque. Santiago ya tuvo una expulsión en Fortnite por otra herramienta: se prueba primero en juegos sin riesgo.
- Nada sale de la PC.

### 4.12 Cosas que se rompen y hay que aguantar

Cambiar de audífonos, desconectar un monitor, suspender la PC, pantalla bloqueada, reinicio del controlador de video y HDR (no soportado al principio: se avisa). En todos, el grabador se recupera solo o dice por qué está parado. Nunca debe aparentar que graba cuando no lo está.

## 5. Código

```
clips/
  Cargo.toml              espacio de trabajo propio, como argus/
  crates/clips-core/      puro y probable sin hardware: ajustes, búfer, escritor MP4, recorte, biblioteca, nombres de juegos
  crates/clips-media/     Windows: captura, color, codificadores, audio, mezcla
  crates/clips-recorder/  el grabador
  crates/clips-app/       la biblioteca (GPUI)
```

Se reutiliza por ruta, como hace `argus` con `rf-glass`:

- `atlas-runtime`: tema y avisos de actualización.
- `rf-player`: reproducir dentro de la biblioteca (audio WASAPI y video D3D11, con decodificadores `filmcraft`). Hoy **no permite elegir pista de audio**: o se le añade, o se usa otra vía.
- `rustdecoder`: otro reproductor del repo, cuyo lector de MP4 sí distingue pistas. Se compara en la fase 3.
- `rf-glass`: cristal en la biblioteca.

Licencia: la raíz del repo es AGPL-3.0 y `rustyfiles/` es MIT. El código nuevo queda bajo AGPL-3.0 salvo que Santiago diga otra cosa.

Existen grabadoras de clips abiertas en Rust (ClipForge, cliprs, ClipsFlow, entre otras). Sirven de referencia; si se copia algo, se revisa su licencia y se le da crédito.

## 6. Fases

Cada fase termina con algo que Santiago prueba, publicado en el canal de prueba (la 0 no se publica).

### Fase 0: prueba técnica (hecha)

- [x] Disco: escribir 80 MB en `Videos` tarda de 68 a 90 ms, así que el SSD no es lo que hace lento a Game Bar. Cuánto tarda Game Bar en guardar **no se midió**.
- [x] La pantalla está en la gráfica Intel (Windows dice NVIDIA por ser un portátil híbrido; se pregunta por otra vía). H.264 y HEVC funcionan en Intel y en NVIDIA, y hay respaldo por software.
- [x] Salida del sistema, micrófono y sonido de un solo proceso.
- [x] MP4 con escritor propio, de 3 y 4 pistas de audio. Lo abren y decodifican sin errores ffprobe y ffmpeg.
- [x] Consumo medido en el escritorio, 40 s, sin juego y sin micrófono:

| Qué | Meta | Una pista | Pistas separadas (de fábrica) |
|---|---|---|---|
| Guardar 30 s a 1080p60 | menos de 1 s | 637 ms | 365 ms |
| Procesador | menos de 3 % del total | 7 % de **un** hilo (0,6 % del total) | 19 % de un hilo (1,6 % del total) |
| Memoria | menos de 300 MB | 272 MB en uso, 284 MB privada | 298 MB en uso, 325 MB privada (**pasa un poco**) |
| Disco sin guardar nada | 0 bytes | 0 bytes | 0 bytes |
| 120 fps en HEVC | sin meta | 23 % de un hilo, 25 de 3.095 fotogramas saltados (con 15 s) | sin medir |
| Desfase de imagen y sonido | sin meta | unos 5 ms con un destello y un pitido | sin medir |

- [ ] FPS perdidos en un juego y 10 minutos seguidos.
- [x] Los ejecutores de GitHub tienen Media Foundation: las pruebas del grabador y la biblioteca corren allá.

### Fase 1: grabar y guardar

- [x] `clips-core`: búfer, ajustes y escritor, con pruebas.
- [x] Grabador con búfer, atajo Alt + F8, aviso, icono en la bandeja y registro.
- [x] Sección "Clips" en el centro de Atlas.
- [x] Arranque con Windows, instalador y actualizador (sección 7).
- [x] Publicación en el canal de prueba (3.2.0, 2026-12-28).

**Prueba tuya:** juega, pulsa Alt + F8 y abre el archivo; revisa que video y voz vayan a la par. Repítelo con el juego en pantalla completa: ahí es donde un atajo puede fallar.

### Fase 2: pistas, juegos y grabación manual

- [x] Pistas de juego, chat y micrófono además de la mezcla.
- [x] Reconocer juegos (Steam, Epic y los que se añadan) y guardar en su carpeta.
- [x] Grabar y parar con Alt + F7. Se cerró a la fuerza a mitad de una grabación y al volver a abrir recuperó el archivo.
- [ ] Desfase al minuto 30 de una grabación manual, y un clip real con Discord.

### Fase 3: biblioteca

- [x] Cuadrícula por juego con miniaturas, búsqueda, favoritos, renombrar y borrar (a la papelera).
- [x] Reproductor propio, con elección de pista.
- [x] Tope de tamaño y aviso de disco.
- [x] Sin índice: la lista sale de los archivos.
- [ ] Verla en pantalla, y con 200 clips.

### Fase 4: recortar y compartir

- [x] Recorte arrastrando los extremos sobre una tira de miniaturas, sin volver a codificar.
- [x] Volumen por pista (solo se recodifica el audio, unos 0,3 s para un clip de 15 s).
- [x] Tamaños para compartir: 10, 25, 50 y 100 MB.
- [x] Copiar el archivo para pegarlo en un chat y mostrarlo en Atlas Files (desde ahí, Ferry). No se arrastra desde la biblioteca a otra ventana.
- [x] Botón **Exportar a Streamable**: deja el archivo por debajo de 250 MB y 10 minutos, lo muestra en su carpeta y abre la web. Los límites siguen siendo según terceros.

### Fase 5: pulido

- [x] Botón Guardar clip en el centro de control del Dock (aparece mientras el grabador está abierto; encendido si está grabando).
- [x] Corte exacto (recodifica todo el recorte, no solo el primer segundo: 9,5 s tardan unos 2,9 s).
- [x] HEVC opcional y 120 fps.
- [ ] Aviso en pantallas HDR: no se hizo, los colores pueden salir lavados.
- [ ] Publicación estable.

### Presencia en Discord (pedida el 2026-12-28)

- [x] Botón «Mostrar en Discord», apagado de fábrica. Mientras se captura un juego, el perfil dice «Clipeando en (juego)» o «Grabando en (juego)» con el tiempo transcurrido. En pausa o sin juego no se muestra nada.
- [x] Se habla con el programa de Discord de la PC (sin contraseña, sin tocar el juego) con el número público de la aplicación «Atlas Clips». Discord aceptó ese número.
- [ ] Verlo en un perfil real. La imagen se carga desde el repositorio público, así que sale cuando `branding/atlas-clips-discord.png` esté subida.

### Posibilidad a futuro: enlaces propios con Cloudflare R2

No está en ninguna fase ni decidido. Sería subir el clip a almacenamiento propio y obtener un enlace, sin administrar un servidor.

- Por confirmar antes de decidir: la capa gratis (unos 10 GB), que no cobre las descargas y si pide tarjeta para activarla.
- Implica una cuenta de Cloudflare, claves guardadas de forma segura en la PC (nunca en el repo ni dentro del programa) y hacerse responsable de lo que se suba.
- No repartir las claves a los amigos: cada quien con su cuenta, o no usarlo.

## 7. Integración con Atlas (escrita, sin pasar por una publicación)

- `atlas-release.yml`: componente `clips` en la compilación y las pruebas; su caché incluye `atlas-runtime` y los crates de `rustyfiles` que use. Editar el flujo invalida una vez las cachés de los demás componentes.
- Archivos en `packaging/Atlas.nsi` (instalar y borrar), `build.ps1` y los scripts de mantenimiento y recuperación.
- El actualizador detiene el grabador antes de reemplazarlo y lo vuelve a arrancar. Desinstalar quita su arranque con Windows.
- Auditoría de dependencias con el `Cargo.lock` nuevo, firma, hashes y avisos de terceros.
- Ajustes de Clips en la copia portátil (`config_bundle.rs`, lista permitida) y consumo en el diagnóstico del centro.
- Módulo "Atlas Clips" en las notas de versión y enlace en `plan.md`.
- Pruebas en CI: los ejecutores no tienen gráfica, así que se prueba `clips-core` entero y, si tienen los codificadores (fase 0), el recorrido con fotogramas sintéticos y codificador por software.

## 8. Riesgos

| Riesgo | Qué se hace |
|---|---|
| El codificador de Intel falla o rinde mal por Media Foundation | fase 0; respaldo NVIDIA y software |
| MP4 con varias pistas | fase 0; escritor propio |
| Audio desfasado en grabaciones largas | reloj único y prueba de 30 min |
| El disco falla | respaldo, carpeta en otra unidad, sin escrituras continuas |
| Antitrampas | sin inyección; probar primero donde no haya riesgo |
| Consumo al grabar siempre | solo con juego por defecto; metas medidas |

## 9. Fuentes

- [Captura de audio por proceso (ejemplo de Microsoft)](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/)
- [`GraphicsCaptureSession` (borde de captura)](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.isborderrequired)
- [MP4 en Media Foundation](https://learn.microsoft.com/en-us/windows/win32/medfound/mpeg-4-support-in-media-foundation)
- [Un proyecto que escribió su propio MP4 por las varias pistas](https://github.com/NinjaGoldfinch/ninja-recorder/issues/235)
- [ClipForge](https://github.com/nachitoooo/clipforge) y [cliprs](https://github.com/floppek/cliprs)
