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
| `--session <id>` | Sesión que se usa. Si falta, la más reciente del proyecto o, si no hay ninguna, la más reciente del agente |
| `--project <carpeta>` | Carpeta del proyecto. Si falta, la carpeta actual. Si no existe, se crea (salvo en `list`) |
| `--title <texto>` | Título de la sesión importada |
| `--compact` | Recorta los mensajes muy largos y omite los del sistema o los resultados sueltos de herramientas |
| `--force` | Sobrescribe los archivos de configuración que ya existan en el proyecto |
| `--password <texto>` | Contraseña del paquete. Queda en el historial de la terminal; es preferible `AGENTCTX_PASSWORD` |

Las sesiones de Antigravity no se filtran por proyecto: sin `--session` se elige siempre la más reciente de todas.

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

## `export`

```bash
agentctx export --from <agente> --out <archivo> [--session <id>] [--project <carpeta>] [--compact] [--encrypt] [--password <texto>] [--no-redact]
```

- `--encrypt` cifra el paquete. Usa `AGENTCTX_PASSWORD` o, si no está definida, pide la contraseña.
- `--password` también activa el cifrado, sin necesidad de `--encrypt`.
- Definir solo `AGENTCTX_PASSWORD` **no** cifra: hace falta `--encrypt`.
- `--no-redact` desactiva la ocultación de secretos.

## `inspect`

```bash
agentctx inspect <archivo> [--password <texto>]
```

Muestra origen, estado de Git, configuración y sesiones de un paquete sin importar nada. Si está cifrado y no das la contraseña, la pide.

## `import`

```bash
agentctx import <archivo> --to <agente> [--project <carpeta>] [--title <texto>] [--force] [--no-handoff] [--password <texto>]
```

- Avisa si la rama o el commit del proyecto no coinciden con los del origen, pero continúa.
- Sin `--force`, las reglas que chocan con un archivo existente se guardan aparte, en `imported-ctx.md`. Las skills y la configuración MCP que ya existen no se tocan.
- `--no-handoff` omite el resumen inicial en Claude Code y Codex. No tiene efecto en Antigravity.
- Con destino Antigravity, `--force` omite además la comprobación de que esté cerrado.

## `push`

```bash
agentctx push --from <agente> --repo <carpeta> --name <nombre> [--session <id>] [--project <carpeta>] [--compact] [--encrypt] [--password <texto>]
```

Guarda el paquete en `bundles/<nombre>.ctx.tar.gz` dentro del repositorio, crea un commit y hace `git push` si existe el remoto `origin`. Si la carpeta no es un repositorio, lo inicializa.

El commit incluye **todos** los cambios pendientes de ese repositorio, así que conviene dedicarle uno en exclusiva.

## `pull`

```bash
agentctx pull --to <agente> --repo <carpeta> --name <nombre> [--project <carpeta>] [--title <texto>] [--force] [--password <texto>]
```

Ejecuta `git pull --ff-only` si existe el remoto `origin` e importa el paquete. Si está cifrado, necesita `--password` o `AGENTCTX_PASSWORD`; no lo pregunta.

## Variables de entorno

| Variable | Uso |
| --- | --- |
| `AGENTCTX_PASSWORD` | Contraseña para cifrar (con `--encrypt`) y descifrar |
| `AGENTCTX_HOME` | Carpeta que sustituye a la carpeta personal al buscar los datos de los agentes |
| `AGENTCTX_ANTIGRAVITY_DIR` | Carpeta de datos de Antigravity. Por defecto, `~/.gemini/antigravity` |
| `AGENTCTX_CLAUDE_DIR` | Carpeta de datos de Claude Code. Por defecto, `~/.claude` |
| `AGENTCTX_CODEX_DIR` | Carpeta de datos de Codex. Por defecto, `~/.codex` |
| `AGENTCTX_SKIP_PROCESS_CHECK` | Si está definida, no comprueba si las aplicaciones están abiertas. Pensada para pruebas |
