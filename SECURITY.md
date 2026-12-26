# Política de seguridad

## Versiones con soporte

Solo la versión más reciente recibe correcciones de seguridad.

## Avisar de una vulnerabilidad

No abras una incidencia pública. Usa **Security → Report a vulnerability** en el repositorio de GitHub. Si esa opción no aparece, contacta con [@Rasxtt](https://github.com/Rasxtt) sin incluir los detalles y pide un canal privado.

Indica la versión, el sistema operativo, los pasos para reproducirlo y el impacto. No adjuntes paquetes ni conversaciones reales.

## Qué protege agentctx

- El cifrado opcional protege el contenido de un paquete frente a quien no tenga la contraseña, y detecta modificaciones. Su resistencia depende de la contraseña: usa una larga y única.
- La ocultación de secretos reduce el riesgo de compartir una clave por descuido. No sustituye al cifrado.
- La herramienta trabaja en local. Solo usa la red al ejecutar `git push` o `git pull` en el repositorio que indiques.

## Limitaciones conocidas

- **Secretos en paquetes de Antigravity.** Los archivos de `native/` se copian sin revisar. Una clave escrita en el chat sigue ahí aunque el programa indique que se ha ocultado.
- **Secretos en servidores MCP.** Los argumentos y las URL se guardan sin revisar. Los valores de las variables de entorno no se guardan.
- **Formatos no reconocidos.** Solo se detectan los tipos de clave de [esta lista](docs/formato.md#secretos-que-se-ocultan).
- **Paquetes manipulados.** Al importar no se validan todas las rutas internas, por lo que un paquete malicioso puede escribir fuera de la carpeta del proyecto. También puede incluir reglas, skills o comandos MCP que tu agente ejecutaría después.
- **Contraseña en la línea de comandos.** `--password` puede quedar en el historial y ser visible para otros procesos.

## Recomendaciones

- Usa `--encrypt` en todo lo que salga de tu equipo, incluida la sincronización por Git, aunque el repositorio sea privado.
- Importa solo paquetes creados por ti o por alguien de confianza.
- Si una clave ha salido en un paquete sin cifrar, revócala.
