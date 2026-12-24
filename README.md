# agentctx

CLI universal y app de escritorio nativa en Rust (`egui`/`eframe`) para exportar, convertir, cifrar E2E, remapear y sincronizar sesiones de chat y configuraciones de proyectos entre **Antigravity**, **Claude Code** y **OpenAI Codex**.

## Capacidades

- **Interfaz visual nativa (`agentctx ui` / `agentctx-gui`):**
  - Explorador de sesiones unificado (`Antigravity`, `Claude Code`, `Codex`) con filtro y búsqueda.
  - Migración directa en 1 clic con detección en vivo de apps abiertas (`Codex Desktop` / `Antigravity`).
  - Vista previa limpia del historial de chat antes de migrar.
  - Exportación/importación y `push`/`pull` Git con **cifrado E2E (XChaCha20-Poly1305 + Argon2id)**.
- **Lectura (`export` / `list`):**
  - **Antigravity:** `brain/<id>/.system_generated/logs/transcript.jsonl`, `conversation_summaries.db`, `conversations/<id>.db`/`.pb`, `GEMINI.md`, `.agents/rules/`, `.agents/skills/`, `mcp_config.json`.
  - **Claude Code:** `~/.claude/projects/<slug>/<id>.jsonl`, `CLAUDE.md`, `.claude/rules/`, `.claude/skills/`, `.mcp.json`.
  - **Codex:** `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`, `state_5.sqlite`, `session_index.jsonl`, `AGENTS.md`, `.codex/skills/`, `.codex/config.toml`.
- **Escritura nativa / portable (`import` / `migrate`):**
  - **Hacia Claude Code:** genera `.jsonl` + `custom-title`, `sessions-index.json` y `~/.claude/history.jsonl` listo para `claude --resume <id>`.
  - **Hacia Codex:** genera `rollout-*.jsonl` y registra el hilo en `state_5.sqlite`, `thread_history_1.sqlite` y `session_index.jsonl` (aparece directo en Codex Desktop y `codex resume <id>`).
  - **Hacia Antigravity:**
    - *Antigravity → Antigravity:* restaura sesión nativa (`conversations/`, `brain/`, `conversation_summaries.db`).
    - *Claude / Codex → Antigravity:* genera `.agents/rules/imported-handoff.md` con resumen + últimos turnos reales para cargar contexto automático sin gastar turnos leyendo archivos.
- **Seguridad y portabilidad:**
  - *Secret Scrubber* automático para redactar API keys y tokens antes de empaquetar.
  - Cifrado E2E opcional (`--encrypt` / `--password` o `AGENTCTX_PASSWORD`).
  - Remapeo de rutas entre PCs y sistemas operativos.

## Instalación local

```bash
cargo install --path .
```

Instala tanto `agentctx` (CLI + `agentctx ui`) como `agentctx-gui` (ventana de escritorio directa sin terminal).

## Ejemplos de uso (CLI)

```bash
# Abrir interfaz gráfica de escritorio
agentctx ui

# Listar sesiones locales detectadas
agentctx list

# Exportar cifrado E2E
agentctx export --from antigravity --compact --encrypt --out mi-contexto.ctx.tar.gz

# Inspeccionar e importar un paquete cifrado
agentctx inspect mi-contexto.ctx.tar.gz
agentctx import mi-contexto.ctx.tar.gz --to codex --project C:\dev\mi-proyecto

# Migrar en un solo paso en la misma PC
agentctx migrate --from antigravity --to codex --compact

# Flujo tipo Git cifrado E2E entre PCs
agentctx push --from antigravity --repo ~/ctx-sync-repo --name mi-app --compact --encrypt
agentctx pull --to antigravity --repo ~/ctx-sync-repo --name mi-app --project ~/dev/mi-app
```
