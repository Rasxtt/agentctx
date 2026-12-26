# Formato de paquete `.ctx.tar.gz`

Versión del esquema: **1.0**. La implementación de referencia está en [`src/bundle.rs`](../src/bundle.rs), [`src/ir.rs`](../src/ir.rs) y [`src/crypto.rs`](../src/crypto.rs).

## Contenido

Un paquete sin cifrar es un archivo TAR comprimido con gzip:

```text
manifest.json              Origen y metadatos (obligatorio)
config.json                Reglas, skills y servidores MCP
handoff.md                 Resumen legible de la sesión
sessions/<id>.json         Conversación en formato común
native/antigravity/…       Archivos originales de Antigravity (ver más abajo)
```

Los archivos JSON y Markdown están en UTF-8. Las fechas usan RFC 3339 en UTC. Al leer un paquete, las entradas desconocidas se ignoran si son texto UTF-8 válido.

## `manifest.json`

| Campo | Tipo | Descripción |
| --- | --- | --- |
| `schema_version` | texto | `"1.0"`. Al leer se rechaza cualquier versión que no sea 1.x |
| `bundle_id` | texto | UUID v4 del paquete |
| `created_at` | fecha | Momento de creación |
| `source_agent` | texto | `antigravity`, `claude-code` o `codex` |
| `source_os` | texto | Por ejemplo `windows`, `macos` o `linux` |
| `source_project_path` | texto | Carpeta del proyecto en el origen |
| `git` | objeto o `null` | `remote`, `branch`, `commit_sha` (texto o `null`) y `dirty` (booleano) |
| `compact` | booleano | Si se exportó con `--compact` |
| `redacted_secrets_count` | entero | Número de secretos ocultados |
| `session_ids` | lista de texto | Sesiones incluidas |

## `config.json`

| Campo | Contenido de cada elemento |
| --- | --- |
| `rules` | `name`, `relative_source`, `content` |
| `skills` | `name` y `files`, una lista de `relative_path` y `content` |
| `mcp_servers` | `name`, `command`, `args`, `url`, `env_keys` |

`env_keys` guarda solo los nombres de las variables de entorno, nunca sus valores.

Los nombres de skill deben ser simples, sin separadores, y las rutas de sus archivos relativas y sin `..`. La misma regla se aplica a `session_id`, `artifacts` y `native/`: si alguna no la cumple, se rechaza el paquete entero al importar.

## `sessions/<id>.json`

| Campo | Tipo |
| --- | --- |
| `session_id`, `source_cwd` | texto |
| `title`, `git_branch` | texto o `null` |
| `created_at`, `updated_at` | fecha o `null` |
| `source_agent` | igual que en el manifiesto |
| `turns` | lista de turnos |
| `artifacts` | lista de `relative_path` y `content` |

Cada turno contiene `role` (`user`, `assistant` o `system`), `timestamp`, `text` y `tool_summaries`:

```json
{
  "role": "assistant",
  "timestamp": "2026-12-26T16:30:24Z",
  "text": "He creado `src/auth/token.rs`.",
  "tool_summaries": [
    {
      "tool_name": "edit_file",
      "summary": "edit_file: /home/demo/proyectos/tienda-web/src/auth/token.rs",
      "files_touched": ["/home/demo/proyectos/tienda-web/src/auth/token.rs"]
    }
  ]
}
```

## `native/`

Permite restaurar una conversación de Antigravity sin pérdidas en otro equipo. Los archivos se copian tal cual, **sin ocultar secretos**, por lo que solo se incluyen si el paquete va cifrado o se exportó con `--no-redact`.

| Ruta dentro de `native/antigravity/` | Contenido |
| --- | --- |
| `brain/<id>/…` | Carpeta de la sesión, sin los archivos de más de 25 MiB ni `.system_generated/tasks/` |
| `conversations/<id>.db` o `.pb` | Conversación original |
| `summary/<id>.json` | Fila del índice de conversaciones |
| `summary/<id>.raw_summary.bin` | Resumen binario, si existe |

## Cifrado

Un paquete cifrado conserva la extensión `.ctx.tar.gz`, pero su contenido es:

| Posición (bytes) | Longitud | Contenido |
| --- | --- | --- |
| 0 | 8 | Marca `ACTXENC1` en ASCII |
| 8 | 16 | Sal aleatoria |
| 24 | 24 | Nonce aleatorio |
| 48 | resto | TAR.GZ cifrado, con la etiqueta de autenticación de 16 bytes al final |

- **Cifrado:** XChaCha20-Poly1305, sin datos asociados.
- **Clave:** 32 bytes derivados de la contraseña en UTF-8 con Argon2id versión 1.3, 19 456 KiB de memoria, 2 iteraciones y paralelismo 1.

La cabecera no va cifrada. Una contraseña incorrecta y un archivo dañado producen el mismo error.

## Secretos que se ocultan

Cada coincidencia se sustituye por `[REDACTED:<tipo>]`.

| Tipo | Qué reconoce |
| --- | --- |
| `PRIVATE_KEY` | Bloques PEM de clave privada |
| `ANTHROPIC_KEY` | `sk-ant-…` |
| `OPENAI_KEY` | `sk-…`, `sk-proj-…`, `sk-svcacct-…` |
| `STRIPE_KEY` | `sk_live_…`, `sk_test_…`, `rk_live_…`, `rk_test_…`, `whsec_…` |
| `GOOGLE_API_KEY` | `AIza…` |
| `GITHUB_TOKEN` | `ghp_…`, `gho_…`, `ghu_…`, `ghs_…`, `ghr_…`, `github_pat_…` |
| `GITLAB_TOKEN` | `glpat-…` |
| `SLACK_TOKEN` | `xoxb-…`, `xoxp-…` y similares |
| `NPM_TOKEN` | `npm_…` |
| `AWS_ACCESS_KEY` | `AKIA…`, `ASIA…` |
| `AWS_SECRET_KEY` | El valor de `aws_secret_access_key` |
| `JWT` | Tokens JWT, `eyJ….eyJ….…` |
| `BEARER_TOKEN` | `Bearer …` |
| `URL_PASSWORD` | `esquema://usuario:contraseña@servidor` |
| `URL_SECRET` | Parámetros de URL como `?api_key=…` o `&token=…` |
| `ENV_SECRET` | Variables como `DB_PASSWORD=…` |
| `PASSWORD` | Valores como `"password": "…"` |
| `ARGUMENT` | El valor de argumentos de servidores MCP como `--token` o `--api-key` |

Se aplica a los títulos, los turnos, los resúmenes de herramientas, los artefactos, las reglas, las skills, los servidores MCP y el remoto de Git, del que también se quitan las credenciales. No se aplica a `native/`, a las rutas del proyecto ni a los nombres de archivo.
