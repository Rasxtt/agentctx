# Arquitectura

Cada agente guarda sus sesiones a su manera. agentctx las convierte a un modelo común y, desde ahí, al formato del destino. Así, añadir un agente requiere un adaptador y no una conversión por cada pareja.

```mermaid
flowchart LR
    A[Antigravity] --> L[Adaptador de lectura]
    B[Claude Code] --> L
    C[Codex] --> L
    L --> M[Modelo común]
    M --> S[Ocultar secretos]
    S --> P[Paquete .ctx.tar.gz]
    P --> R[Adaptar rutas]
    R --> E[Adaptador de escritura]
    E --> D[Agente de destino]
```

## Organización del código

| Ruta | Responsabilidad |
| --- | --- |
| `src/main.rs` | Comandos de la terminal |
| `src/bin/agentctx_gui.rs` | Programa que abre la ventana directamente |
| `src/ui/` | Aplicación de escritorio, con `egui` |
| `src/service.rs` | Operaciones que comparten la terminal y la ventana |
| `src/ir.rs` | Modelo común de sesiones, configuración y manifiesto |
| `src/adapters/` | Lectura y escritura de cada agente y de la configuración del proyecto |
| `src/bundle.rs` | Crear, leer y adaptar paquetes |
| `src/crypto.rs` | Cifrado con contraseña |
| `src/scrubber.rs` | Ocultación de secretos y cambio de rutas |
| `src/handoff.rs` | Resumen de la sesión para el agente de destino |
| `src/sync.rs`, `src/git.rs` | Sincronización por Git y estado del repositorio |
| `src/update.rs` | Búsqueda, comprobación e instalación de versiones nuevas |
| `tests/` | Pruebas de integración |

La terminal y la ventana no contienen lógica propia de migración: ambas llaman a `service.rs`.

## Archivos de cada agente

### Datos de sesiones

| Agente | Lee | Escribe |
| --- | --- | --- |
| Antigravity | `brain/<id>/`, `conversations/<id>.db` o `.pb`, `conversation_summaries.db` | Los mismos, si el paquete viene de Antigravity. Siempre, `.agents/rules/imported-handoff.md` y `.agents/context/` en el proyecto |
| Claude Code | `projects/<proyecto>/<id>.jsonl` | Un `.jsonl` nuevo, `sessions-index.json` y `history.jsonl` |
| Codex | `sessions/**/rollout-*.jsonl`, `session_index.jsonl`, `state_5.sqlite` | Un `rollout-*.jsonl` nuevo y `session_index.jsonl`. Si existen, también `state_5.sqlite` y `thread_history_1.sqlite` |

Las rutas son relativas a la carpeta de datos de cada agente, salvo las de `.agents/`.

### Configuración del proyecto

| Agente | Reglas | Skills | Servidores MCP |
| --- | --- | --- | --- |
| Antigravity | `GEMINI.md`, `AGENTS.md`, `.agents/rules/` | `.agents/skills/` | `mcp_config.json`, `.agents/mcp_config.json` |
| Claude Code | `CLAUDE.md`, `AGENTS.md`, `.claude/rules/` | `.claude/skills/` | `.mcp.json` |
| Codex | `AGENTS.md`, `CLAUDE.md`, `.codex/rules/` | `.codex/skills/` | `.codex/config.toml` |

Al importar, las reglas se unen en el archivo principal del destino. Los valores de las variables de entorno de los servidores MCP no viajan en el paquete: hay que definirlos en el equipo de destino.

## Copias de seguridad

Antes de modificar los índices SQLite de Codex o Antigravity, agentctx guarda una copia `.bak` a su lado. Cada operación reemplaza la copia anterior.

Lo que se reemplaza con `--force` también conserva una copia:

- La configuración del proyecto, en `<archivo>.agentctx-bak`, con un número al final si ya hay otra.
- Las conversaciones de Antigravity, en `agentctx-backups/<fecha>/` dentro de su carpeta de datos.

## Actualizaciones

La ventana consulta la última versión publicada en GitHub; los borradores y las versiones preliminares se ignoran. El archivo de cada sistema se busca por su nombre, así que los nombres que generan los scripts de `packaging/` no deben cambiar.

| Sistema | Cómo se instala |
| --- | --- |
| Windows | Ejecuta el instalador en modo silencioso, que reemplaza los archivos y vuelve a abrir la aplicación |
| macOS | Sustituye `AgentCTX.app` por la de la imagen de disco y conserva la anterior si algo falla |
| Debian y Ubuntu | Instala el paquete con `apt-get`, con permisos pedidos mediante `pkexec` |

Para ensayarlo, las compilaciones de depuración aceptan en `AGENTCTX_TEST_UPDATE_API` la dirección de un servidor local que responda como la API de GitHub.

## Añadir un agente

1. Añade una variante a `AgentKind` en `src/ir.rs` y su carpeta a `AgentHomes`.
2. Crea `src/adapters/<agente>.rs` con las funciones para listar, leer y escribir sesiones.
3. Conéctalo en `src/service.rs` y en `src/adapters/project_config.rs`.
4. Añade una prueba de ida y vuelta en `tests/integration_tests.rs`.
