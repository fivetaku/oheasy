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
| Confirmation cards | Choices are asked and answered; approvals, payments and verification codes need your explicit confirmation in the panel |
| Meta Muse (beta) | `--to muse` sends to Muse too; see [Meta Muse](#meta-muse-unofficial-beta) |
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

---

## Meta Muse (unofficial, beta)

oheasy can also hand tasks to Meta's personal agent **Muse** (`muse.ai`). Add `--to muse` to any command: `oheasy ask --to muse "…"`, `oheasy wait --to muse`, `oheasy answer --to muse 1`. The panel and `oheasy view` merge Pickle and Muse messages in time order and show who said what.

- **Pick the recipient in the panel** — the `받는 곳 ⇄` (recipient) button next to the input switches between Pickle and Muse; card buttons answer the bot that sent the card.
- **Files Muse makes** — videos, images and documents show up with a `[받아서 열기]` (download & open) button. From the CLI: `oheasy fetch --to muse <sandbox://workspace/…>` (saved to `~/Downloads/oheasy` by default).
- **Login without pasting** — macOS reads your existing muse.ai login from Chromium-family browsers (Chrome, Arc, Comet, Aside, Brave, Edge) or Firefox; the first time, macOS asks once whether `security` may read that browser's "Safe Storage" key — choose *Always Allow*. Windows opens a small WebView2 login window (Chrome/Edge cookies there are app-bound and cannot be read). If neither works, paste the muse.ai `Cookie` line into `oheasy login --to muse --cookie-stdin`.
- **Muse approvals become cards.** When Muse asks for permission (send an email, book, pay), the request appears as a card with Muse's own options.
- **Server key pinning.** oheasy remembers the Muse gateway's encryption key per VM. Muse VMs regenerate it when they wake up, so a changed key is re-pinned and logged; for 10 minutes after a change, approval decisions need your confirmation. Set `OHEASY_MUSE_STRICT_PIN=1` to stop instead.
- **This is an unofficial reimplementation** of Muse's private protocol. Meta may change or block it at any time and your account may be restricted. Use your own account, for your own tasks, and never for bulk or automated messaging.

---

## License

MIT — see [LICENSE](LICENSE) and [DISCLAIMER.md](DISCLAIMER.md). Pickle is a service of Pickle, Inc.; oheasy is an unofficial tool not affiliated with Pickle.

---

<div align="center">

**Just tell Pickle what you need. oheasy takes care of the rest.**

</div>
