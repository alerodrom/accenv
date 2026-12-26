<h1><img alt="accenv" src="docs/images/logo.svg" height="92"></h1>

[English](README.md) · **Español**

Grupos de cuentas para los CLIs de agentes de programación (Claude Code, Codex y Antigravity). Cada grupo dice qué cuenta usa cada agente, y accenv lo convierte en ejecutables reales, como `claude-trabajo` o `codex-cliente-x`, que funcionan igual desde tu terminal, un script o un orquestador. Si accenv no sabe qué cuenta querías, se para con un error en vez de adivinar.

![Tres grupos: work usa la cuenta del trabajo en Claude Code y Codex; personal combina Claude Code y Antigravity personales con el Codex del trabajo; client-x solo tiene Claude Code](docs/images/groups.svg)

> Estado: inicial. Probado a mano en Linux y macOS 26 (Apple silicon) con dos cuentas con sesión iniciada de Claude Code 2.1.355, Codex 0.179.0 y Antigravity 1.6, funcionando a la vez sin mezclarse, y junto a Orca. En macOS todos los logins se conservaron tras reiniciar; falta comprobarlo después de varios días de uso. **Antigravity es experimental**: depende de opciones que Google no documenta. Windows no está soportado.

## Qué resuelve

Tienes varios logins: una cuenta de Claude del trabajo, otra personal, una de Codex que paga un cliente. Quieres que esta carpeta use el Claude del trabajo con el Codex del cliente, que esa otra use tu Claude personal, y que un agente que arranca otro agente siga usando el mismo conjunto. Los alias fallan en cuanto el CLI lo lanza un proceso que no es tu shell interactiva. Cambiar una «cuenta activa» global falla en cuanto dos terminales necesitan cuentas distintas a la vez.

accenv combina cuentas de agentes distintos en grupos con nombre y decide en cada proceso, así que `claude-trabajo` y `claude-personal` pueden funcionar a la vez.

## Instalación

Pon tu sistema en la primera línea:

| | Intel/AMD | ARM |
|---|---|---|
| Linux | `x86_64-unknown-linux-musl` | `aarch64-unknown-linux-musl` |
| macOS | `x86_64-apple-darwin` | `aarch64-apple-darwin` (Apple silicon) |

```sh
target=x86_64-unknown-linux-musl
curl -fsSL "https://github.com/alerodrom/accenv/releases/latest/download/accenv-$target.tar.gz" | tar -xz
mkdir -p ~/.local/bin && mv "accenv-$target/accenv" ~/.local/bin/ && rm -r "accenv-$target"
accenv --version
```

Si no encuentra el último comando, añade `~/.local/bin` a tu `PATH`.

Con Rust 1.89 o posterior también puedes compilarlo: `cargo install --git https://github.com/alerodrom/accenv --locked`.

**Comprobar una descarga.** Cada versión incluye un archivo `SHA256SUMS`, y la [herramienta de GitHub](https://cli.github.com) puede confirmar que un archivo se generó en este repositorio: `gh attestation verify accenv-<target>.tar.gz --repo alerodrom/accenv`.

**macOS.** Los programas no están notarizados por Apple. Si descargas uno con el navegador, macOS puede negarse a abrirlo. Usa el comando de arriba o, después de comprobar la descarga, ejecuta `xattr -d com.apple.quarantine <ruta de accenv>`.

## Ejemplo rápido

```sh
echo 'export PATH="$HOME/.accenv/shims:$PATH"' >> ~/.zshrc   # al final del archivo

# Registrar los logins que ya tienes, sin moverlos ni copiarlos.
accenv account add claude trabajo  --dir ~/.claude
accenv account add claude personal --dir ~/.claude-personal
accenv account add codex  trabajo  --dir ~/.codex
accenv account add agy    trabajo  --dir ~/.gemini   # Antigravity

# Grupos. El agente instalado que no indiques recibe una cuenta nueva con el nombre del grupo.
accenv new trabajo
accenv new personal codex=trabajo     # Claude personal, pero el login de Codex del trabajo
accenv new cliente-x codex=none agy=none   # solo Claude

claude-cliente-x                      # la primera vez, inicia sesión

accenv use trabajo                    # grupo por defecto en todas partes
cd ~/src/x && accenv local cliente-x  # en esta carpeta, `claude` usa cliente-x y `codex` se niega a arrancar
accenv which claude                   # qué cuenta se usaría aquí y por qué (--json)
accenv exec cliente-x -- mi-orquestador   # cualquier programa, con el grupo aplicado

accenv set cliente-x codex=trabajo    # cambiar un miembro (codex=none lo quita)
accenv rm cliente-x                   # borra el grupo, nunca las cuentas
accenv status                         # qué login tiene cada cuenta
accenv doctor                         # revisa PATH, CLIs, carpetas y ejecutables
accenv regen                          # rehace los ejecutables sin tocar los grupos
```

Así se ve, con cuentas inventadas:

![accenv status muestra el login de cada cuenta; codex se niega a abrir en una carpeta cuyo grupo no tiene Codex; claude se niega si no hay grupo elegido](docs/images/terminal.svg)

Autocompletado:

```sh
accenv completions zsh  > ~/.zfunc/_accenv     # con fpath=(~/.zfunc $fpath) antes de compinit
accenv completions bash > ~/.local/share/bash-completion/completions/accenv
```

## Cómo se decide la cuenta

En cada arranque gana la primera regla que aplique:

1. El grupo del nombre del comando: `claude-personal`.
2. La variable de entorno `AGENT_PROFILE`.
3. El archivo `.agent-profile` más cercano, subiendo carpetas.
4. El grupo global elegido con `accenv use`.

Si no aplica ninguna, si el grupo no existe o si el grupo no tiene cuenta para ese agente, el arranque **falla** con un mensaje que dice cómo arreglarlo. accenv nunca recurre a otra cuenta.

Un agente y todo lo que arranque siguen en un mismo grupo, sea cual sea la regla que lo eligió: accenv les pasa `AGENT_PROFILE`, así que un Codex lanzado desde ese agente usa el mismo grupo aunque trabaje en otra carpeta con su propio `.agent-profile`. Para cambiar de grupo a propósito, llámalo por su nombre, como `codex-personal`.

### Junto a una app que gestiona las cuentas por su lado

Con los ejecutables al principio del `PATH`, `claude`, `codex` y `agy` a secas pasan por accenv, también cuando los lanza una app como Orca. Entonces se ignora la cuenta elegida en la app, y los chats de Antigravity de Orca fallan, porque pasan su propio `--gemini-dir`. Para dejar los nombres a secas a la app y usar accenv solo con los nombres con grupo (`claude-trabajo`), pon esto al final de `~/.zshrc` en lugar de la línea `export PATH`:

```sh
path=(${path:#$HOME/.accenv/shims})
if [[ -n $AGENT_PROFILE ]]; then path=($HOME/.accenv/shims $path); else path+=($HOME/.accenv/shims); fi
```

Los agentes lanzados desde `claude-trabajo` siguen en su grupo. Fuera de un grupo, `accenv use` y `.agent-profile` no afectan a los nombres a secas; `accenv doctor` te lo recuerda. En [Using accenv with Orca](docs/orca.md) (en inglés) están los detalles y cómo abrir una sesión con un grupo desde un script u otro agente.

## Para agentes de IA

[`skills/accenv/SKILL.md`](skills/accenv/SKILL.md) (en inglés) enseña a un agente a arrancar otros agentes con la cuenta correcta, a parar cuando accenv se niega y a no tocar las credenciales. Es una skill estándar, así que puedes instalarla así:

```sh
npx skills add alerodrom/accenv      # eliges a qué agentes se la das
```

O copiar la carpeta `skills/accenv` a la carpeta de skills de cada cuenta que la necesite, por ejemplo `~/.claude/skills/`. Después pide lo que quieras: «abre mi Claude personal en este proyecto, usando accenv».

## Qué tiene cada cuenta por separado

La carpeta de una cuenta guarda más que el login: ajustes, skills, agentes, comandos, plugins, el `CLAUDE.md`/`AGENTS.md` personal, lo que el agente recuerda de cada proyecto y el historial. Una skill instalada en una cuenta no está en las demás, y una cuenta nueva empieza vacía. accenv no comparte nada de esto si no se lo pides: los ajustes pueden elegir credenciales y la memoria puede contener datos privados del trabajo. Lo que funciona bien sin compartir:

- **Conocimiento y skills de un proyecto:** guárdalos en el repositorio (`AGENTS.md`, un `CLAUDE.md` que contenga `@AGENTS.md`, `.claude/skills/`), y así los ven todos los agentes y cuentas.
- **Tus preferencias:** escribe un archivo pequeño e impórtalo desde el `CLAUDE.md` personal de cada cuenta.
- **No enlaces entre sí carpetas de cuenta ni archivos de ajustes completos**: una cuenta podría acabar usando las credenciales de otra.

### Compartido o separado: tú eliges

Las cuentas están separadas de serie. Si quieres que dos cuentas de Claude funcionen como un solo entorno, actívalo:

```sh
accenv share claude personal work     # personal usa las conversaciones y la memoria de work
claude-personal -c                    # sigue aquí lo que estaba haciendo claude-work
accenv unshare claude personal        # separadas otra vez
```

- **Se comparte:** las conversaciones, lo que Claude recuerda de cada proyecto y las copias de archivos que necesita para deshacer cambios.
- **Nunca se comparte:** logins, ajustes, skills y plugins. Los permisos que guardas en un proyecto (`.claude/settings.json` y `.claude/settings.local.json`) ya valen para todas las cuentas.
- **No se mezcla ni se borra nada.** Lo que tenía la primera cuenta se aparta en `projects.before-sharing` y vuelve cuando dejas de compartir. Las conversaciones hechas mientras compartían se quedan en la segunda.
- **Piénsalo antes de compartir trabajo y personal:** lo que se diga en una cuenta se puede leer, y enviar al proveedor, desde la otra.
- **Claude pregunta antes de seguir con otro login.** Si la conversación la empezó otro correo, Claude Code 2.1.358 lo avisa, porque los administradores de la otra organización podrían leerla. Tú eliges si copiar la conversación y seguir. En scripts (`-p`) se para salvo que añadas `--allow-account-switch`. accenv nunca responde por ti.
- **Cada cambio de login crea una copia.** La original se queda como estaba, así que lo que digas después solo está en la copia. Usa `-c`, que abre la más reciente de esa carpeta.
- **El otro login no puede usar el razonamiento anterior de Claude,** solo lo que se dijo y se hizo, así que sus siguientes respuestas pueden tardar más y gastar más tokens. Si los motivos importan, pide un resumen corto antes de cambiar.
- Cierra antes las sesiones abiertas de esa cuenta; si no, accenv se niega. No uses la misma conversación desde dos cuentas a la vez.
- De momento solo con Claude Code. El cambio siempre lo decides tú: accenv no vigila los límites de uso ni cambia de cuenta solo.

### De un agente a otro

Una conversación no puede pasar de Claude a Codex o Antigravity, pero un archivo sí. Antes de salir, pide: «escribe en `NOTAS.md` qué hemos decidido, por qué y qué falta». Después, dile al otro agente: «lee `NOTAS.md` y sigue». No hace falta compartir nada, y a la otra cuenta solo le llega lo que hay en el archivo.

Compartir también funciona en gestores de terminales: mira [cómo usar accenv con herdr](docs/herdr.md) (en inglés).

## Seguridad

- **Nunca lee, copia ni mueve credenciales.** Solo indica al CLI oficial qué carpeta usar (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, o la opción `--gemini_dir` en Antigravity) y después se sustituye por él. Una prueba comprueba que nunca necesita ni copia un archivo de credenciales sin permiso de lectura.
- **Quita las variables que se impondrían al login** antes de arrancar el CLI, con un aviso que las nombra pero nunca muestra su valor (`ACCENV_QUIET=1` lo silencia). Los comandos que ejecute el agente tampoco las verán. La lista sale de pruebas con el Claude Code real y de la documentación oficial ([Claude Code](https://code.claude.com/docs/en/authentication), [Codex](https://learn.chatgpt.com/docs/auth), [Antigravity](https://antigravity.google/docs/install)): claves de API, tokens de autenticación y OAuth, URLs base, cabeceras propias, perfiles de Anthropic e identidad de carga de trabajo, y los interruptores de proveedores en la nube. Para conservar una a propósito, añade `keep_env = ["OPENAI_API_KEY"]` a esa cuenta en `~/.accenv/config.toml`.
- **`.agent-profile` solo contiene un nombre de grupo**, así que un repositorio clonado no puede colar argumentos, rutas ni variables. Cualquier otra cosa es un error.
- **Los grupos apuntan a cuentas.** Borrar un grupo conserva sus cuentas, y olvidar una cuenta conserva su carpeta.
- **Los cambios de configuración van de uno en uno.** Los comandos que cambian la configuración bloquean un archivo, así que dos a la vez no pueden perder los cambios del otro.

Para avisar de una vulnerabilidad, mira [SECURITY.md](SECURITY.md) (en inglés).

## Límites

- Si un programa lanza el CLI oficial por su ruta absoluta, se salta los ejecutables, salvo que lo haya lanzado un agente arrancado por accenv. Usa `accenv exec`: también cubre las rutas absolutas, y Claude Code o Codex no pueden arrancar con ninguna cuenta si el grupo los deja fuera. Antigravity es la excepción, explicada abajo.
- Las apps gráficas no suelen leer `~/.zshrc`. Dales la ruta completa, por ejemplo `~/.accenv/shims/claude-trabajo`.
- Si una app gestiona las cuentas por su lado y define `CLAUDE_CONFIG_DIR` o `CODEX_HOME` (por ejemplo, Orca) y lanza un agente a través de accenv, manda el grupo. Mira [Junto a una app que gestiona las cuentas por su lado](#junto-a-una-app-que-gestiona-las-cuentas-por-su-lado). Para seguir usando el login de esa app, registra la carpeta que utiliza.
- Un alias de la shell con el mismo nombre que un ejecutable (por ejemplo un antiguo `alias claude-personal=...`) lo tapa en las shells interactivas. Quita el alias o llama a `\claude-personal`.
- accenv controla el entorno del proceso, no los archivos de ajustes de los agentes. Los ajustes que eligen credenciales (por ejemplo `apiKeyHelper`, o un bloque `env` en el `.claude/settings.json` de un repositorio) siguen aplicando.
- Claude Code guarda fuera de su carpeta los logins de Console sin clave y los perfiles de Anthropic (`~/.config/anthropic`), así que esos no quedan separados por cuenta.
- Codex puede guardar el login en el llavero del sistema en vez de en `auth.json` (`cli_auth_credentials_store`). Su [código fuente](https://github.com/openai/codex/blob/main/codex-rs/login/src/auth/storage.rs) da a cada `CODEX_HOME` su propia entrada, así que las cuentas siguen separadas, pero si mueves la carpeta se pierde el login.
- Antigravity (`agy` 1.6 o posterior) guarda normalmente un único login en el llavero del sistema, compartido por todas las cuentas. En cada cuenta que no sea la habitual `~/.gemini`, accenv lo arranca con `--gemini_dir` y hace que guarde el login en un archivo dentro de la carpeta de la cuenta (`AGY_CLI_FORCE_FILE_TOKEN_STORAGE`), como ya hace por SSH. Google no documenta ninguna de las dos opciones, así que una actualización podría romperlo; un `agy` que ya no conozca la opción se niega a arrancar.
- Si un programa lanza `agy` por su ruta absoluta, no hay forma de indicarle la carpeta, ni siquiera con `accenv exec`. En ese caso accenv solo evita que use el login del llavero (salvo que el grupo use la cuenta habitual); si tienes un archivo de login en `~/.gemini`, sí lo usaría. Lánzalo como `agy`.
- Los logins de los plugins de Antigravity (`~/.config/antigravity` o el llavero), su servicio de Remote Control y su app de escritorio no quedan separados por cuenta.
- Fuera de alcance: Windows, interfaz gráfica y rotar cuentas al agotar los límites de uso.

## Alternativas

Otras herramientas resuelven problemas parecidos, varias de ellas antes y con más funciones. Esta comparación se basa en el README de cada proyecto a 21-12-2026; consúltalos para ver los detalles actuales.

| Herramienta | Cómo elige la cuenta | Agrupa cuentas de agentes distintos | Archivos de credenciales |
|---|---|---|---|
| [aisw](https://github.com/burakdede/aisw) | Un perfil activo global por agente; los «contexts» cambian varios agentes a la vez; un guardián opcional avisa o bloquea en un repositorio vinculado | Sí (contexts) | Escribe las credenciales guardadas donde cada agente las lee, tras hacer copia |
| [ccdirenv](https://github.com/SuguruOoki/ccdirenv) | Ejecutables intermedios; archivo marcador, patrones de carpeta o el dueño del remoto de git, y si no, un perfil por defecto | Un perfil reúne una carpeta de Claude y otra de Codex | Las deja en la carpeta de cada perfil; `import` copia una carpeta existente |
| [claude-swap](https://github.com/realiti4/claude-swap) | Cambia el login guardado, a mano o automáticamente cerca del límite de uso; `cswap run` arranca una cuenta en una sola terminal, y se puede asociar a una carpeta | No, solo Claude | Guarda su propia copia del login de cada cuenta |
| [claude-code-account-switcher](https://github.com/Nemo-Illusionist/claude-code-account-switcher) | La carpeta en la que estás, con integración en la shell y un lanzador para los IDEs, y si no, una cuenta por defecto | No, solo Claude | Una carpeta por cuenta; `import` adopta una existente |
| [agys](https://github.com/Andiedie/agys) | `agys work` arranca un perfil por terminal, o muestra un selector | No, solo Antigravity | Cada perfil guarda su login en un archivo de su carpeta, el mismo método que usa accenv |
| [aiacc](https://github.com/CarlosDanielDev/aiacc) | Un lanzador por cuenta, elegido por nombre (`claude-work`) | No | Apunta `CLAUDE_CONFIG_DIR`/`CODEX_HOME` a la carpeta de la cuenta |
| [agenv](https://github.com/combinatrix-ai/agenv) | `agenv run` con valores por defecto globales o por proyecto; cada perfil tiene su propia instalación del agente | No, un agente por perfil | Cada perfil tiene su propia carpeta del agente |
| [caam](https://github.com/Dicklesworthstone/coding_agent_account_manager) | Guarda y restaura los archivos de login para cambiar al instante, pensado para rotar suscripciones al llegar al límite; también perfiles aislados y asociaciones por proyecto | Por herramienta | Copia archivos de login dentro y fuera de un almacén |

Dónde encaja accenv: no es el primero en cambiar de cuenta, y hace menos que varios de estos (no detecta el dueño de git, no cambia de cuenta solo, no soporta Gemini CLI ni Windows). Lo que aporta es la combinación de **grupos que mezclan cuentas de agentes distintos y reutilizan un mismo login en varios grupos**, **ejecutables reales por grupo que sirven para cualquier proceso** y **una regla estricta: nunca usa una cuenta que no elegiste**. No hay cuenta por defecto de reserva, quita las variables que se impondrían y no toca archivos de credenciales.

## Desinstalar

```sh
rm -rf ~/.accenv/shims ~/.accenv/config.toml ~/.accenv/.lock
rm ~/.local/bin/accenv        # o: cargo uninstall accenv. Después quita la línea del PATH del archivo de tu shell
```

Las carpetas que registraste con `--dir` se quedan como estaban. Las cuentas creadas por accenv, con sus logins e historial, están en `~/.accenv/accounts`: borra esa carpeta solo si ya no las quieres.

## Cómo se ha hecho

El diseño, el alcance y los criterios de aceptación son míos. La implementación se escribió con agentes de programación, trabajando contra esas pruebas de aceptación: cada comportamiento descrito tiene una prueba en [`tests/acceptance.rs`](tests/acceptance.rs) que usa CLIs simulados y un `HOME` temporal, nunca cuentas reales.

## Desarrollo

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

¿Quieres ayudar? Empieza por [CONTRIBUTING.md](CONTRIBUTING.md) (en inglés; puedes escribir en español). Las reglas para agentes están en [AGENTS.md](AGENTS.md).

accenv es un proyecto independiente, sin relación con Anthropic, OpenAI ni Google.

## Licencia

[MIT](LICENSE)
