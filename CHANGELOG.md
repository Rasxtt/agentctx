# Historial de cambios

El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y las versiones, [SemVer](https://semver.org/lang/es/).

## [Sin publicar]

Contenido previsto para la primera versión, 0.1.0.

### Añadido

- Exportación, importación y migración de sesiones entre Antigravity, Claude Code y Codex.
- Aplicación de escritorio, con `agentctx ui` o `agentctx-gui`.
- Instaladores para Windows, macOS, Debian y Ubuntu.
- Aviso de versión nueva al abrir la ventana, con actualización en un clic.
- Restauración nativa de conversaciones de Antigravity entre equipos.
- Sincronización de paquetes por Git con `push` y `pull`.
- Cifrado opcional con XChaCha20-Poly1305 y Argon2id.
- Ocultación de claves, tokens y contraseñas en formatos conocidos.
- Adaptación de rutas entre equipos y sistemas operativos.
- Variables `AGENTCTX_HOME` y `AGENTCTX_*_DIR` para cambiar las carpetas de datos.
- Licencia MIT y documentación del proyecto.

### Corregido

- Compilación en Linux.
- Rechazo de los paquetes que intentan escribir fuera del proyecto.
- Archivos originales de Antigravity excluidos de los paquetes sin cifrar.
- Primer envío y sincronización entre dos equipos con `push` y `pull`.
