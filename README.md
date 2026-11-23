# agentctx

CLI universal en Rust para exportar, convertir, remapear y sincronizar sesiones de chat y configuraciones de proyectos entre **Antigravity**, **Claude Code** y **OpenAI Codex**.

## Capacidades (V1)

- **Lectura (`export` / `list`):**
  - **Antigravity:** `~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl`, artefactos `.md`, `GEMINI.md`, `.agents/rules/`, `.agents/skills/`, `mcp_config.json`.
  - **Claude Code:** `~/.claude/projects/<slug>/<id>.jsonl`, `CLAUDE.md`, `.claude/rules/`, `.claude/skills/`, `.mcp.json`.
  - **Codex:** `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`, `AGENTS.md`, `.codex/skills/`, `.codex/config.toml`.
- **Escritura nativa / portable (`import` / `migrate`):**
  - **Hacia Claude Code:** genera un `.jsonl` válido listo para `claude --resume <id>` + `CLAUDE.md` / `.claude/skills/` / `.mcp.json`.
  - **Hacia Codex:** genera un `rollout-*.jsonl` válido listo para `codex resume <id>` + `AGENTS.md` / `.codex/skills/` / `.codex/config.toml`.
  - **Hacia Antigravity:** importa reglas, skills y archivos de contexto en `.agents/context/` + `GEMINI.md` para retomar con `@` sin corromper archivos binarios `.pb`.
- **Seguridad y portabilidad:**
  - *Secret Scrubber* automático para redactar API keys y tokens antes de empaquetar.
  - Remapeo de rutas entre PCs y sistemas operativos.
  - Verificación de rama y commit de Git (`manifest.json`).
  - Flujo `push` / `pull` respaldado por un repositorio Git privado.

## Instalación local

```bash
cargo install --path .
```

## Ejemplos de uso

```bash
# Listar sesiones locales detectadas
agentctx list

# Exportar la última sesión de Antigravity de este proyecto a un paquete portátil
agentctx export --from antigravity --compact --out mi-contexto.ctx.tar.gz

# Inspeccionar un paquete antes de importarlo
agentctx inspect mi-contexto.ctx.tar.gz

# Importar en otra PC directamente a Claude Code o Codex
agentctx import mi-contexto.ctx.tar.gz --to codex --project C:\dev\mi-proyecto

# Migrar en un solo paso en la misma PC (ej. Antigravity -> Claude Code)
agentctx migrate --from antigravity --to claude --compact

# Flujo tipo Git entre PCs usando un repo privado local/remoto
agentctx push --from antigravity --repo ~/ctx-sync-repo --name mi-app --compact
agentctx pull --to codex --repo ~/ctx-sync-repo --name mi-app --project ~/dev/mi-app
```
