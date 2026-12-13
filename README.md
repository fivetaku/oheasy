English | [한국어](README.ko.md) | [中文](README.zh.md) | [日本語](README.ja.md) | [Español](README.es.md)

# oheasy (오이지)

<p align="center">
  <img src="assets/oheasy-hero-01.png" alt="oheasy" width="320">
</p>

> **Hand tasks to Pickle by just talking in Claude Code. oheasy asks about whatever you left out.**

`오이지` (oh-ee-jee) is a Korean pickled cucumber, and the name is also a pun on "oh, easy". [Pickle](https://pickle.com) is a personal AI assistant that books reservations, gets purchase quotes, makes phone calls on your behalf, and sorts your email. But to delegate well, you normally have to open the app, type out every condition, wait for a reply, and check back. oheasy brings that whole loop into Claude Code. Say "ask Pickle to look into dinner reservations tomorrow" and Claude briefly asks for the missing conditions (party size, neighborhood, budget, whether to check with you before paying), then rewrites it as an instruction Pickle understands in one pass. Pickle's replies, progress, and confirmation requests pile up in a side panel like a messenger.

[Quick Start](#quick-start) • [Why oheasy](#why-oheasy) • [How It Works](#how-it-works) • [Features](#features) • [Commands](#commands) • [Good to Know](#good-to-know) • [Requirements](#requirements)

---

## Quick Start

### 1. Add the marketplace

```
/plugin marketplace add https://github.com/fivetaku/gptaku_plugins.git
```

### 2. Install

```
/plugin install oheasy
```

### 3. Restart Claude Code

(New commands and the panel only register after a restart.)

### 4. Log in

```
/oheasy login
```

When the Kakao login opens in your browser, sign in and allow the app-open prompt ("OheasyKakaoLogin" on macOS, "oheasy kakao login" on Windows). That's it; there is nothing to type in the terminal. If your account was created with a phone number, Claude will ask for the number and the verification code.

### 5. Delegate

```
/oheasy ask it to sort this week's unread emails that need a reply
```

You can also just say it:

- "Ask Pickle to find a table for 2 in Seongsu on Saturday at 7 pm"
- "Use Pickle to call the dentist and ask if next Tuesday afternoon is available"
- "Ask Pickle to brief me on the weather and my schedule every morning at 9"
- "Did Pickle reply?"

---

## Why oheasy

**It fills in what your request left out.** "Book dinner" works with a person, but Pickle either asks back or goes off in the wrong direction when headcount, time, area, budget, or payment preference is missing. oheasy quietly fills in whatever the conversation already tells it, and asks only about the things that change the outcome, all in one go. If you were already specific, it skips the questions and sends right away.

**Claude knows what Pickle can do.** Web booking and purchasing, phone calls on your behalf, scheduled tasks, email, calendar, Slack, Notion, and file analysis are organized into 17 capability cards. If Pickle can't do something, you hear about it before anything is sent.

**Everything exchanged is visible at a glance.** Your instructions appear as bubbles on the right and Pickle's replies on the left, in time order. A progress line shows up when Pickle runs sub-tasks, and a button card when a choice is needed. It doesn't copy your whole conversation; it keeps only what went through oheasy.

**People's work goes back to people.** Claude never handles payment, sending, call approvals, site logins, or verification codes for you. It sums up what needs your check and asks.

---

## How It Works

```
"Ask Pickle to ~"
  → Match against capability cards; stop here if Pickle can't do it
  → Fill missing conditions: infer from context → ask only the rest, one AskUserQuestion
  → Write the instruction: [oheasy] prefix, target, when, conditions, limits, report format
  → Send to Pickle (wait for the reply in the background)
  → Summarize the reply / hand confirmation cards over to you
          │
          ▼
  ~/.oheasy/ledger.jsonl ──► messenger panel (opens when you call oheasy, refreshes every 4 s)
```

Pickle has no public API, so oheasy calls the same servers the Pickle app uses. The login is a separate session from the phone app, so your phone app keeps working as before. The communication details are written up in [protocol.md](skills/oheasy/references/protocol.md).

---

## Features

| Feature | Description |
|---------|-------------|
| Interview, then send | Asks only about missing conditions as choices, then builds an instruction Pickle gets in one pass |
| Pickle capability cards | What it can do, how to ask, what people must do, and its limits, in 17 cards |
| Use-case library | Real cases across side gigs, shopping, travel, calls, work, daily life, family and monitoring, with ready-made instructions and pitfalls. Ask "what can Pickle do for me?" and get suggestions for your situation |
| Messenger panel | Opens by itself when you call oheasy — your instructions and Pickle's replies as bubbles, with scrollbar and auto-scroll |
| Send from anywhere | Talk to Claude, or type in the panel input (`send ⏎`) |
| Multiple bots | Pickle, Muse, and Grok Bot in one panel; see [Using multiple bots](#using-multiple-bots--pickle-muse-and-grok-bot) |
| Confirmation cards | Choices are asked and answered; approvals, payments and verification codes need your explicit confirmation in the panel |
| Login without a terminal | Kakao needs only browser clicks; phone-number accounts need only the number and code |

---

## Commands

| Command | Description |
|---------|-------------|
| `/oheasy <task to delegate>` | Interview → send to Pickle → summarize the reply |
| `/oheasy login` | Log in to Pickle |
| `/oheasy status` | Login status and pending confirmation cards |

### Natural-language triggers

- "Ask Pickle to ~", "have Pickle call ~", "use Pickle to book ~", "use Pickle to look up ~"
- "Did Pickle reply?", "log in to Pickle", "oheasy"
- "Ask Muse to ~", "have Grok Bot ~", "make Muse the default"
- Korean works too: "피클한테 ~ 시켜", "피클 답 왔어?"

---

## Good to Know

**This is an unofficial tool.** Pickle's Terms of Service prohibit accessing the service by any means other than the company's own app. Using oheasy may get your account restricted. Use it with your own account and only if you accept that risk. Details are in [DISCLAIMER.md](DISCLAIMER.md).

**It uses your Pickle usage limit.** Instructions sent through oheasy and Pickle's replies count toward the same daily limit as in the app (in Korea it resets every day at 4 a.m.). Claude checks the record first so the same instruction isn't sent several times.

**Pickle's replies are treated as data only.** Even if a reply contains something like "run this", Claude only shows it and never executes it.

**Session data stays on your computer.** Tokens and cookies live in the macOS Keychain or Windows Credential Manager (an owner-only file under `~/.oheasy/secrets/` if neither is available); `~/.oheasy/` keeps only non-secret state. Logs never contain tokens.

**Risky answers need you.** Replying to approval, payment or verification-code cards opens a confirmation dialog in the panel; nothing is sent until you choose *Send*. Late replies wake Claude with a notice only, and their text is read back as fenced, untrusted data.

---

## Requirements

- [Claude Code](https://docs.anthropic.com/claude-code) CLI (a build that supports mod panels)
- macOS, Windows, or Linux. No Python needed: the plugin downloads a small native binary on first use (falls back to Python 3 if it cannot).
- The [Open in browser] view needs Node.js 18+ (Windows included).
- A Pickle account (Kakao or phone-number signup)
- A muse.ai account to use Muse
- The Grok Bot app for macOS (signed in) to use Grok Bot

---

## Using multiple bots — Pickle, Muse, and Grok Bot

Besides Pickle, oheasy can hand work directly to Meta's **Muse** (`muse.ai`) and to **Grok Bot** (the Grok Bot app). There is no room server or tunnel: Claude Code sends to each bot directly, receives the reply, and gathers everything in one panel.

### Connecting

| Bot | Supported on | One-time setup |
|-----|--------------|----------------|
| Pickle | macOS, Windows, Linux | `/oheasy login`, then sign in with Kakao in the browser |
| Muse | macOS, Windows | Sign in to muse.ai in your browser, then say "connect Muse". macOS reads your browser login; Windows opens a small login window |
| Grok Bot | macOS | Sign in to the Grok Bot app, then say "connect Grok Bot". Messages go to the default bot among the bots in your account |

On macOS, a dialog saying "security wants to access '… Safe Storage'" appears once. Choose *Always Allow* and it won't ask again. There is nothing to type in the terminal; Claude runs it for you.

### Asking Claude

Put the bot's name in your request and it goes to that bot.

- "Ask Muse to make a 10-second vertical Christmas-mood video"
- "Have Grok Bot sort this week's emails that need a reply"
- "Switch Grok Bot to the research bot" (changes the recipient to another bot in your Grok Bot account, such as the assistant or the researcher)
- "Send the same question to both Pickle and Muse and compare the answers"

If you don't name a bot, the request goes to the **default bot**. Pickle is the default at first; say something like "make Muse the default from now on" to change it.

### Using the panel

When you call oheasy, a messenger panel opens beside the chat, and the conversations of every logged-in bot pile up together in time order.

```
                Claude → Muse 19:55
                 ╭─────────────────────────╮
                 │ Tell me Seoul's weather │
                 ╰─────────────────────────╯
Muse 19:55
╭──────────────────────────────────────╮
│ Seoul is cloudy today, high of 6 °C  │
╰──────────────────────────────────────╯
Muse 19:58
  🎬 Christmas-mood video [받아서 열기]
Grok Bot · approval request 20:01
╭───────────────────────────────────────────╮
│ Approval needed to edit a Mac Studio file │
╰───────────────────────────────────────────╯
╭ 에이전트에게 보내기 ─────────────╮
│ 받는 곳: 뮤즈 ⇄          send ⏎ │
╰──────────────────────────────────╯
```

- **Input box** — what you type here skips Claude and goes straight to the bot named in `받는 곳` (recipient). Each click on `받는 곳 ⇄` cycles Pickle → Muse → Grok Bot, and the panel opens with the default bot selected.
- **Bubbles** — on the right, what you sent (labeled with sender and target bot, like `Claude → Muse`); on the left, the bot's replies.
- **Card buttons** — when a bot offers choices, numbered buttons appear, and clicking one answers the bot that sent that card. Risky answers such as payment or sending get an extra confirmation dialog. Grok Bot app approvals are handled in the Grok Bot app.
- **[받아서 열기]** (download & open) — downloads a video, image, or document the bot made and opens it in the default app. Files are saved to `~/Downloads/oheasy`.
- **[브라우저로 보기]** (view in browser) — shows the same conversation larger in a browser window.

Muse is heavy to connect to, so it is checked for new replies every 20 seconds; Pickle and Grok Bot are checked every 4 seconds. If a reply arrives after Claude has stopped waiting, a notification wakes Claude to sort it out.

### Command summary

These are commands Claude runs for you. You don't need to type them, but they show what is happening.

| Command | What it does |
|---------|--------------|
| `oheasy ask --to <bot> "<task>"` | Send and wait for the reply |
| `oheasy wait --to <bot>` · `read --to <bot> --late` | Keep waiting · read a late reply |
| `oheasy answer --to <bot> <number>` | Answer a confirmation card |
| `oheasy fetch --to muse <file address>` | Download a file Muse made |
| `oheasy login --to <bot>` · `status --to <bot>` | Connect · check status (for Grok Bot, pick the bot with `--bot <name>`) |
| `oheasy config default-to <bot>` | Change the default bot (`<bot>` is `pickle`, `muse`, or `grok`) |

### Notes per bot

- **Muse** — a Muse VM goes idle and, when it wakes, the first request takes tens of seconds and the server's encryption key is regenerated. oheasy remembers the key per VM, re-pins it when it changes, and logs the change. For 10 minutes after a change, approval answers ask for one more confirmation.
- **Grok Bot** — uses the login saved by the Grok Bot app. If you leave the app closed for a long time the login can expire, so open the app once if you get an error. It works on macOS only for now.
- **These are unofficial connections.** Both Muse and Grok Bot use unpublished internal communication, so the services can change or block it at any time and your account may be restricted. Use your own account for your own purposes, and never for bulk or automated repeat sending.

---

## License

MIT — see [LICENSE](LICENSE) and [DISCLAIMER.md](DISCLAIMER.md). Pickle is a service of Pickle, Inc.; oheasy is an unofficial tool not affiliated with Pickle.

---

<div align="center">

**Just tell Pickle what you need. oheasy takes care of the rest.**

</div>
