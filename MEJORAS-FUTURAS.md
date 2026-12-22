# Mejoras futuras

Ideas acordadas que quedan fuera de la versión en curso. Cada una se hace en su propio commit, con sus tests y su prueba en el demo.

## Responder desde la notificación

Escribir la respuesta en la propia notificación de macOS, sin abrir la app.

- **Por qué no está hoy:** las notificaciones salen por la librería externa `fastframe-notifications` (repositorio `crmne/fastframe`, MIT, fijada en `Cargo.toml` con un tag). Soporta botones de acción, pero no la acción con campo de texto, y su evento `Action` trae solo el id del botón.
- **No se puede resolver solo dentro de FS Whats:** macOS admite un único delegado de notificaciones y ya lo tiene esa librería.
- **Camino elegido:** copiar solo `fastframe-notifications` al repo y enlazarla con un `[patch]` local. Conservar su aviso de copyright (`Copyright (c) 2026 Carmine Paolino`).
- **Qué agregar a la librería:** una acción `UNTextInputNotificationAction` y un evento que traiga el texto escrito.
- **Qué hacer en FS Whats:** enviar el texto al chat y a la cuenta que trae la notificación, por el camino normal de envío.
- **Reglas que se mantienen, por seguridad:**
  - Sin campo de respuesta con el bloqueo de la app activo ni en chats bloqueados.
  - Nunca registrar el texto en los logs.
  - Es una persona escribiendo a mano. No es automatización.
- **Sin comprobar todavía:** si el texto llega bien con la app oculta en la bandeja, y cuánto trabajo lleva el cambio en la librería.

## Botón de descarga en los adjuntos

La flecha de descarga que WhatsApp pone en un adjunto recibido, para guardarlo directo en Descargas. Primero hay que ver qué hace hoy la flecha existente y si el archivo pasa por la caché.

## Limpieza que queda de otras plataformas

Acoplada a librerías externas, por eso no se tocó en la limpieza de Windows y Linux:

- La plantilla y el soporte de Omarchy en `theme.rs`.
- El ajuste de barra de título propia (`custom_titlebar`) y su código de dibujo.
- `xdg-activation` y detalles de KDE en `notify.rs`.
- Los directorios de empaquetado de Linux y Windows, y las partes de CI y de `native-packages.yaml` que los usan.

## Para revisar

- Un test de la demo que falló una vez en `test --all-features` y no se identificó. Puede ser uno de los tests de la demo sensibles a la carga de la máquina.
- La búsqueda de fuentes de `bidi.rs` todavía incluye rutas de Linux y Windows, usadas solo en tests.

## Encuadre centrado y Retrato en videollamadas

Añadir al menú de la cámara un acceso a los efectos de video de macOS cuando la cámara local esté activa. Usar el panel de AVFoundation para que el usuario pueda elegir Encuadre centrado y Retrato según la cámara disponible. Evitar una segunda sesión de captura y el procesamiento de rostros dentro de FS Whats.

Comprobar la cámara integrada y Cámara de Continuidad. Comparar CPU y memoria con cada efecto activado y desactivado, y verificar que al colgar se liberen los recursos.

## Etiquetas locales nativas

Las etiquetas locales ya existen (heredadas: `src/archive/labels.rs`, `src/ui/labels.rs`): nombre y color, clic derecho en un chat, fila de chips que filtra la lista y un gestor. Son solo de este Mac, no de WhatsApp Business. Falta volverlas nativas, sin moverlas al rail.

- **Chips de etiqueta** en AppKit, con nombre, punto del color y contador de no leídos.
- **Menu Etiquetas** del clic derecho nativo, con puntos de color y marcadas.
- **Gestor** con el selector de color del sistema (colores del Finder y personalizado) en lugar de los 10 colores fijos.
- **Puntos de color en cada fila** de la lista nativa, con tope de 3 y un "+N", y el nombre de la etiqueta al pasar el cursor (tooltip nativo).
- **Por decidir:** filtrar por varias etiquetas a la vez (y/o) o por una sola.
