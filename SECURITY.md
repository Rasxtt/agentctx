# Política de seguridad

## Versiones con soporte

Solo la versión más reciente recibe correcciones de seguridad.

## Avisar de una vulnerabilidad

No abras una incidencia pública. Usa **Security → Report a vulnerability** en el repositorio de GitHub. Si esa opción no aparece, contacta con [@Rasxtt](https://github.com/Rasxtt) sin incluir los detalles y pide un canal privado.

Indica la versión, el sistema operativo, los pasos para reproducirlo y el impacto. No adjuntes paquetes ni conversaciones reales.

## Qué protege agentctx

- El cifrado opcional protege el contenido de un paquete frente a quien no tenga la contraseña, y detecta modificaciones. Su resistencia depende de la contraseña: usa una larga y única.
- Al importar, se rechaza antes de escribir nada cualquier paquete con nombres o rutas que salgan de las carpetas previstas.
- Las sesiones importadas en Codex Desktop empiezan en solo lectura y pidiendo aprobación.
- La ocultación de secretos reduce el riesgo de compartir una clave por descuido. No sustituye al cifrado.
- La herramienta trabaja en local. Solo usa la red en dos casos: al ejecutar `git push` o `git pull` en el repositorio que indiques, y al abrir la ventana, para preguntar a GitHub si hay una versión nueva. Esa consulta no envía datos tuyos ni de tus sesiones, y se desactiva con `AGENTCTX_NO_UPDATE_CHECK`.
- Las actualizaciones solo se instalan si las pides. Se descargan por HTTPS de las versiones publicadas en este repositorio y se comprueba su SHA-256 antes de ejecutarlas.

## Limitaciones conocidas

- **Formatos no reconocidos.** Solo se ocultan los secretos de [esta lista](docs/formato.md#secretos-que-se-ocultan).
- **Archivos originales de Antigravity.** No se pueden limpiar, así que solo se incluyen en paquetes cifrados o al usar `--no-redact`. Quien tenga la contraseña verá las claves que hubiera en la conversación.
- **Contenido de los paquetes.** Un paquete puede incluir reglas, skills o comandos MCP que tu agente ejecutaría después. Revísalos antes de abrir el proyecto.
- **Instaladores sin firma digital.** La comprobación de las actualizaciones detecta descargas dañadas o alteradas, pero depende de GitHub: no protegería si alguien tomara el control de la cuenta que publica las versiones.
- **Contraseña en la línea de comandos.** `--password` puede quedar en el historial y ser visible para otros procesos.

## Recomendaciones

- Usa `--encrypt` en todo lo que salga de tu equipo, incluida la sincronización por Git, aunque el repositorio sea privado.
- Importa solo paquetes creados por ti o por alguien de confianza.
- Si una clave ha salido en un paquete sin cifrar, revócala.
