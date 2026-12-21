# FS Whats · Migración a AppKit por componente

La referencia es la interfaz completa de FS Whats en egui y Metal de `ae4e379`. La aplicación y la demo sin conexión vuelven a compartir esa interfaz. El prototipo independiente quedó archivado en Git en `df2f7a4`.

## Revisión por fase

1. Identificar el control, su código original y los estados que debe conservar. Registrar una referencia con datos ficticios antes de modificarlo.
2. Sustituir los controles relacionados en la pantalla existente. Conservar el modelo de Rust, el foco, los atajos, los eventos, los estilos y la disposición del resto de la pantalla.
3. Repetir la misma prueba con la misma compilación de desarrollo o de distribución, tamaño de ventana y datos. Documentar diferencias visuales, funcionales y de memoria.
4. Si hay regresiones, corregirlas o conservar el control original. Cerrar el cambio en un commit independiente antes de pasar al siguiente.

5. Dejar abierta la demo para revisión de Daniel. Indicar qué cambió, la huella antes y después y la diferencia. Agrupar la revisión visual por fase. Si Daniel autoriza varias fases, comprobar cada una y dejar abierta la demo conjunta. Respetar el material del sistema y sus ajustes de transparencia.

### Primer candidato para comparar

El campo de búsqueda de la lista de chats, limitado a esa ubicación. La referencia es [widgets::search_field](src/ui/widgets.rs) y su uso en [chats.rs](src/ui/chats.rs). Conservar los 34 puntos de alto, la lupa de 16 puntos, el texto de 14 puntos y el fondo plano con tinte del 8 % en reposo y del 14 % con foco. Verificar el borrado, la escritura con acentos, el pegado, Escape, ⇧⌘F y el retorno del foco. Con una conversación abierta, ⌘F debe seguir abriendo la búsqueda en el chat. La lista de resultados, los filtros, la barra lateral y la búsqueda interna quedan fuera de esta sustitución.

## Registro del prototipo retirado

La comparación del 17 de diciembre de 2026 describe la demo de `0965d04` y los ajustes de `df2f7a4`. Las diferencias de la última columna corresponden a ese experimento.

## Diferencia de arquitectura

En el prototipo, la opción `--demo-appkit` abría una ruta independiente. El adaptador `src/demo/appkit.rs` prestaba datos de prueba en modo lectura. La interfaz en `src/macos/conversations.m` mantenía su propia selección, filtros, borradores y envíos de prueba. Mostrar los mismos contactos no garantizaba que una acción ejecutara la lógica de [App](src/app.rs).

La migración debe conservar el ciclo de acciones, comandos y eventos existente, con el estado de cada cuenta separado. El primer paso es conectar una superficie a ese ciclo y comparar sus transiciones con la original. Una acción simulada solo prueba la presentación.

## Comparación por superficie

| Zona | Comportamiento de referencia | Diferencia observada en AppKit |
| --- | --- | --- |
| Ventana y material | [macos.rs](src/macos.rs), [theme.rs](src/theme.rs) y [HistoryFrost.swift](swift/HistoryFrost.swift) combinan material de ventana, paleta y desenfoque local. La ventana se puede arrastrar sin desplazar mensajes. | Hay cristal en los controles. El material lateral y el difuminado en los bordes son cambios locales. Queda comprobar el resultado en directo, el arrastre, pantalla completa, cambio de foco y ajustes del sistema. |
| Navegación izquierda | [rail.rs](src/ui/rail.rs) y [chats.rs](src/ui/chats.rs) mantienen iconos y avatares al contraer. Destacados muestra mensajes destacados. El avatar propio abre las cuentas. | El panel se oculta entero. El botón local lo recupera, pero falta el modo compacto. La estrella filtra chats favoritos. El avatar es decorativo. Llamadas, estados, comunidades, archivados y ajustes muestran avisos. |
| Ventana estrecha | El modo de ventana estrecha se eliminó: el mínimo es de 720 pt, también en la demo. | Sin diferencia. |
| Lista y búsqueda global | [chats.rs](src/ui/chats.rs), [keys.rs](src/ui/keys.rs) y [app.rs](src/app.rs) gestionan filtros, selección, búsqueda de chats y mensajes, y nuevo chat. | Se filtran título y último resumen de la muestra. Nuevo chat enfoca ese filtro. Faltan resultados del archivo y el flujo de nuevo chat. El campo plano y los ajustes de tipografía son locales. |
| Encabezado | [conversation.rs](src/ui/conversation.rs) muestra nombre, estado o miembros. Abre información, notas, multimedia, búsqueda, llamadas y menú. Las acciones que no caben pasan al menú. | El nombre carece del subtítulo y de la acción de perfil. Solo la lupa tiene una acción de búsqueda. Al reducir el ancho se ocultan botones sin ofrecer sus acciones en Más. |
| Paneles derechos | [pane.rs](src/ui/pane.rs), [info.rs](src/ui/info.rs) y [app.rs](src/app.rs) coordinan perfil, multimedia, notas y búsqueda. Se conserva el ancho y se adapta la presentación al espacio. | No hay paneles equivalentes. Tampoco están las transiciones de entrada y salida, la exclusión entre paneles ni la restauración del foco. |
| Búsqueda dentro del chat | ⌘F busca en la conversación abierta. Sin chat busca en la lista. ⇧⌘F enfoca la búsqueda global. Hay resultados ordenados, fecha opcional, flechas, Intro, salto al mensaje y Escape por niveles. | ⌘F siempre enfoca la lista. La lupa abre una ventana emergente que recorre resúmenes y salta a una coincidencia. Falta la lista de resultados. |
| Historial | [conversation.rs](src/ui/conversation.rs) y [widgets.rs](src/ui/widgets.rs) muestran autores, citas, formato, enlaces, reacciones, separadores, estados y acciones por mensaje. | Se comparte la detección de grupos, pero quedan resúmenes planos, marcas de lectura simuladas y fotos de prueba. Faltan selección, acciones contextuales, historial anterior y posición de lectura equivalente. |
| Escritura | [conversation.rs](src/ui/conversation.rs) y [keys.rs](src/ui/keys.rs) coordinan borradores, respuesta, edición, formato, menciones, emojis, saltos de línea, adjuntos y voz. | Se escribe en un campo nativo y se insertan burbujas locales. Hay un selector de caracteres del sistema. Adjuntar y grabar muestran avisos. Falta validar IME, pegado, atajos, saltos de línea y persistencia al cambiar de chat o cuenta. |
| Multimedia y notas | [info.rs](src/ui/info.rs), [image_preview.rs](src/ui/image_preview.rs), [image_editor.rs](src/ui/image_editor.rs) y [app.rs](src/app.rs) gestionan tipos, búsqueda, galería, edición y notas privadas. | La demo dibuja fotos sin los flujos de abrir, navegar, editar, reenviar o guardar notas. |
| Funciones de la aplicación | [mod.rs](src/ui/mod.rs) integra acceso, bloqueo, cuentas, llamadas, ajustes, diálogos, avisos y estados de conexión. | La demo aislada no cubre esos flujos. No se ha validado la integración con menús, notificaciones ni ventanas auxiliares. |

## Pruebas que faltan antes de sustituir cada zona

1. Abrir ambas interfaces con los mismos datos ficticios, tamaño, apariencia y posición de desplazamiento. Comparar también ventana estrecha, pantalla completa, movimiento reducido y transparencia reducida.
2. Repetir cada flujo con ratón y teclado. Comprobar apertura, cierre, cambio de chat, vuelta atrás, foco, borrador, selección y desplazamiento. Incluir clics rápidos durante las animaciones.
3. Confirmar que los controles alcanzan la misma acción de Rust y procesan el resultado, incluidos error, cancelación y estado vacío. Mantener las pruebas sin envíos reales y sin consultar archivos personales.
4. Medir memoria física, picos y CPU en reposo y durante el mismo recorrido. Separar el coste de abrir una superficie del consumo que queda después de cerrarla. Las cifras de una demo de solo lectura no demuestran ahorro en la aplicación completa.

## Evidencia y límites

Se revisaron los caminos de código anteriores y se probó el componente AppKit con datos ficticios. En una ventana de 1096 pt el chat pasó de 743 a 1096 pt al ocultar la columna y volvió a 743 pt al pulsar el botón de restauración después de la animación. Un ensayo más rápido no restauró la lista de forma fiable. Hace falta resolver ese caso y conservar la navegación compacta original.

La captura interna permite revisar geometría, pero no acredita la transparencia final del compositor de macOS. No se modificaron las preferencias del sistema. No se hizo una prueba integral de la cuenta real ni una comparación de consumo con funciones equivalentes.
