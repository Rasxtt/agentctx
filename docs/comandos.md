# Referencia de comandos

`agentctx <comando> --help` muestra las opciones de cada comando.

| Comando | Para qué sirve |
| --- | --- |
| [`ui`](#ui) | Abrir la aplicación de escritorio |
| [`list`](#list) | Ver las sesiones de este equipo |
| [`migrate`](#migrate) | Pasar una sesión de un agente a otro |
| [`export`](#export) | Guardar una sesión en un paquete |
| [`inspect`](#inspect) | Ver el contenido de un paquete |
| [`import`](#import) | Cargar un paquete en un agente |
| [`push`](#push) | Exportar a un repositorio Git |
| [`pull`](#pull) | Importar desde un repositorio Git |

## Opciones comunes

| Opción | Significado |
| --- | --- |
| `--from`, `--to` | Agente de origen o de destino: `antigravity`, `claude` o `codex` |
| `--session <id>` | Sesión que se usa. Si falta, la más reciente del proyecto; si el proyecto no tiene ninguna, da error |
| `--project <carpeta>` | Carpeta del proyecto. Si falta, la carpeta actual. En `import`, `migrate` y `pull` se crea si no existe; en `export` y `push` da error |
| `--title <texto>` | Título de la sesión importada |
| `--compact` | Recorta los mensajes muy largos y omite los del sistema o los resultados sueltos de herramientas |
| `--force` | Sobrescribe reglas y skills que ya existan y añade los servidores MCP a los actuales. Guarda una copia `.agentctx-bak` de lo que reemplaza |
| `--password <texto>` | Contraseña del paquete. Queda en el historial de la terminal; es preferible `AGENTCTX_PASSWORD` |

## `ui`

Abre la misma ventana que el programa `agentctx-gui`.

| Atajo | Acción |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | Buscar sesiones |
| <kbd>F5</kbd> o <kbd>Ctrl</kbd>+<kbd>R</kbd> | Actualizar la lista |
| <kbd>↑</kbd> <kbd>↓</kbd> | Cambiar de sesión |

En macOS se usa <kbd>⌘</kbd> en lugar de <kbd>Ctrl</kbd>.

## `list`

```bash
agentctx list [--from <agente>] [--project <carpeta>]
```

Muestra agente, identificador, número de turnos, fecha (UTC) y título, con las más recientes primero.

## `migrate`

```bash
agentctx migrate --from <agente> --to <agente> [--session <id>] [--project <carpeta>] [--title <texto>] [--compact] [--force]
```

Equivale a exportar e importar en el mismo equipo, sin crear un archivo intermedio. La sesión de origen no se modifica.

`--project` es la carpeta de destino. Sin `--session`, se busca la sesión más reciente en ella y, si no hay ninguna, en la carpeta actual.

## `export`

```bash
agentctx export --from <agente> --out <archivo> [--session <id>] [--project <carpeta>] [--compact] [--encrypt] [--password <texto>] [--no-redact]
```

- `--encrypt` cifra el paquete. Usa `AGENTCTX_PASSWORD` o, si no está definida, pide la contraseña.
- `--password` y `AGENTCTX_PASSWORD` también activan el cifrado, sin necesidad de `--encrypt`.
- `--no-redact` desactiva la ocultación de secretos.
- Desde Antigravity, los archivos originales solo se incluyen si el paquete va cifrado o si usas `--no-redact`. Sin ellos no se puede restaurar la conversación original en otro equipo.

## `inspect`

```bash
agentctx inspect <archivo> [--password <texto>]
```

Muestra origen, estado de Git, configuración y sesiones de un paquete sin importar nada. Si está cifrado y no das la contraseña, la pide.

## `import`

```bash
agentctx import <archivo> --to <agente> [--project <carpeta>] [--title <texto>] [--force] [--no-handoff] [--password <texto>]
```

- Si el paquete contiene nombres o rutas inseguros, lo rechaza sin escribir nada.
- Avisa si la rama o el commit del proyecto no coinciden con los del origen, pero continúa.
- Sin `--force`, las reglas que chocan con un archivo existente se guardan aparte, en `imported-ctx.md`. Las skills y la configuración MCP que ya existen no se tocan.
- `--no-handoff` omite el resumen inicial. En Antigravity solo tiene efecto al restaurar una conversación original.
- Con destino Antigravity, `--force` omite la comprobación de que esté cerrado y reemplaza una conversación existente con otro contenido, tras guardar una copia en `agentctx-backups/`.
- `--title` no se aplica al restaurar una conversación original de Antigravity.

## `push`

```bash
agentctx push --from <agente> --repo <carpeta> --name <nombre> [--session <id>] [--project <carpeta>] [--compact] [--encrypt] [--password <texto>]
```

Guarda el paquete en `bundles/<nombre>.ctx.tar.gz` dentro del repositorio, crea un commit solo con ese archivo. Si existe el remoto `origin`, incorpora antes sus cambios con `git rebase` y después hace `git push`. Si la carpeta no es un repositorio, lo inicializa.

Si el mismo paquete cambió en los dos equipos, el comando se detiene para que resuelvas el conflicto. El cifrado funciona igual que en [`export`](#export).

## `pull`

```bash
agentctx pull --to <agente> --repo <carpeta> --name <nombre> [--project <carpeta>] [--title <texto>] [--force] [--password <texto>]
```

Incorpora los cambios del remoto `origin`, si existe, e importa el paquete. Si está cifrado y no das la contraseña, la pide.

## Variables de entorno

| Variable | Uso |
| --- | --- |
| `AGENTCTX_PASSWORD` | Contraseña para cifrar y descifrar. Si está definida, `export` y `push` siempre cifran |
| `AGENTCTX_HOME` | Carpeta que sustituye a la carpeta personal al buscar los datos de los agentes |
| `AGENTCTX_ANTIGRAVITY_DIR` | Carpeta de datos de Antigravity. Por defecto, `~/.gemini/antigravity` |
| `AGENTCTX_CLAUDE_DIR` | Carpeta de datos de Claude Code. Por defecto, `~/.claude` |
| `AGENTCTX_CODEX_DIR` | Carpeta de datos de Codex. Por defecto, `~/.codex` |
| `AGENTCTX_NO_UPDATE_CHECK` | Si está definida, la ventana no busca versiones nuevas al abrirse |
| `AGENTCTX_SKIP_PROCESS_CHECK` | Si está definida, no comprueba si las aplicaciones están abiertas. Pensada para pruebas |
