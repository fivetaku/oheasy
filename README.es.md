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
- En coreano también funciona: "피클한테 ~ 시켜", "피클 답 왔어?"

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

---

## Meta Muse (no oficial, beta)

oheasy también puede delegar tareas al agente personal de Meta, **Muse** (`muse.ai`). Añade `--to muse` a cualquier comando (p. ej. `oheasy ask --to muse "…"`). El panel y `oheasy view` combinan los mensajes de Pickle y Muse por orden de tiempo e indican quién los envió.

- En macOS lee tu sesión de muse.ai desde navegadores Chromium o Firefox; la primera vez, si `security` pide leer la clave "Safe Storage", elige *Permitir siempre*. En Windows abre una pequeña ventana de inicio de sesión WebView2. Si nada funciona, pega la línea `Cookie` en `oheasy login --to muse --cookie-stdin`.
- Las solicitudes de aprobación de Muse aparecen como tarjetas con las opciones del propio Muse.
- La clave del servidor se fija por VM; cuando la VM se reactiva y la clave cambia, se vuelve a fijar, se registra y durante 10 minutos las aprobaciones requieren tu confirmación (`OHEASY_MUSE_STRICT_PIN=1` para detenerse).
- **Es una reimplementación no oficial.** Meta puede cambiarla o bloquearla y tu cuenta podría ser restringida. Úsala solo con tu cuenta, para tus tareas, y nunca para envíos masivos o automatizados.

---

## Licencia

MIT — consulta [LICENSE](LICENSE) y [DISCLAIMER.md](DISCLAIMER.md). Pickle es un servicio de Pickle, Inc.; oheasy es una herramienta no oficial y sin relación con Pickle.

---

<div align="center">

**Dile a Pickle lo que necesitas. De lo demás se encarga oheasy.**

</div>
