# agentctx

[![CI](https://github.com/Rasxtt/agentctx/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Rasxtt/agentctx/actions/workflows/ci.yml)
[![Licencia: MIT](https://img.shields.io/badge/licencia-MIT-blue.svg)](LICENSE)

**Continúa en un agente de IA la conversación que empezaste en otro.** agentctx lee las sesiones locales de Antigravity, Claude Code y OpenAI Codex, y las lleva a otro agente o a otro equipo junto con las reglas, las skills y los servidores MCP del proyecto. Se usa desde la terminal o desde una aplicación de escritorio, y está escrito en Rust.

![Ventana de agentctx con la lista de sesiones a la izquierda y la migración de Antigravity a Codex a la derecha](docs/assets/interfaz.png)

## Qué hace

- **Migra sesiones** entre los tres agentes con un solo comando o un clic.
- **Empaqueta el contexto** en un archivo portable `.ctx.tar.gz` que puedes guardar o mover a otro equipo.
- **Sincroniza por Git** usando un repositorio tuyo, sin servidores intermedios.
- **Cifra los paquetes** con contraseña, si lo pides (XChaCha20-Poly1305 y Argon2id).
- **Oculta claves, tokens y contraseñas** en formatos conocidos antes de crear el paquete. Tiene [límites que conviene conocer](#seguridad).
- **Adapta las rutas** del proyecto cuando cambian de un equipo o sistema operativo a otro.

## Compatibilidad

| Destino | Qué obtienes al importar |
| --- | --- |
| Claude Code | Una sesión nueva que se abre con `claude --resume <id>` |
| Codex | Una sesión nueva que se abre con `codex resume <id>` y, si usas Codex Desktop, aparece en su lista |
| Antigravity, desde Antigravity | La conversación original restaurada en la barra lateral, si el paquete está cifrado |
| Antigravity, desde Claude Code o Codex | Un resumen y los últimos turnos, que se cargan solos al abrir un chat nuevo en el proyecto |

Al convertir entre agentes se conservan los mensajes y un resumen de cada herramienta usada, no el resultado completo de las herramientas.

agentctx depende de los formatos internos de cada agente, que no son públicos y pueden cambiar con cualquier actualización. Es un proyecto independiente, sin relación con Google, Anthropic ni OpenAI.

## Instalación

### Con instalador

Descarga el archivo de tu sistema desde la [última versión](https://github.com/Rasxtt/agentctx/releases/latest). Si todavía no hay ninguna publicada, usa el [código fuente](#desde-el-código-fuente).

| Sistema | Archivo | Cómo se instala |
| --- | --- | --- |
| Windows 10 y 11 (x64) | `AgentCTX-Setup-x64.exe` | Doble clic. No pide permisos de administrador |
| macOS 11 o posterior (Intel y Apple Silicon) | `AgentCTX-macos-universal.dmg` | Abre el archivo y arrastra AgentCTX a Aplicaciones |
| Ubuntu 22.04 o posterior, y Debian 12 o posterior (x64) | `agentctx-linux-amd64.deb` | `sudo apt install ./agentctx-linux-amd64.deb` |

Los instaladores no llevan firma digital, así que el sistema mostrará un aviso la primera vez:

- **Windows:** pulsa **Más información** y después **Ejecutar de todas formas**.
- **macOS:** ve a **Ajustes del Sistema → Privacidad y seguridad** y pulsa **Abrir igualmente**.

En Windows y Linux, el comando `agentctx` queda disponible al abrir una terminal nueva. En macOS está en `/Applications/AgentCTX.app/Contents/MacOS/agentctx`.

#### Actualizar

Al abrir la ventana, agentctx comprueba si hay una versión nueva y, si la hay, muestra un aviso. Pulsa **Update now**: la descarga, la instala y vuelve a abrirse sola, con tus sesiones y opciones intactas. En Linux, el sistema puede pedirte la contraseña.

Si lo compilaste desde el código fuente, el aviso te lleva a la página de descarga. Para desactivar la comprobación, define la variable `AGENTCTX_NO_UPDATE_CHECK`.

Para sincronizar con un repositorio necesitas tener [Git](https://git-scm.com) instalado.

### Desde el código fuente

Necesitas [Rust](https://rustup.rs) estable, versión 1.89 o posterior, y un compilador de C (Visual Studio Build Tools en Windows, Xcode Command Line Tools en macOS o `build-essential` en Debian y Ubuntu).

```bash
git clone https://github.com/Rasxtt/agentctx.git
cd agentctx
cargo install --path . --locked
```

Se instalan dos programas: `agentctx`, para la terminal, y `agentctx-gui`, que abre la ventana directamente.

## Primeros pasos

Para usar la ventana:

```bash
agentctx ui
```

Para usar la terminal, sitúate en la carpeta de tu proyecto:

```bash
# Ver las sesiones que hay en este equipo
agentctx list

# Pasar la sesión más reciente de Claude Code a Codex
agentctx migrate --from claude --to codex
```

> [!IMPORTANT]
> Cierra Codex Desktop o Antigravity antes de importar sesiones en ellos. agentctx escribe en sus bases de datos locales y se detiene si detecta que están abiertos.

### Llevar una sesión a otro equipo

```bash
# En el equipo de origen (pide una contraseña)
agentctx export --from claude --encrypt --out contexto.ctx.tar.gz

# En el equipo de destino
agentctx inspect contexto.ctx.tar.gz
agentctx import contexto.ctx.tar.gz --to codex --project ~/dev/mi-app
```

### Sincronizar con un repositorio Git

```bash
# En el equipo de origen
agentctx push --from claude --repo ~/ctx-sync --name mi-app --encrypt

# En el equipo de destino, con ~/ctx-sync ya clonado
agentctx pull --to claude --repo ~/ctx-sync --name mi-app --project ~/dev/mi-app
```

Los dos comandos piden la contraseña. Para no escribirla cada vez, define la variable `AGENTCTX_PASSWORD`. Todas las opciones están en la [referencia de comandos](docs/comandos.md).

## Seguridad

Las conversaciones con agentes suelen contener código privado y credenciales. Ten en cuenta que:

- **El cifrado es opcional.** Sin `--encrypt`, `--password` o `AGENTCTX_PASSWORD`, el paquete se guarda en claro.
- **La ocultación de secretos no es completa.** Solo reconoce [formatos conocidos](docs/formato.md#secretos-que-se-ocultan). Además, los paquetes cifrados de Antigravity incluyen los archivos originales sin limpiar: quien tenga la contraseña verá todo.
- **Importa solo paquetes de confianza.** agentctx rechaza los que intentan escribir fuera del proyecto, pero un paquete puede traer reglas, skills o comandos MCP que tu agente ejecutaría después.

Cifra siempre lo que salga de tu equipo. Los detalles y la forma de avisar de un fallo están en la [política de seguridad](SECURITY.md).

## Documentación

- [Referencia de comandos](docs/comandos.md): opciones, variables de entorno y atajos de la ventana.
- [Especificación del formato](docs/formato.md): contenido de un `.ctx.tar.gz` y su cifrado.
- [Arquitectura](docs/arquitectura.md): cómo está organizado el código y qué archivos lee y escribe.
- [Historial de cambios](CHANGELOG.md)

## Contribuir

Los avisos de errores y las propuestas son bienvenidos. Empieza por la [guía de contribución](CONTRIBUTING.md).

## Autor y licencia

Creado por [Rasxtt](https://github.com/Rasxtt).

agentctx se distribuye bajo la [licencia MIT](LICENSE): puedes usarlo, modificarlo y redistribuirlo, también con fines comerciales, si conservas el aviso de copyright.
