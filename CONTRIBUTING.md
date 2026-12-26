# Guía de contribución

## Avisar de un error o proponer una mejora

Abre una [incidencia](https://github.com/Rasxtt/agentctx/issues/new/choose) con la plantilla que corresponda. Para fallos de seguridad, sigue la [política de seguridad](SECURITY.md).

**Nunca adjuntes paquetes, sesiones ni bases de datos reales:** pueden contener credenciales.

## Preparar el entorno

Necesitas Git, Rust estable (versión 1.89 o posterior) y un compilador de C, como se explica en el [README](README.md#instalación).

```bash
git clone https://github.com/Rasxtt/agentctx.git
cd agentctx
cargo run -- list
```

Para no tocar tus sesiones reales, apunta agentctx a una carpeta de prueba:

```bash
AGENTCTX_HOME=/tmp/agentctx-pruebas cargo run -- list
```

En PowerShell:

```powershell
$env:AGENTCTX_HOME = "$env:TEMP\agentctx-pruebas"
cargo run -- list
```

## Antes de abrir un pull request

Estas son las comprobaciones que ejecuta la integración continua en Windows, macOS y Linux:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

- Limita cada pull request a un solo cambio.
- Acompaña los cambios de comportamiento con una prueba y con la documentación afectada.
- Si cambias el formato de paquete, actualiza [docs/formato.md](docs/formato.md).
- Anota lo que note el usuario en la sección «Sin publicar» del [historial de cambios](CHANGELOG.md).
- Escribe los commits según [Conventional Commits](https://www.conventionalcommits.org/es/v1.0.0/), por ejemplo `fix(codex): conservar el título`.

La [guía de arquitectura](docs/arquitectura.md) explica dónde está cada parte.

## Licencia de las contribuciones

Al enviar una contribución aceptas que se publique bajo la [licencia MIT](LICENSE) del proyecto.
