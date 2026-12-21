# Plan: núcleo en Rust, interfaz en Swift

## Prioridades

1. **Completar la interfaz nativa.** Migrar cada control a Swift y AppKit con Liquid Glass del sistema, conservar el comportamiento y validar la paridad visual. Retirar el trabajo duplicado y eliminar egui, eframe y winit de la aplicación. Verificar que desaparecen del árbol de dependencias del ejecutable.
2. **Optimizar la memoria del cliente nativo.** Comparar la aplicación ya separada con las mismas escenas y condiciones. Durante la transición se siguen registrando huella física, picos y CPU. Un aumento temporal con ambos motores activos se documenta y por sí solo no bloquea el siguiente paso.

## Objetivo

- **Núcleo en Rust**, como librería (`fs-whats-core`): protocolo con whatsapp-rust, archivo, descargas, llamadas, estado y acciones.
- **Interfaz en Swift**, 100% nativa (AppKit y Liquid Glass del sistema). `NSApplication` es dueña del bucle de eventos.
- Al final se borran del árbol de trabajo las vistas antiguas, los adaptadores de egui, el bucle anterior, las rutas de respaldo, los selectores de motor y sus dependencias. El historial de Git conserva las versiones anteriores. El ahorro de memoria se comprueba mediante mediciones comparables.
- Puente: UniFFI. Si la firma o el empaquetado dan problemas, swift-bridge o una interfaz C escrita a mano.

## Regla para todo cambio

El camino es transitivo: cada cambio debe acercar a esta arquitectura.

- El código nuevo describe la pantalla como datos planos (un snapshot) y recibe acciones (`dispatch(Action)`). No comparte estado mutable con la vista.
- No se añade nada nuevo al dominio que dependa de egui, eframe, winit ni de tipos de `ui` o `macos`.
- Un archivo `.m` que se toque se reescribe en Swift.

## Hecho

- El historial de AppKit se compila siempre. Se mantiene en AppKit al navegar con el teclado y junto a las listas de Llamadas y Comunidades.
- Todas las compilaciones de la app enlazan Swift desde `build.rs`. El gestor de etiquetas se presenta desde el primer cuadro como una hoja de AppKit.
- Paso 1: los tipos planos que usan `Action` y el worker viven en `model.rs`.
- Paso 2: `RgbaImage` sustituye a `egui::ColorImage` en `Command`, `Event` y llamadas. `Color32` sale de `settings.rs`.
- Paso 3. `AccountCore` reúne el estado de dominio por cuenta. `Account` conserva la selección, los filtros, las búsquedas y los formularios de la interfaz.
- Paso 3b. Las preferencias, las menciones de borradores, los avatares, los stickers, las exportaciones y las solicitudes pendientes ya viven en el núcleo. Las vistas previas de adjuntos siguen en la interfaz mientras dependan de texturas.
- Paso 4. Los decodificadores de fotos y animaciones entregan píxeles RGBA premultiplicados. La cámara y el vídeo por CPU usan el mismo formato para mostrar fotogramas. La interfaz crea las texturas y el vídeo nativo conserva la importación directa de superficies Metal. Una prueba comprueba que la conversión de un búfer propio a `ColorImage` reutiliza su asignación.
- Paso 5. El paquete `fs-whats-core` compila por separado. En `core/src/` viven el modelo, el archivo, el backend, las llamadas, las rutas, las preferencias, los grupos y los decodificadores. El host conserva la geometría de ventana, la paleta, las texturas, los selectores de archivos y las pruebas de interfaz. `scripts/check` verifica el núcleo por separado y rechaza dependencias de egui, eframe, winit, wgpu, fastframe-shell y rfd.
- El gestor de etiquetas en Swift usa una instantánea solo al abrir o al cambiar los datos. La demo procesa sus comandos en SQLite en memoria y descarta los cambios al salir.

- El menú de etiquetas usa `NSMenu` en Swift. Rust conserva la cuenta y el chat de origen. Al aceptar, cancelar o reemplazar una solicitud se invalida su identificador.
- `scripts/check` ejecuta `scripts/swift-bindings --check` para detectar cambios del contrato UniFFI sin regenerar archivos del repositorio.

## Pendiente, en orden

6. **Contrato hacia Swift, en curso.** El gestor y el menú de etiquetas ya usan `labels::Action`, `labels::dispatch` y `labels::Snapshot` del núcleo. El host conserva traducciones, color inicial, foco y cierre. Cada edición lleva la cuenta de origen. Los filtros y las etiquetas reciben `FilterRowSnapshot` y devuelven el identificador pulsado o la acción de gestionar etiquetas. El núcleo calcula los contadores con un recorrido de los chats por fila. Falta separar las demás acciones de dominio de las de interfaz y definir cómo enviar el historial y las imágenes en bloques compactos.
7. **Vistas en Swift**, una a una, con el mismo contrato y comparando con la versión actual. Las filas de filtros y etiquetas usan vistas independientes de `swift/FilterRow.swift`. Cada una conserva su desplazamiento y envía datos a Swift solo cuando cambian. El menú contextual de la lista de chats y sus submenús de etiquetas, silencio, sonido y velocidad usan un árbol de `NSMenu` en `swift/LabelMenu.swift`. Al abrirlo, la tabla de AppKit sigue visible. El clic directo en los puntos de la cabecera conserva su acceso a las etiquetas. El menú contextual de mensajes de texto del historial usa `swift/HistoryMenu.swift`. Rust decide qué acciones admite el mensaje y resuelve la selección. El historial de texto con formato, enlaces, menciones, citas, reacciones, reenvíos, adjuntos individuales, álbumes, stickers con y sin sonido, GIF, fotos con movimiento, notas de vídeo y vídeo dentro del chat también está en Swift. La ventana y la distribución general siguen en egui. El tipo de mensaje ya no cambia el motor de la conversación.
8. **Cambio de entrada en curso.** AppKit ya gestiona la espera sin ventana. La ventana visible aún entra por `eframe::run_native`. Falta que `NSApplication` aloje también la ventana visible, sustituir la composición y el foco restantes y retirar egui, eframe, winit y el renderizador anterior.
9. **Memoria y rendimiento.** Medir el cliente completamente nativo en uso y en reposo. Priorizar las optimizaciones según el coste observado y repetir las mediciones con el mismo contenido.

## Cómo medir la retirada de egui

Ejecutar `scripts/egui-status --list` desde el repositorio. La base fija es `17cb107`, con 82 archivos del host que mencionaban `egui::` o `eframe::`. El informe cuenta archivos con referencias directas, incluye las pruebas dentro de esos archivos y separa los módulos exclusivos de demo y pruebas. Las entradas nuevas aparecen con `(+)`. Un archivo puede contener una sola conversión o una pantalla entera.

Dentro de `scripts/with-build`, después de compilar sin `demo`, usar `scripts/egui-status --dep-info "$CARGO_TARGET_DIR/debug/fs-whats.d"` para contrastar el conjunto de archivos con Cargo. Verificar las dependencias del ejecutable por separado.

El 21 de diciembre, al comparar con `7e1167d` mediante `scripts/egui-status --base 7e1167d --list`, el host pasó de 66 de 108 archivos a 19 de 106. Las líneas con referencias directas bajaron de 3347 a 2786. Se eliminaron dos módulos, el filtro gráfico de desenfoque y la conversión intermedia de imágenes. Parte del trabajo concentró adaptadores en la ventana y los controles compartidos. El informe también cuenta líneas con referencias para distinguir ese trabajo de la eliminación de código. Las referencias de demo y pruebas quedaron en 16 de 19 archivos frente a 10 de 13, incluidas seis referencias gráficas aisladas para comprobar la paridad.

## Estado del host de macOS

| Zona | Ya funciona con AppKit | Qué depende todavía de egui |
| --- | --- | --- |
| Conversación | Historial, selección, teclado, menús, burbujas, medios, chat vacío y aviso de arrastre sobre los mensajes | Reserva de espacio, foco de teclado y coordinación con los demás paneles |
| Galería | Fotos, vídeo, controles, zoom y tira de miniaturas | Límite modal del host, recorte de stickers y traducción de algunos atajos |
| Etiquetas | Hoja, selector de color, menú y filas de filtros | Distribución, desplazamiento y foco de las filas |
| Lista y navegación | Tabla de chats, menú contextual con submenús, barra de navegación, campos de búsqueda, controles del encabezado y divisor de la lista, vista de comunidad, selector e inspector | Distribución interna de cada columna, resultados, destacados y carpeta bloqueada |
| Escritura y paneles | Campo de escritura en macOS 26, controles de información y ajustes, divisor derecho de búsqueda e información, emojis y reacciones | Animación y contenido de los paneles flotantes, disposición, GIF y controles pendientes |
| Acceso y cuentas | Vinculación, QR, selector de cuenta y contraseña con `NSSecureTextField` | Coordinación del foco y bloqueo de acciones |
| Medios y diálogos | Cámara, barra de voz, adjuntos, edición, notas, grupos, encuestas, ubicación, exportación, atajos, invitaciones, listas interactivas y fotogramas de vídeo | Distribución de los controles de estados, selector y recorte de stickers |
| Ventana | Espera sin ventana, menú, material del sistema, semáforos, arrastre, nuevo chat y tres columnas de `NSSplitView` | Entrada por `eframe::run_native`, zonas de arrastre, foco y composición de las vistas restantes |

La verificación del núcleo y la del ejecutable son independientes. Eliminar una vista significa retirar su implementación antigua y comprobar sus interacciones en el reemplazo. Una línea que menciona egui puede corresponder a una prueba, una conversión de geometría o una vista entera.

### Distribución nativa de la ventana

`swift/Workspace.swift` mantiene una sola instancia de `NSSplitView` por ventana. Aloja la navegación y la lista, el encabezado y el historial, y la columna de información. La aplicación dejó de crear los dos paneles izquierdos, el panel central de conversación y el panel derecho de egui. La tarjeta de vinculación la presenta AppKit. Rust sigue calculando los rectángulos interiores, el ancho visible durante la animación y la presentación flotante en ventanas estrechas.

`swift/WindowChrome.swift` coloca los semáforos, atiende el arrastre y recupera una ventana que quedó en una pantalla desconectada. Se eliminó `fastframe-titlebar`. Las vistas reciben un `WindowHost` prestado. Solo los métodos `logic` y `ui` del adaptador en `src/main.rs` necesitan `eframe::Frame`.

El proceso conserva las cuentas al cerrar y volver a abrir la ventana. `src/resident.rs` usa `swift/BackgroundWait.swift` para esperar a los avisos del backend y a los temporizadores de AppKit. `App::headless_frame` despacha eventos y acciones sin iniciar un cuadro gráfico. La ventana visible conserva el adaptador gráfico de `EventHost`.

El menú de aplicación, los buscadores, la tabla, el selector de emojis, las etiquetas, la galería y las hojas de AppKit ya no guardan el contexto de egui. El botón de nuevo chat se implementa en `swift/NewChat.swift`. La interfaz todavía reserva el espacio y coordina el foco mediante egui. La demo sigue el mismo camino que la aplicación para estos controles.

Se retiraron `fastframe-shell`, `fastframe-scroll`, `fastframe-text` y la ruta OpenGL. `cargo tree --locked -p fs-whats -e normal` sigue mostrando egui y eframe. El criterio de cierre sigue siendo compilar y probar la aplicación completa sin esas dependencias.

`scripts/check` incluye `tests/WorkspaceTests.swift`. Cubre los dos gestos de regresión de #239 con eventos de AppKit, la recuperación de pantalla, el zoom, ambos divisores, la separación de los anchos de búsqueda e información y el bloqueo de controles bajo el visor. Revisar las escenas `history-rich`, `chat-search`, `info` y `preview` con datos ficticios.

Comparación del 21 de diciembre de 2026, anterior `c4da7dd` y compilación de desarrollo con la ventana actual. Misma demo `history-rich` a 1096 × 781 puntos, con perfiles ficticios nuevos, captura al segundo nueve y tres comprobaciones de primer plano por ejecución. Se usó la mediana de las últimas 24 de 74 muestras de huella física y tres lecturas de CPU con `ps`.

- Base primero. 152,06 MiB y 0,3 % de CPU. Nueva 152,91 MiB y 0,1 %. Los picos fueron 360,64 y 359,02 MiB respectivamente. El binario de la demo pasó de 210 092 104 a 199 298 088 bytes.
- En una pasada anterior con los tres paneles y antes de mover la recuperación de ventana a Swift, nueva primero, se midieron 152,95 MiB frente a 152,67 MiB de la base. En ambas pasadas la diferencia fue inferior a 1 MiB. No se acredita una reducción del consumo de RAM.

## Próximos pasos para retirar egui

Los 19 archivos pendientes se agrupan por el trabajo que debe asumir AppKit. El recuento incluye pruebas internas. Por ejemplo, `ui/menu.rs` ya no nombra tipos de egui pero todavía utiliza `fastframe-ui`. Hay que retirar también estas dependencias indirectas.

| Bloque | Archivos de `src/` con referencias directas | Comprobación de salida |
| --- | --- | --- |
| Controles compartidos y texto (5) | `ui/widgets.rs`, `ui/look.rs`, `ui/keys.rs`, `theme.rs`, `markup.rs` | Foco, teclado, menús, estilos de texto y accesibilidad con controles nativos |
| Imágenes y animaciones (2) | `animation.rs`, `bounded_image.rs` | Miniaturas, GIF y stickers sin registrar texturas en egui |
| Columnas y conversación (4) | `ui/chats.rs`, `ui/conversation.rs`, `ui/info.rs`, `ui/pane.rs` | Búsqueda, escritura, desplazamiento, redimensionado y apertura y cierre de paneles |
| Vistas secundarias (5) | `ui/call.rs`, `ui/dialogs.rs`, `ui/picker.rs`, `ui/settings.rs`, `ui/updates.rs` | Paridad de las acciones en la aplicación y la demo |
| Ventana y eventos (3) | `app.rs`, `main.rs`, `ui/mod.rs` | Arranque, cierre y reapertura desde AppKit, sin eframe ni winit |

1. Llevar a las pruebas AppKit los casos que aún usan coordenadas de egui para la selección, la accesibilidad, los menús y los saltos desde búsqueda. Borrar la referencia de pruebas `src/ui/conversation/headless.rs` y las estructuras de geometría que conserva `test-support` al cubrir esos casos.
2. Pasar a AppKit la distribución interna de cada columna, sus atajos y el foco. Retirar la reserva de espacio en Rust cuando los controles dejen de recibir rectángulos de egui. La lista de chats permanece visible y redimensionable.
3. Completar los selectores, los diálogos pendientes, el recorte de stickers, las llamadas y los ajustes. Cambiar el punto de entrada y verificar el árbol de dependencias del ejecutable.

Para comparar versiones, ejecutar dos binarios de revisiones distintas. Las variables de selección de historial, visor y etiquetas de los ensayos históricos ya no tienen efecto. La opción de Cargo `swift` se acepta por compatibilidad y no cambia el ejecutable.

## Criterios de retirada de egui

- El ejecutable de distribución y la demo deben iniciar en `NSApplication` y ofrecer la interfaz completa sin selectores de motor.
- Revisar fuentes, pruebas, manifiestos, archivo de bloqueo y scripts. Eliminar el código anterior incluso si está desactivado por una característica de compilación. Conservar en Swift o en el núcleo las pruebas de comportamiento.
- Verificar con `scripts/with-build cargo tree --locked -p fs-whats --edges normal,build --prefix none` y repetir con las características de distribución y demo. Deben desaparecer egui, eframe y winit, incluidas dependencias transitivas. Llevar esta comprobación a `scripts/check` cuando se retire la ventana antigua.

### Comprobación del historial en el ejecutable

La aplicación y la demo dibujan el historial exclusivamente en AppKit. El módulo `headless` se compila solo con `cfg(test)`. Las pruebas de Rust que usan esa referencia conservan el comportamiento anterior como comparación. Para verificar la vista que se entrega, ejecutar también las pruebas de AppKit de este documento. Estas cubren el cambio a una conversación vacía, la llegada del primer mensaje y la posición de lectura durante el arrastre de archivos.

Comprobar ambos ejecutables de desarrollo antes de quitar los símbolos. La prueba falla si falta la superficie nativa o si encuentra el dibujo de egui o su controlador de selección. El resto de la ventana todavía enlaza egui.

```sh
scripts/with-build sh -ec '
  cargo build --locked --bin fs-whats
  scripts/check-native-history "$CARGO_TARGET_DIR/debug/fs-whats"
  cargo build --locked --features demo --bin fs-whats
  scripts/check-native-history "$CARGO_TARGET_DIR/debug/fs-whats"
'
```

### Medición al retirar el dibujo alternativo del historial

El 21 de diciembre de 2026 se comparó la demo de `b416df6` con la de este cambio en desarrollo, con `history-rich` a 1096 × 781. La misma comprobación de símbolos detectó el renderizador anterior en la base y solo el historial AppKit en los dos ejecutables nuevos. La demo pasó de 211 783 480 a 210 092 104 bytes en disco.

Cada ejecución usó un perfil nuevo, captura de la ventana, 74 muestras de huella física a intervalos de 250 ms más el tiempo de las comprobaciones de foco, y tres lecturas de CPU con `ps` al final. Se verificó el primer plano en las cuatro ejecuciones. Las cifras de RAM son las medianas de las últimas 24 muestras y las de CPU son medianas de tres lecturas.

- Primera ronda, nueva primero. Base 153,49 MiB, pico 361,52 MiB y CPU 0,1 %. Nueva 144,38 MiB, pico 333,00 MiB y CPU 10,1 %.
- Segunda ronda, base primero. Base 98,19 MiB, pico 299,92 MiB y CPU 3,9 %. Nueva 152,66 MiB, pico 359,44 MiB y CPU 4,5 %.

La diferencia de RAM cambió de signo. La CPU observada subió en ambas rondas. El muestreo incluye reactivaciones de la ventana y no establece el coste en reposo ni el de una cuenta real.

## Cómo se verifica cada paso

Mismo contenido, mismo tamaño de ventana y misma secuencia antes y después. `footprint <pid>` para la memoria, `scripts/check` en verde y revisión visual en una demo abierta antes de seguir.

### Medición del paso 4

Comparación con `31a44ee` en debug, con `--features demo` y ventana de 1096 × 781. Se midió la huella física del proceso cada 250 ms durante 6 s tras 20 s de espera. El pico incluye el arranque.

| Escena | Mediana anterior → nueva (MiB) | Pico anterior → nuevo (MiB) |
| --- | --- | --- |
| `photos` | 129,27 → 140,20 | 324,75 → 292,36 |
| `sticker-animated` | 151,10 → 162,95 | 350,47 → 304,86 |

Una ejecución por versión en esta ventana de medición. La memoria gráfica fluctuó y se detectó la pantalla bloqueada durante la comprobación visual posterior.

En la repetición con pantalla activa, las medianas de `photos` pasaron de 115,64 a 116,25 MiB y las de `sticker-animated` de 130,03 a 151,11 MiB. Solo se pudo confirmar que la ventana estaba en primer plano en una de las cuatro ejecuciones. La actividad de CPU también difirió entre las dos muestras de stickers. No hay evidencia de ahorro sostenido. Para comparar de nuevo hay que mantener la demo visible y la misma actividad de animación en ambas versiones.

### Medición del paso 5

Comparamos el commit `f938075` con el núcleo separado en el mismo Mac, en debug con `--features demo,swift`, `FS_WHATS_SWIFT_LABELS=1` y ventana de 1096 × 781. Cada proceso usó una carpeta privada y datos ficticios. Las seis ejecuciones tenían la demo en primer plano en los tres controles de visibilidad. La aplicación instalada siguió abierta.

| Escena | Mediana antes → después (MiB) | Pico muestreado antes → después (MiB) |
| --- | --- | --- |
| Gestor de etiquetas Swift | 132,63 → 132,36 | 334,72 → 334,69 |
| Fotos | 126,02 → 126,36 | 320,19 → 321,20 |
| Stickers animados | 138,30 → 138,13 | 335,10 → 334,03 |

`scripts/demo-memory.py` consulta `ri_phys_footprint` de macOS cada 250 ms aproximadamente. La mediana usa las últimas 24 muestras tras 80 de calentamiento. El pico incluye el arranque. Una pasada por versión y escena, con diferencias de mediana inferiores a 0,4 MiB. El resultado no demuestra un ahorro. Ambas compilaciones conservan el mismo motor de ventana y usan Swift para etiquetas. El impacto de retirar egui y el de una cuenta real quedan por medir.

### Paso 6, filtros de chats

La demo con `--features demo,swift` usa la fila de filtros de AppKit escrita en Swift. Para reproducir la medición del cálculo de los contadores con chats ficticios se usa `scripts/with-build cargo test --locked --workspace --features demo,swift --lib filter_counts_bench -- --ignored --nocapture`. La prueba compara el resultado con el cálculo anterior y alterna el orden de los dos métodos en 11 rondas.

| Chats | Mediana anterior | Mediana nueva |
| ---: | ---: | ---: |
| 100 | 5,60 µs | 0,59 µs |
| 1.000 | 56,08 µs | 6,42 µs |
| 10.000 | 645,23 µs | 79,36 µs |

Mediciones del perfil de pruebas en el mismo Mac. Solo incluyen el cálculo en Rust. El tiempo de dibujo, la respuesta al pulsar y la velocidad de la aplicación completa quedan fuera de esta medición.

En la ventana de 1096 × 781, la comparación con `170dd1b` dio cero píxeles diferentes en el recorte de los filtros (566 × 72 píxeles en las escenas `chat,light` y `chat,messages-dark`). La prueba de memoria con `scripts/demo-memory.py --page chat` alternó ambos binarios en dos rondas. Solo una muestra de referencia mantuvo el primer plano. No hubo un par válido para estimar el cambio en memoria.

### Etiquetas personalizadas en Swift

La comparación con `299fc95` usó las escenas `label-chips,light` y `label-filter,messages-dark` en una ventana de 1096 × 781 puntos. El recorte de 570 × 140 píxeles cubre ambas filas visibles, incluida una etiqueta seleccionada en oscuro y el desvanecimiento lateral. Hubo cero píxeles distintos en ambos casos. El botón «+» queda fuera del recorte. Las pruebas cubren el envío de su icono, texto de ayuda y acción al gestor.

En una pareja de mediciones válidas de `scripts/demo-memory.py --page label-chips`, con datos ficticios y ambas ventanas en primer plano durante sus respectivas comprobaciones, la mediana de memoria física pasó de 131,17 a 131,66 MiB (+0,49 MiB). El pico muestreado pasó de 325,78 a 325,95 MiB. Una sola pareja no permite concluir que el coste sea estable. Se descartó una ejecución de referencia que perdió el foco.

### Menú de etiquetas en Swift

Se añadió la escena sin conexión `--demo-page label-menu` antes de sustituir el control de `6aa7820`. En una ventana de 1096 × 781 puntos, AppKit presentó un menú de 144 × 189 puntos en ambas versiones. Escape lo cerró. En la segunda ronda, ↑ y Retorno abrieron el gestor de 460 × 379 puntos en ambas versiones y Escape lo cerró. El recorte de la cabecera de la conversación sin el menú (1160 × 149 píxeles) coincidió píxel por píxel. La captura del menú del sistema no estuvo disponible. La comparación visual de su material, puntos de color y marcas de selección queda pendiente.

| Orden de ejecución | Objective-C (MiB) | Swift (MiB) | Diferencia (MiB) |
| --- | ---: | ---: | ---: |
| Objective-C, Swift | 135,50 | 134,85 | −0,65 |
| Swift, Objective-C | 135,22 | 135,56 | +0,34 |

Medianas de huella física en desarrollo, con el menú abierto y la ventana en primer plano en las tres comprobaciones de cada ejecución. Las diferencias cambian de signo. No hay un ahorro reproducible. Para repetir la prueba con ambos binarios que incluyen la escena, usar `scripts/demo-memory.py --page label-menu --rounds 2` dentro de `scripts/with-build`.

### Historial de texto y menú contextual

Con `FS_WHATS_NATIVE_HISTORY=1`, Rust mantiene un índice de posiciones y prepara los textos, nombres y horas de la ventana solicitada tras calcular el desplazamiento. Son 300 filas al abrir y hasta 600 durante inserciones. Con la característica `swift`, el menú contextual recibe únicamente títulos y disponibilidad. Sin ella sigue disponible el menú anterior.

Medianas de huella física en MiB con 5.000 mensajes ficticios, `--demo-page history-spike`, ventana de 1096 × 781 puntos y compilación de desarrollo con `demo,swift`. Se midió con el menú cerrado y la ventana en primer plano. La comparación incluye tanto la preparación de filas como la migración del menú.

| Orden | Nativo anterior | Nativo con ventana en Rust | Diferencia |
| --- | ---: | ---: | ---: |
| Anterior, nuevo | 152,30 | 140,78 | −11,52 |
| Nuevo, anterior | 154,83 | 151,92 | −2,91 |

La referencia egui midió 128,27 MiB en una pasada. Las dos rondas favorecen al cambio dentro del prototipo, con una variación amplia. La vista de referencia sigue consumiendo menos. En el ensayo de desplazamiento, AppKit mantuvo 300 filas tras 140 pasos. Al estrechar la ventana y restaurarla se conservó el final del chat. La tipografía, los márgenes y la forma de las burbujas todavía difieren de la referencia. El historial nativo sigue desactivado por defecto.

El clic secundario sintético sobre el mismo mensaje abrió ocho entradas en ambas versiones. Con ↓ y Retorno, «Responder» mostró la misma cita. El recorte de la cita (1450 × 92 píxeles) coincidió píxel por píxel. Quedan pendientes la revisión visual del menú abierto, su posición con el ratón y VoiceOver.

### Historial con un solo cálculo de las filas

Con el historial experimental activado, egui reserva el espacio entre la cabecera y el campo de escritura. AppKit calcula las filas y comunica la posición. Al tomar el control, el historial nativo libera las alturas guardadas por egui. El resto de la ventana mantiene su implementación actual. El foco de teclado en la lista de mensajes, la selección por casillas y el contenido incompatible siguen usando egui.

Comparación con `23720e0`, compilación de desarrollo con `demo,swift`, ventana de 1096 × 781 puntos y 5.000 mensajes sintéticos en `history-spike`. Se alternó el orden de los binarios. Para comparar la memoria en reposo se conservaron las parejas con la aplicación en primer plano en las tres comprobaciones de `scripts/demo-memory.py`, sin capturas simultáneas.

| Vista | Mediana en reposo (MiB) | Pico con arranque (MiB) |
| --- | ---: | ---: |
| AppKit con cálculo duplicado | 148,74 | 339,92 |
| AppKit sin cálculo duplicado | 147,08 | 359,52 |
| egui con el binario nuevo | 113,88 | 317,35 |

Solo una pareja nativa completa y una pasada de referencia cumplieron el criterio. La mediana nativa bajó 1,66 MiB y el pico subió 19,60 MiB. La variación entre ejecuciones impide afirmar que el ahorro sea estable. La referencia egui conserva la huella más baja. Son mediciones de la demo en desarrollo y no permiten comparar el consumo de la aplicación instalada con WhatsApp Desktop.

Durante el recorrido de 140 desplazamientos, ambas versiones terminaron con 300 filas y la misma posición. El tiempo de CPU del proceso, medido con `ps -o time`, pasó de 5,29 a 5,38 s durante recorridos de 9,35 y 9,25 s. La huella física tras estabilizarse pasó de 158,55 a 154,13 MiB. Una pasada por versión resulta insuficiente para atribuir una mejora de CPU.

Con `history-date` las capturas situaron el mensaje 46 en el mismo lugar. La prueba de cambio de tamaño conservó el final del chat y el menú Swift mostró ocho entradas. La prueba de interfaz sin ventana comprueba que el historial nativo deja vacía la caché de alturas y que egui la vuelve a crear al recuperar el control.

### Historial de texto en Swift y AppKit

El binario con `swift` utiliza un único `NSTextView` para la ventana de mensajes de Rust. `swift/HistoryABI.h` describe los datos que se prestan durante cada llamada. El texto, la selección, la copia, los gestos y el desplazamiento pertenecen a Swift. Los controles flotantes usan el material del sistema en macOS 26. El difuminado de los extremos se calcula sobre dos franjas con Accelerate. El binario sin Swift conserva `history.m`.

La selección con casillas, intervalos y arrastre utiliza AppKit. Se conserva el documento durante la selección, las búsquedas, los menús y los diálogos en chats compatibles. Las áreas superpuestas de egui comparten el mismo recorte visual y de eventos en Swift. La barra de selección, el panel de resultados y los diálogos todavía dependen de la ventana anterior. La activación sigue siendo experimental hasta la revisión visual.

### Medios y selección en la conversación

`history-clips` añade una foto con movimiento, un sticker con sonido y una nota de vídeo al chat sintético. `FS_WHATS_NATIVE_HISTORY_TEST=note` reproduce y pausa la nota. Revisar también `history-clips,select`, `history-clips,shortcuts` y `history-search`. Confirmar que el foco y los clics pertenecen al panel visible y que al volver se conserva el mensaje de referencia.

Medición local del 20 de diciembre de 2026, durante la migración, antes del ajuste final del color de selección. Mismo binario de desarrollo con `demo,swift`, escena `history-clips`, ventana de 1096 × 781 puntos, un ensayo por motor, tres verificaciones de primer plano correctas. Mediana de las últimas 24 muestras de huella física y pico incluido el arranque.

| Historial | Reposo (MiB) | Pico (MiB) |
| --- | ---: | ---: |
| egui | 132,69 | 330,50 |
| Swift y AppKit | 143,31 | 391,88 |

Después de separar el recorte de los paneles del difuminado del historial, se repitió la comparación en primer plano con el mismo binario para ambos ensayos de la nueva ronda.

| Historial | Reposo (MiB) | Pico (MiB) |
| --- | ---: | ---: |
| egui | 121,31 | 326,89 |
| Swift y AppKit | 157,94 | 400,10 |

La diferencia en reposo fue de +10,63 MiB en la ronda intermedia y +36,63 MiB en la final. La CPU en reposo redondeó a 0,0 % en ambas. Las primeras pruebas (120,91 y 155,86 MiB) perdieron el primer plano. La variación entre ensayos impide atribuir la diferencia a un control concreto. El ejecutable aún incluye los dos motores. Queda por medir el cliente final.

Para comprobar el contrato sin abrir una ventana visible, usar el siguiente ensayo con datos ficticios y un portapapeles privado.

```sh
scripts/with-build sh -ec '
  swiftc -target arm64-apple-macos14.0 -module-cache-path "$FS_WHATS_WORK/modules" \
    -import-objc-header swift/HistoryABI.h swift/Workspace.swift swift/History.swift swift/HistoryChoices.swift swift/HistorySharedCard.swift swift/HistoryCarousel.swift swift/HistoryText.swift \
    swift/HistoryOverlay.swift swift/HistoryFrost.swift swift/HistoryMedia.swift swift/HistoryPanel.swift swift/HistoryAlbum.swift swift/HistoryMotion.swift swift/PhotoViewer.swift tests/HistoryTests.swift -o "$FS_WHATS_WORK/ht"
  HOME="$FS_WHATS_WORK" CFFIXED_USER_HOME="$FS_WHATS_WORK" "$FS_WHATS_WORK/ht"
'
```

El ensayo cubre copia entre mensajes, emojis, saltos de línea, los límites de las burbujas, saltos a mensajes y por página, cambios de ancho, carga de filas anteriores, cambio de ventana de mensajes, llegada de mensajes y retirada de la vista. Para probar la demo del README, usar `FS_WHATS_NATIVE_HISTORY_TEST` con `scroll`, `resize` o `menu`.

En `history-date`, las capturas de ambas vistas situaron el mensaje 46 a la misma altura. En `history-spike` el menú mostró ocho opciones y la vista permaneció al final al estrechar y restaurar la ventana. Durante el ensayo de 140 desplazamientos ambas vistas mantuvieron 300 filas. La huella física tras estabilizarse fue de 151,69 MiB en Objective-C y 152,70 MiB en Swift. Se registraron 4,64 y 5,49 s de CPU de proceso respectivamente. Swift aún estaba arrancando al tomar la primera muestra y el desplazamiento automático terminó en ventanas de mensajes distintas. Estos tiempos no permiten concluir cuál consume menos CPU.

La ronda final de `scripts/demo-memory.py` usó la demo en primer plano, 5.000 mensajes, 1096 × 781 puntos, perfil de desarrollo con `demo,swift` y sin capturas simultáneas.

| Historial | Mediana en reposo (MiB) | Pico con arranque (MiB) |
| --- | ---: | ---: |
| AppKit en Objective-C (`5b75399`) | 131,10 | 332,05 |
| AppKit en Swift | 141,10 | 334,10 |
| egui con el binario nuevo | 124,80 | 319,44 |

En esa ronda Swift usó 16,30 MiB más que egui. En dos rondas previas sin capturas, antes del último ajuste de saltos de línea y liberación de objetos temporales, Objective-C midió 145,03 y 144,86 MiB y Swift midió 141,31 y 141,20 MiB. La diferencia cambia de signo entre pasadas. Falta medir el cliente cuando desaparezca el motor de interfaz anterior.

### Formato, enlaces y menciones en el historial

Con `swift` y `FS_WHATS_NATIVE_HISTORY=1`, Rust interpreta únicamente las filas de la ventana solicitada. Reutiliza `core/src/markup.rs` y resuelve las menciones con los nombres de la cuenta activa. Envía a AppKit los fragmentos en orden de lectura. Esto evita convertir posiciones de bytes a índices UTF-16 cuando hay emojis antes de un enlace. Los mensajes sin estilos siguen usando una cadena por cuerpo.

Swift muestra negrita, cursiva, tachado, monoespaciado, citas de texto, listas y menciones. Los destinos se conservan en Rust. Al hacer clic, Rust busca el enlace en las filas de la cuenta y el chat actuales. Los números ofrecen iniciar un mensaje o copiar el número. La copia de una selección y la del menú conservan el texto visible.

La escena `--demo-page history-rich` incluye 5.000 mensajes ficticios y ocho ejemplos al final. Las pruebas comprueban enlaces distintos en la misma burbuja, el clic después de un emoji, la copia de correo y teléfono, el nombre de una mención y el descarte de eventos al cambiar de cuenta. Los reenvíos siguen en egui.

En la escena `history-rich` con ventana de 1096 × 781 puntos y perfil de desarrollo, el binario anterior al cambio dibujó las burbujas en egui. Con captura midió 126,64 MiB frente a 133,67 MiB del primer ensayo Swift. Sin captura, la pasada final midió 124,27 MiB en egui y 146,13 MiB en Swift. Los picos con arranque fueron 319,00 y 345,92 MiB. Seis muestras finales de CPU dieron medias de 2,62 % y 0,00 % respectivamente. Las ventanas no conservaron el primer plano en las tres comprobaciones. No se puede atribuir con precisión la diferencia a la implementación.

### Adjuntos individuales y visor

La escena `history-media` añade dos fotos, un vídeo, una vista previa de enlace, un documento y una nota de voz a la conversación larga. TextKit coloca los adjuntos junto al texto en el mismo orden que Rust. ImageIO reduce las fotos visibles en una cola de dos tareas. Al dejar la zona visible se cancela el trabajo pendiente y se libera la imagen decodificada. Las acciones se validan en la cuenta, conversación y versión del mensaje actuales. La reproducción de audio actualiza el progreso sin reconstruir las filas.

El visor de fotos, los stickers ampliados y el editor cubren toda la ventana. Mientras estén abiertos se ocultan los controles nativos del chat. Para repetir la prueba se puede abrir `history-media` con `FS_WHATS_NATIVE_HISTORY_TEST=viewer` y volver al chat con Escape. El apartado de la galería describe cómo probar vídeos y fotos con movimiento en AppKit.

En la comparación con `history-media`, el mismo binario de desarrollo y la ventana de 1096 × 781 en primer plano durante los tres controles, la huella física mediana fue de 138,60 MiB con egui y 146,50 MiB con Swift (+7,91 MiB antes del redondeo). Los picos, incluido el arranque, fueron 333,45 y 398,08 MiB. Las 24 lecturas finales de CPU en reposo dieron 0,0 % en ambos casos. Es una pasada de la demo con ambos motores compilados. Falta medir una sesión real.

### Visor de fotos en Swift

Con la característica `swift`, AppKit muestra la foto local, los controles, el zoom y la tira de miniaturas. ImageIO decodifica en segundo plano y Core Animation compone la foto. Rust envía hasta 48 elementos por tanda. Solo las miniaturas visibles se decodifican. El visor conserva en Rust la identidad de la cuenta, el chat, el mensaje y la tarjeta para descartar acciones tardías. La ventana usa el modal de egui para aislar el foco durante las transiciones. La galería de AppKit también gestiona las descargas pendientes y los errores de lectura.

Para revisar la galería de AppKit, usar `--demo-page preview` con la función `demo`. Comprobar flechas, zoom, teclado, cambio de tamaño, edición y Escape. En `history-media`, comprobar que al abrir la foto desaparezcan todos los controles de la conversación y al cerrar vuelvan en su sitio. La prueba sin conexión con `FS_WHATS_NATIVE_HISTORY_TEST=viewer-back` abre la foto, verifica que el visor reciba el foco y pulsa Escape.

En la última pasada de `preview` sin capturas, con el mismo binario de desarrollo de 1096 × 781 puntos, la mediana de huella física fue de 103,28 MiB con egui y 121,89 MiB con AppKit (+18,61 MiB). Los picos con arranque fueron 320,61 y 331,55 MiB y las medias de las últimas 24 lecturas de CPU fueron 0,06 % y 1,38 %. La ventana de AppKit estuvo al frente en dos de tres controles y la de egui en ninguno. Otras pasadas variaron con los cambios de foco. Las cifras describen la demo con ambos motores compilados y no permiten aislar el coste del visor.

Se probó `viewer-back` en la ventana de la demo. La foto recibió el foco y Escape devolvió la conversación con su lista y controles. La prueba de AppKit sin ventana visible cubre además Tab, flechas, cambio de tamaño y retirada del visor. Quedan pendientes la revisión visual, VoiceOver, pantalla completa y los ajustes de accesibilidad en la Mac.

### Respuestas, reenvíos, reacciones y llamadas en el historial Swift

La escena `history-replies` añade estos cuatro casos a `history-rich`. Con `FS_WHATS_NATIVE_HISTORY=1` el historial permanece en TextKit. Rust decide el autor, el color y el texto de cada cita. En una respuesta privada conserva el resumen guardado y resuelve el salto al chat original solo al hacer clic. Swift usa adjuntos de texto para los bloques internos y conserva una única vista de historial. La última burbuja de cada grupo muestra la cola. La marca de continuación viaja con el mensaje nuevo para que el anterior conserve su identidad y la selección.

Para revisar, pulsar una cita, abrir la lista de reacciones, probar el menú contextual de las llamadas, copiar entre dos mensajes y ajustar el ancho. Las pruebas cubren también cambios de cuenta, acciones obsoletas y chats de solo lectura. La demo permite probar el menú de llamadas sin conectar al servicio.

La ventana sigue en eframe. Las notas de vídeo, los stickers con audio y otros contenidos aún pendientes pueden devolver el historial completo a egui. Quedan por verificar VoiceOver, pantalla completa y la paridad visual con el usuario.

Dos pasadas sin capturas con la ventana de 1096 × 781 y el binario de desarrollo `demo,swift`. Se midió la mediana de la huella física en las últimas 24 muestras. El pico incluye el arranque.

| Orden | Historial | Mediana MiB | Pico MiB | CPU media en reposo | Al frente en los tres controles |
| --- | --- | ---: | ---: | ---: | --- |
| 1 | egui | 123,88 | 319,83 | 0,03 % | No |
| 1 | Swift | 145,47 | 344,95 | 0,00 % | Sí |
| 2 | Swift | 143,55 | 354,88 | 0,00 % | No |
| 2 | egui | 117,72 | 322,08 | <0,01 % | No |

La diferencia observada fue de +21,59 y +25,83 MiB con Swift. El foco varió y ambos motores seguían compilados. La prueba usa datos ficticios y no estima la huella de una aplicación sin egui.

### Álbumes, stickers, GIF y vídeo en el historial Swift

Con `FS_WHATS_NATIVE_HISTORY=1` y la demo `history-motion`, TextKit presenta el álbum como una cuadrícula de dos columnas. Cada miniatura conserva el identificador de su mensaje. Rust vuelve a validar el grupo antes de guardar o descargar archivos. Si otra foto tiene una cita, un pie o reacciones propios, se separa para mantener visible esa información. Cuando llegan mensajes anteriores que completan la cuadrícula, se reconstruye la ventana de filas.

El sticker y el GIF se animan bajo el puntero si macOS permite el movimiento. ImageIO decodifica un fotograma a la vez. Los GIF en formato MP4 usan un reproductor local silenciado. Para el vídeo normal Swift toma el fotograma actual del reproductor de Rust y conserva sus controles de pausa, sonido, velocidad y posición. Mientras la conversación usa esta ruta se evita crear otra textura de egui para ese fotograma.

Para revisar, abrir cada foto, volver con Escape y cambiar el ancho de la ventana. Pasar el puntero por el astronauta y el GIF. Subir hasta el vídeo del lanzamiento, reproducirlo y pausarlo. En la demo, `FS_WHATS_NATIVE_HISTORY_TEST=motion` comprueba el avance con el ratón quieto y `viewer-back` prueba el regreso al chat. Falta la revisión visual del usuario, VoiceOver y la prueba en pantalla completa. La ventana principal sigue en eframe.

En la demo de desarrollo `demo,swift` de 1096 × 781 se alternó el orden de los motores. El historial Swift pidió 300 de 5044 filas. La tabla usa la mediana de las últimas 24 muestras de huella física y la media de CPU en reposo. El pico incluye el arranque.

| Pasada | Historial | Mediana MiB | Pico MiB | CPU media | Al frente en los tres controles |
| --- | --- | ---: | ---: | ---: | --- |
| 1 | egui | 120,10 | 329,39 | <0,01 % | Sí |
| 1 | Swift | 154,67 | 391,91 | 0,00 % | Sí |
| 2 | Swift | 142,03 | 389,24 | 0,00 % | Sí |
| 2 | egui | 120,95 | 332,81 | 0,00 % | Sí |

La diferencia de huella en reposo fue de +34,58 MiB y +21,08 MiB con Swift. Ambas compilaciones incluyen los dos motores. La segunda pasada incluye los ajustes de arranque del vídeo y detección de MP4. Las mediciones corresponden a la demo en reposo y no estiman la huella durante la reproducción o con una cuenta real.

### Galería de fotos y vídeos en AppKit

Con `--features swift`, el visor ampliado mantiene una sola vista AppKit al cambiar entre fotos, vídeos, fotos con movimiento y elementos pendientes. La compilación con Swift excluye el dibujo anterior de la galería y su efecto de cristal en egui salvo en pruebas y demos. La ventana principal todavía es de eframe. La aplicación sin la característica `swift` mantiene el visor de referencia.

Rust gestiona reproducción, sonido, posición y descargas. AppKit presenta el fotograma del mismo reproductor que usa el chat, mediante IOSurface cuando está disponible. Durante la reproducción ampliada se evita generar la textura de egui. Mientras el visor cubre la ventana se omite el dibujo de la conversación. Las acciones que cierran la galería permiten reconstruir el chat para recuperar el foco.

Con `demo,swift` y `FS_WHATS_NATIVE_HISTORY=1`, abrir `--demo-page video-expanded` o `--demo-page motion-viewer`. Probar pausa con la barra espaciadora, posición, velocidad, silencio, cambio de miniatura y regreso con Escape. Alternar entre la foto fija y su clip con el botón superior. En la demo, `FS_WHATS_NATIVE_HISTORY_TEST=viewer-motion` pausa tras el primer tramo reproducido para inspeccionar el fotograma. Comprobar en el Mac los ajustes de accesibilidad, VoiceOver y pantalla completa antes de cerrar la revisión.

En una pasada con el mismo binario de desarrollo, `video-expanded`, 1096 × 781 puntos y el historial Swift activado, se alternó `FS_WHATS_EGUI_VIEWER=0` y `1`. La mediana de las 24 muestras finales fue de 91,24 MiB con AppKit y 98,14 MiB con egui (−6,91 MiB antes del redondeo). Los picos con arranque fueron de 298,33 y 306,83 MiB. La CPU media final fue de 0,0 % en ambos casos. Ambas demos perdieron el primer plano en los tres controles finales. Estas medidas corresponden al reposo tras la reproducción con datos ficticios. No estiman la diferencia con una cuenta real ni en primer plano.

### Encuestas y botones del historial Swift

Con `demo,swift` y `FS_WHATS_NATIVE_HISTORY=1`, las encuestas y las tarjetas sin carrusel ya no obligan al chat a volver a egui. TextKit distribuye las filas y AppKit crea controles solo para las opciones visibles. Los chats cortos quedan junto al compositor. Rust valida la cuenta, la conversación, la revisión del mensaje y la disponibilidad de la acción antes de tramitar un clic. Las claves de votación, los destinos de los botones y los códigos de copia permanecen en Rust.

Probar `poll-voted`, `interactive-actions`, `interactive-media` e `interactive-list-dialog`. Comprobar el voto, los resultados, la vuelta de la lista al chat y la imagen de cabecera. Las pruebas usan datos sintéticos. Quedan pendientes la entrega real y la verificación con VoiceOver.

Medición local del 21 de diciembre de 2026 con la demo de desarrollo a 1096 × 781 puntos. Se comparó la revisión anterior con dos pasadas tras el cambio. Cada celda indica la mediana de la huella física de las últimas 24 muestras y el máximo observado desde el arranque, en MiB.

| Escena | Antes, egui | Swift 1 | Swift 2 |
| --- | ---: | ---: | ---: |
| `interactive-actions` | 119,38 / 313,64 | 134,41 / 336,92 | 144,56 / 353,83 |
| `poll-voted` | 111,07 / 316,77 | 127,25 / 340,24 | 145,64 / 332,83 |

La huella subió en las dos pasadas. Solo la referencia mantuvo el primer plano en los tres controles. La CPU media de las últimas muestras varió entre 0 y 0,27 %. El ejecutable sigue incluyendo ambos motores. Queda por medir la aplicación cuando se retire la ventana de eframe.

### Carruseles del historial Swift

La conversación con un carrusel sencillo permanece en AppKit. TextKit reserva el ancho del carrusel. Cada fila visible usa un NSScrollView horizontal y solo las tarjetas que intersectan su área visible montan controles. Las fotos se decodifican a escala con ImageIO. El desplazamiento vertical sigue en el chat. Al actualizar una imagen se conserva la posición horizontal del carrusel visible.

Rust valida la cuenta, el chat y la revisión del mensaje. Cada enlace, código, descarga y apertura de imagen se resuelve en su tarjeta de origen. Los botones de respuesta sin soporte siguen deshabilitados. Se conserva la ruta anterior para carruseles anidados o con imagen o botones propios del mensaje padre.

Se compararon las capturas de `carousel` y se revisó `carousel-pair`. Las flechas usan el material de macOS. Las pruebas de AppKit cubren las flechas, un gesto horizontal sintético, el cambio de ancho, el reemplazo del mensaje y la retirada de las vistas. Faltan la revisión visual de Daniel, el gesto con un trackpad físico, VoiceOver y una descarga real.

Medición del 21 de diciembre de 2026 con `demo,swift`, historial experimental activado, `carousel` y 1096 × 781 puntos. Una pasada por versión, con 104 muestras por ejecución y la mediana de las últimas 24 para el reposo. Ninguna mantuvo el primer plano en los tres controles.

| Historial | Reposo (MiB) | Pico con arranque (MiB) | CPU media final |
| --- | ---: | ---: | ---: |
| egui, antes | 118,08 | 325,35 | 0,00 % |
| Swift, después | 140,22 | 362,92 | 0,83 % |

Aumento observado de 22,14 MiB en reposo. Ambos ejecutables contienen todavía los dos motores.

### Historial Swift sin cambio de motor por contenido

El historial de AppKit se activa al abrir un chat en todas las compilaciones. Las pruebas sin ventana conservan el historial de referencia.

Probar `live,shared-contact` para ver el mapa, el aviso de nuevas posiciones en el teléfono, la ubicación fija y las acciones de contacto. La caducidad usa el próximo vencimiento. El mapa solo utiliza la miniatura local del mensaje. La vCard y los destinos de las acciones se resuelven en Rust. El contenido de visualización única muestra un aviso sin previsualización. Los paquetes de stickers abren el visor existente. En carruseles, el adjunto y las acciones del padre se distinguen de los de cada hijo. El protocolo entrega el contenido anidado como texto con un aviso para el teléfono.

La ventana principal todavía arranca en `eframe::run_native` en `src/main.rs`. Falta trasladar a AppKit la navegación por teclado y la accesibilidad de la lista de mensajes, completar los menús, los paneles, los diálogos, las llamadas y las pantallas de acceso y bloqueo. La prueba de aceptación final sigue siendo la ausencia de egui, eframe y winit en el árbol del ejecutable y en el código. La compilación de distribución sigue sin cambios.

Medición local del 21 de diciembre de 2026 con la demo de desarrollo, misma escena `live,shared-contact` a 1096 × 781 puntos, una pasada por versión sin capturas simultáneas. Se tomaron 104 muestras y se usó la mediana de las últimas 24. Ambas ventanas conservaron el primer plano en los tres controles.

| Historial | Huella en reposo (MiB) | Pico con arranque (MiB) |
| --- | ---: | ---: |
| egui, antes | 134,44 | 331,58 |
| Swift, después | 137,38 | 359,38 |

El incremento observado fue de 2,94 MiB en reposo y 27,80 MiB en el pico de arranque. La prueba usa datos ficticios y ambos binarios enlazan los dos motores. Se comprobaron las acciones con datos simulados, el ancho de las burbujas y la retirada de botones al abrir un diálogo. Quedan la revisión visual de Daniel, VoiceOver y la validación en una cuenta real.

### Paso 7. Teclado del historial en AppKit

Con `swift`, Control + 2 dirige el foco al historial. El monitor local de AppKit recibe las flechas, Inicio, Fin y los saltos de página solo en la ventana activa. Respeta la composición de texto y se retira al ocultar o bloquear la vista. Rust conserva el cursor por conversación, comprueba la cuenta y agrupa los álbumes. El tamaño de página sale de las filas visibles, sin contar las fechas ni el separador de mensajes sin leer.

TextKit dibuja el contorno de un punto con el color de acento. Al mover el cursor desplaza solo lo necesario para dejar la burbuja entre la cabecera y el campo de escritura. La rueda no devuelve el historial al cursor. Mayús + F10 abre el menú junto al mensaje. El mismo historial se usa junto a Llamadas y Comunidades.

Revisar con `history-spike`, `calls-chat` y `communities-chat`. Quedan la comprobación de VoiceOver con adjuntos y la revisión visual de Daniel. La ventana aún coordina el orden de Tab y los atajos de acciones en egui. Siguen pendientes los paneles, diálogos, llamadas, bloqueo, acceso y la sustitución del bucle principal de eframe. El núcleo Rust compila sin estos motores. El MCP queda para después de la retirada de egui del ejecutable.

Medición del 21 de diciembre de 2026 en Apple Silicon, compilación de desarrollo con `swift,demo`, 1096 × 781 puntos, 5.000 mensajes ficticios, Control + 2 y dos flechas arriba. Se tomaron 104 muestras por ejecución sin capturas, con la mediana de las últimas 24 y tres comprobaciones de primer plano. Se invirtió el orden en la segunda pasada.

| Pasada | Base 7252f4f (MiB) | Cambio (MiB) | Diferencia (MiB) | Pico base / cambio (MiB) |
| --- | ---: | ---: | ---: | ---: |
| Inicial, antes del ajuste de color y de las pestañas | 152,43 | 150,33 | −2,10 | 362,50 / 359,14 |
| Final | 149,80 | 150,52 | +0,72 | 359,14 / 359,77 |

La diferencia cambió de signo entre pasadas. No se demostró una reducción de memoria. En la pasada final las tres lecturas de CPU en reposo dieron 0 % en la base y entre 0 % y 0,1 % con el cambio. El envío de teclas fue idéntico en ambas versiones. La prueba mide el flujo de entrada completo, incluido cómo recibe el atajo el editor de cada versión.

### Paso 7. Retirada del visor y el formulario de etiquetas de egui

Se borraron el visor de fotos y vídeos de egui, su efecto de galería, el formulario de etiquetas y los antiguos archivos Objective-C de historial, filas de etiquetas y gestor. La compilación normal y la demo enlazan las vistas Swift. El código de pruebas de AppKit verifica los controles, el foco, los títulos largos en ambas direcciones, el zoom y el desplazamiento. Rust conserva las pruebas de acciones y borradores.

Comparación local del 21 de diciembre con `707be41` y el nuevo binario de desarrollo en Apple Silicon. Las dos versiones usan las vistas Swift en primer plano con datos ficticios y una ventana de 1096 × 781 puntos. En la pasada final se ejecutó primero la nueva versión de cada escena. Se comprobó la imagen de cada ventana a los nueve segundos. Se midió la mediana de las últimas 24 muestras de huella física a intervalos de 250 ms y la mediana de tres lecturas de CPU del proceso.

| Escena | Huella anterior → nueva (MiB) | Cambio (MiB) | Pico anterior → nuevo (MiB) | CPU anterior → nueva |
| --- | ---: | ---: | ---: | ---: |
| Visor de fotos | 107,17 → 108,74 | +1,57 | 311,19 → 313,95 | 0,0 % → 0,3 % |
| Chat con filtros y etiquetas | 152,70 → 138,10 | −14,60 | 403,33 → 376,97 | 0,0 % → 0,0 % |

Una pasada comparable por escena. En un ensayo previo las capturas mostraban posiciones distintas del historial y el visor ya cerrado en una ventana. Se repitió la comparación con las capturas de la misma ejecución. Las cifras no permiten extrapolar el consumo de una cuenta real.

En el binario de demo, `nm` pasó de 217 símbolos que contenían `image_preview6legacy` y 93 que contenían `ui6labels7manager` a cero en ambos casos. Esto comprueba la retirada de esas dos implementaciones. El host aún enlaza egui.

### Paso 7. Menú contextual de la lista de chats en AppKit

Un clic derecho conserva la tabla nativa y abre un solo árbol de menús. Swift recibe filas traducidas con iconos, marcas, colores e índices de padre. Rust retiene la cuenta, el chat y las acciones. Una selección se consume una sola vez. El submenú de etiquetas vuelve a consultar la pertenencia actual antes de modificarla. Las pruebas incluyen editar las etiquetas de un chat distinto al abierto y conservar las demás.

Se comprobó en la demo `label-chips` que al apuntar a Labels se mantuvo el menú de 199 × 357 puntos y apareció al lado su submenú de 144 × 189. Accesibilidad informó de cinco etiquetas. Work y Follow up tenían marca, Family, Friends y Travel estaban libres. Crear y gestionar quedaron aparte. El recorrido automático sin ventana muestra el filtro Follow up porque la navegación del menú ocurre en el bucle de AppKit.

Medición local del 21 de diciembre en Apple Silicon. Binarios de desarrollo con los mismos datos ficticios en una ventana de 1096 × 781 puntos, clic derecho en la primera fila. Mediana de 12 muestras de huella física a intervalos de 250 ms con el menú principal abierto y tres lecturas de CPU por ejecución. Se descartan las ejecuciones que perdieron el primer plano.

| Orden | Anterior `e9ae3fc` (MiB) | Swift (MiB) | CPU anterior → nueva |
| --- | ---: | ---: | ---: |
| Anterior, Swift | 337,67 | 142,10 | 2,2 % → 0,3 % |
| Swift, anterior | 335,81 | 152,89 | 1,5 % → 0,0 % |

Son muestras breves de la apertura de este menú en la demo. La huella de arranque varía y no se puede extrapolar el ahorro al resto de la aplicación. El ejecutable de desarrollo dejó de incluir los símbolos de `ui::chats::context_menu` y `ui::labels::legacy_menu`. El host sigue enlazando egui, eframe y winit.
