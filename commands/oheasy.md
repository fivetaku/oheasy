---
name: oheasy
description: "Claude Code로 피클을 더욱 쉽게 - 오이지"
argument-hint: "[피클에게 맡길 일 | login | status | pane]"
allowed-tools:
  - Bash
  - Read
---

# /oheasy Command

Hand a task to the user's Pickle assistant from Claude Code. Follow the workflow in
`${CLAUDE_PLUGIN_ROOT}/skills/oheasy/SKILL.md` — it is the instruction sheet for this command,
not reference material.

Run the first-run setup once:

```bash
bash "${CLAUDE_PLUGIN_ROOT}/setup/setup.sh" ask autoupdate
```

If that prints `STAR_ASK <lang>`, ask the GitHub-star question once via
AskUserQuestion in the language given, then record the answer with
`setup.sh star yes|no`. Otherwise say nothing about it.

If the output contains a line `AUTOUPDATE_ASK <lang>`: ask the user ONCE with AskUserQuestion, written in the language the user is using in this conversation (fall back to <lang> — ko/ja/en — only if the conversation gives no signal). Question: gptaku-plugins can update itself automatically so you always get fixes without running /plugin manually. Turn on auto-update? Options (2): "Turn on auto-update" / "Not now".
- "Turn on auto-update" → run `bash "${CLAUDE_PLUGIN_ROOT}/setup/setup.sh" autoupdate yes` (prints `AUTOUPDATE_SET <status>`; on `on`/`already` say it is enabled, otherwise say it could not be changed and point to /plugin → Marketplaces → gptaku-plugins → Turn on auto-update).
- "Not now" → run `bash "${CLAUDE_PLUGIN_ROOT}/setup/setup.sh" autoupdate no`.
If both STAR_ASK and AUTOUPDATE_ASK appear, put both questions in ONE AskUserQuestion call (two questions).

## Parse Arguments

| Argument | Action |
|----------|--------|
| (none) | Run `status` and act on what it shows, in this order: logged out → log in (SKILL.md §1), then re-run `status`; `open_cards > 0` → `view`, show the pending cards and handle them (SKILL.md §4); `pending_reply` true (a sent task ended without a reply) → run `wait 600` in the background and summarize when it returns; `waiting` true → another wait is already running, say so and don't start one. Nothing pending → ask what to hand to Pickle with AskUserQuestion, offering 3 likely tasks from `references/use-cases.md` (idea mode). |
| `login` | Log in (SKILL.md §1) — never ask the user to run a terminal command. |
| `status` | `bin/oheasy status`, then report login state and open approval cards in one line. |
| `pane` | Run `bin/oheasy status` — calling the CLI opens the messenger pane by itself. |
| anything else | Run `status` first; if logged out, log in (SKILL.md §1) and then continue. The task for Pickle → interview (SKILL.md §2) → send (§3) → approval cards (§4). |

`$ARGUMENTS` holds the raw input.

## Interview with AskUserQuestion

When SKILL.md §2 leaves slots that change the result, call the **AskUserQuestion tool** once
(up to 4 questions, 2–4 options each, the likeliest guess first marked "(추천)"). Do not ask
in plain chat text. Skip the interview when the request is already specific or the user said
to just send it.
