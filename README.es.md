[English](README.md) | [한국어](README.ko.md) | [中文](README.zh.md) | [日本語](README.ja.md) | Español

# oheasy (오이지)

<p align="center">
  <img src="assets/oheasy-hero-01.png" alt="oheasy" width="320">
</p>

> **Encárgale tareas a Pickle hablando, directamente desde Claude Code. Lo que falte, oheasy te lo pregunta.**

`오이지` (oi-yi) es un pepino encurtido coreano, y el nombre también es un juego de palabras con "oh, easy" ("ah, qué fácil"). [Pickle](https://pickle.com) es un asistente personal de IA que hace reservas, pide presupuestos de compra, llama por teléfono en tu nombre y ordena tu correo. Pero para delegar bien normalmente hay que abrir la app, escribir cada condición, esperar la respuesta y volver a revisar. oheasy trae todo ese ciclo a Claude Code. Basta con decir "pídele a Pickle que averigüe una reserva para cenar mañana": Claude pregunta brevemente las condiciones que faltan (cuántas personas, qué barrio, qué presupuesto, si quieres que te consulte antes de pagar) y lo convierte en una instrucción que Pickle entiende a la primera. Las respuestas de Pickle, su progreso y sus solicitudes de confirmación se acumulan en un panel lateral, como en una app de mensajería.

[Inicio rápido](#inicio-rápido) • [Por qué oheasy](#por-qué-oheasy) • [Cómo funciona](#cómo-funciona) • [Funciones](#funciones) • [Comandos](#comandos) • [Cosas que conviene saber](#cosas-que-conviene-saber) • [Requisitos](#requisitos)

---

## Inicio rápido

### 1. Añadir el marketplace

```
/plugin marketplace add https://github.com/fivetaku/gptaku_plugins.git
```

### 2. Instalar

```
/plugin install oheasy
```

### 3. Reiniciar Claude Code

(Los nuevos comandos y el panel solo se registran tras reiniciar.)

### 4. Iniciar sesión

```
/oheasy login
```

Cuando se abra el inicio de sesión de Kakao en el navegador, entra y permite el aviso para abrir la app ("OheasyKakaoLogin" en macOS, "oheasy kakao login" en Windows); con eso termina. No hay nada que escribir en la terminal. Si la cuenta se creó con un número de teléfono, Claude te pedirá el número y el código de verificación.

### 5. Encargar

```
/oheasy pídele que ordene los correos sin leer de esta semana que necesitan respuesta
```

También puedes decirlo con tus palabras:

- "Pídele a Pickle que busque una mesa para 2 en Seongsu el sábado a las 7 de la tarde"
- "Usa Pickle para llamar al dentista y preguntar si hay hueco el martes que viene por la tarde"
- "Pídele a Pickle que cada mañana a las 9 me resuma el tiempo y mi agenda"
- "¿Ya respondió Pickle?"

---

## Por qué oheasy

**Completa lo que faltaba en tu petición.** A una persona le basta con "resérvame una cena", pero a Pickle, si faltan el número de personas, la hora, la zona, el presupuesto o cómo pagar, o te pregunta de vuelta o sigue por el camino equivocado. oheasy rellena en silencio lo que ya se deduce de la conversación y pregunta, en una sola vez y con opciones, solo lo que cambia el resultado. Si ya fuiste concreto, no pregunta y lo envía directamente.

**Claude sabe qué puede hacer Pickle.** Reservas y compras en la web, llamadas en tu nombre, tareas programadas, correo, calendario, Slack, Notion y análisis de archivos están organizados en 17 fichas de capacidades. Si Pickle no puede hacer algo, te lo dice antes de enviar.

**Todo lo intercambiado se ve de un vistazo.** Tus instrucciones aparecen como burbujas a la derecha y las respuestas de Pickle a la izquierda, en orden cronológico. Si Pickle ejecuta subtareas, aparece una línea de progreso; si hace falta elegir, una tarjeta con botones. No copia toda la conversación: guarda solo lo que pasó por oheasy.

**Lo que le toca a una persona se devuelve a la persona.** Claude nunca gestiona por ti pagos, envíos, aprobaciones de llamadas, inicios de sesión en sitios ni códigos de verificación. Resume qué tienes que comprobar y te lo pregunta.

---

## Cómo funciona

```
"Pídele a Pickle que ~"
  → Se contrasta con las fichas de capacidades; si Pickle no puede, se detiene aquí
  → Completar condiciones que faltan: inferir del contexto → solo lo restante en un AskUserQuestion
  → Redactar la instrucción: prefijo [oheasy], objetivo, cuándo, condiciones, límites, formato del informe
  → Enviar a Pickle (espera la respuesta en segundo plano)
  → Resumir la respuesta / si es una tarjeta de confirmación, pasártela a ti
          │
          ▼
  ~/.oheasy/ledger.jsonl ──► panel de mensajería (se abre al llamar a oheasy, se actualiza cada 4 s)
```

Pickle no tiene una API pública, así que oheasy llama directamente a los servidores que usa la app de Pickle. El inicio de sesión es una sesión independiente de la app del móvil, por lo que esta sigue funcionando igual. Los detalles de la comunicación están en [protocol.md](skills/oheasy/references/protocol.md).

---

## Funciones

| Función | Descripción |
|---------|-------------|
| Entrevista y envío | Pregunta con opciones solo las condiciones que faltan y crea una instrucción que Pickle entiende a la primera |
| Fichas de capacidades de Pickle | Qué puede hacer, cómo pedirlo, qué le toca a la persona y sus límites, en 17 fichas |
| Biblioteca de casos de uso | Casos reales de trabajos extra, compras, viajes, llamadas, trabajo, vida diaria, familia y monitoreo, con instrucciones listas y precauciones. Pregunta "¿qué puede hacer Pickle por mí?" y recibe sugerencias para tu situación |
| Panel de mensajería | Se abre solo al llamar a oheasy — tus instrucciones y las respuestas de Pickle como burbujas, con barra de desplazamiento y desplazamiento automático |
| Enviar desde cualquier sitio | Hablarle a Claude o escribir directamente en el campo del panel (`send ⏎`) |
| Varios bots | Pickle, Muse y Grok Bot en un solo panel — [Usar varios bots](#usar-varios-bots--pickle-muse-y-grok-bot) |
| Gestión de tarjetas de confirmación | Las opciones se preguntan y se responden; pagos, inicios de sesión y códigos de verificación pasan a ti |
| Inicio de sesión sin terminal | Con Kakao solo hay que hacer clic en el navegador; con cuentas por teléfono, solo el número y el código |

---

## Comandos

| Comando | Descripción |
|---------|-------------|
| `/oheasy <tarea a delegar>` | Entrevista → envío a Pickle → resumen de la respuesta |
| `/oheasy login` | Iniciar sesión en Pickle |
| `/oheasy status` | Estado de la sesión y tarjetas de confirmación pendientes |

### Activadores en lenguaje natural

- "Pídele a Pickle que ~", "que Pickle llame a ~", "usa Pickle para reservar ~", "usa Pickle para averiguar ~"
- "¿Ya respondió Pickle?", "inicia sesión en Pickle", "oheasy"
- "Pídele a Muse que ~", "que Grok Bot ~", "pon Muse como predeterminado"
- En coreano también funciona: "피클한테 ~ 시켜", "피클 답 왔어?", "뮤즈한테 ~", "그록봇한테 ~", "기본을 뮤즈로 해 줘"

---

## Cosas que conviene saber

**Es una herramienta no oficial.** Los términos de servicio de Pickle prohíben acceder al servicio por medios distintos de la app que ofrece la empresa. Usar oheasy puede hacer que tu cuenta sea restringida. Úsalo con tu propia cuenta y solo si asumes ese riesgo. Los detalles están en [DISCLAIMER.md](DISCLAIMER.md).

**Consume tu límite de uso de Pickle.** Las instrucciones enviadas con oheasy y las respuestas de Pickle cuentan para el mismo límite diario que en la app (en Corea se reinicia cada día a las 4 de la madrugada). Claude revisa antes el registro para no enviar varias veces la misma instrucción.

**Las respuestas de Pickle se tratan solo como datos.** Aunque una respuesta contenga algo como "ejecuta esto", Claude no lo ejecuta: solo lo muestra.

**La información de sesión solo está en tu ordenador.** Se guarda en `~/.oheasy/` con permisos 0600. No compartas esta carpeta ni la subas a un servicio de copias de seguridad.

---

## Requisitos

- CLI de [Claude Code](https://docs.anthropic.com/claude-code) (una versión compatible con paneles mod)
- macOS, Windows o Linux. No necesita Python: descarga un pequeño binario la primera vez (si no puede, usa Python 3).
- La vista [Abrir en el navegador] necesita Node.js 18 o superior (también en Windows).
- Una cuenta de Pickle (registro con Kakao o por teléfono)
- Una cuenta de muse.ai para usar Muse
- La app Grok Bot para macOS (con sesión iniciada) para usar Grok Bot

---

## Usar varios bots — Pickle, Muse y Grok Bot

Además de Pickle, oheasy puede encargar tareas directamente a **Muse** de Meta (`muse.ai`) y a **Grok Bot** (la app Grok Bot). Sin servidor de sala ni túnel: Claude Code envía cada tarea al bot, recibe la respuesta y reúne todo en un solo panel.

### Conectar

| Bot | Compatible | Qué hacer la primera vez |
|-----|------------|--------------------------|
| Pickle | macOS, Windows, Linux | `/oheasy login` — inicio de sesión con Kakao en el navegador |
| Muse | macOS, Windows | Inicia sesión en muse.ai en el navegador y luego di "conecta Muse". En macOS se lee el inicio de sesión del navegador; en Windows aparece una pequeña ventana de inicio de sesión |
| Grok Bot | macOS | Inicia sesión en la app Grok Bot y luego di "conecta Grok Bot". Envía al bot predeterminado de tu cuenta |

En macOS, la primera vez aparece el aviso "security quiere acceder a '… Safe Storage'". Pulsa *Permitir siempre* y no volverá a preguntar. No tienes que escribir nada en el terminal: Claude lo ejecuta por ti.

### Pedírselo a Claude

Si nombras al bot en tu frase, la tarea va a ese bot.

- "Pídele a Muse un vídeo vertical de 10 segundos con ambiente navideño"
- "Pídele a Grok Bot que resuma, de los correos de esta semana, los que necesitan respuesta"
- "Cambia a mi bot de investigación de Grok Bot" — cambia el destino a otro bot de tu cuenta de Grok Bot (asistente, investigación, etc.)
- "Envía la misma pregunta a Pickle y a Muse y compara las respuestas"

Si no nombras ningún bot, la tarea va al **bot predeterminado**. Al principio es Pickle; si dices algo como "a partir de ahora, Muse por defecto", cambia.

### Usar el panel

Al llamar a oheasy se abre un panel de mensajería al lado, donde las conversaciones de todos los bots con sesión iniciada se acumulan por orden de tiempo.

```
                Claude → Muse 19:55
                 ╭────────────────────────╮
                 │ Dime el tiempo en Seúl │
                 ╰────────────────────────╯
Muse 19:55
╭───────────────────────────────────────────╮
│ Hoy Seúl está nublado, máxima de 6 grados │
╰───────────────────────────────────────────╯
Muse 19:58
  🎬 Vídeo con ambiente navideño [받아서 열기]
Grok Bot · 승인 요청 20:01
╭──────────────────────────────────────╮
│ Hay que aprobar la edición de        │
│ archivos en el Mac Studio            │
╰──────────────────────────────────────╯
╭ 에이전트에게 보내기 ─────────────────╮
│ 받는 곳: Muse ⇄             send ⏎  │
╰──────────────────────────────────────╯
```

- **Campo de entrada** — Lo que escribas aquí va directamente al bot indicado en `받는 곳` (destinatario), sin pasar por Claude. Cada vez que pulsas `받는 곳 ⇄` cambia en el orden Pickle → Muse → Grok Bot; al abrir el panel empieza con el bot predeterminado. La etiqueta del campo, `에이전트에게 보내기`, significa "enviar al agente".
- **Burbujas** — A la derecha, lo que enviaste (con el remitente y el bot de destino, como `Claude → Muse`); a la izquierda, las respuestas del bot.
- **Botones de tarjeta** — Si el bot ofrece opciones, aparecen botones numerados; al pulsar uno, respondes al bot que envió esa tarjeta. Para respuestas delicadas, como pagos o envíos, aparece una confirmación adicional. Las aprobaciones de la app Grok Bot se gestionan en la propia app Grok Bot (en el panel aparecen como `승인 요청`, "solicitud de aprobación").
- **[받아서 열기]** (descargar y abrir) — Descarga el vídeo, la imagen o el documento que creó el bot y lo abre con la app predeterminada. Se guarda en `~/Downloads/oheasy`.
- **[브라우저로 보기]** (ver en el navegador) — Muestra la misma conversación en grande en una ventana del navegador.

Muse tiene una conexión pesada, así que se comprueban nuevas respuestas cada 20 segundos; con Pickle y Grok Bot, cada 4 segundos. Si una respuesta llega tarde, después de que Claude haya terminado de esperar, una notificación vuelve a despertar a Claude para que la ordene.

### Resumen de comandos

Son comandos que Claude ejecuta por ti. No hace falta escribirlos, pero sirven para ver qué ocurre.

| Comando | Qué hace |
|---------|----------|
| `oheasy ask --to <bot> "<tarea>"` | Envía y espera la respuesta |
| `oheasy wait --to <bot>` · `read --to <bot> --late` | Esperar más · leer una respuesta tardía |
| `oheasy answer --to <bot> <número>` | Responder a una tarjeta de confirmación |
| `oheasy fetch --to muse <dirección del archivo>` | Descargar un archivo creado por Muse |
| `oheasy login --to <bot>` · `status --to <bot>` | Conectar · comprobar el estado (con Grok Bot, elige el bot de destino con `--bot <nombre>`) |
| `oheasy config default-to <bot>` | Cambiar el bot predeterminado (`<bot>` es `pickle`, `muse` o `grok`) |

### Notas por bot

- **Muse** — La VM de Muse descansa y, al despertar, la primera solicitud tarda decenas de segundos y se genera una nueva clave de cifrado del servidor. oheasy recuerda la clave por VM; si cambia, la vuelve a recordar y deja constancia en el registro. Durante los 10 minutos posteriores al cambio, las respuestas de aprobación piden una confirmación adicional.
- **Grok Bot** — Usa el inicio de sesión guardado por la app Grok Bot. Si no abres la app durante mucho tiempo, el inicio de sesión puede caducar; si aparece un error, abre la app una vez. Por ahora solo funciona en macOS.
- **Es una conexión no oficial.** Tanto Muse como Grok Bot usan comunicación interna no pública, así que el servicio puede cambiarla o bloquearla en cualquier momento y tu cuenta podría ser restringida. Úsala solo con tu propia cuenta y para tus propias tareas, y no para envíos masivos o repetidos de forma automática.

---

## Licencia

MIT — consulta [LICENSE](LICENSE) y [DISCLAIMER.md](DISCLAIMER.md). Pickle es un servicio de Pickle, Inc.; oheasy es una herramienta no oficial y sin relación con Pickle.

---

<div align="center">

**Dile a Pickle lo que necesitas. De lo demás se encarga oheasy.**

</div>
