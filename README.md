# wat

An agent-first questioning app. When an agent has many questions for you (a grilling
session, a design review, a spec interview), it sends them to wat as a round. wat lives
in your menu bar. When a round arrives, it opens a window styled with the Aura Dark theme.
You answer the questions and click **Submit**, and the agent gets your answers as JSON.

```
agent ──round.json──▶ wat (CLI) ──▶ wat (menu bar app) ──▶ you
agent ◀──answers JSON── wat (CLI) ◀──────── Submit ──────── you
```

## Stack

- **Tauri 2.** A Rust shell around one plain HTML/CSS/JS page (`ui/index.html`). The app
  is about 10 MB, and the page needs no build step.
- **One binary, two roles.** With no arguments it is the menu bar app. With a file argument
  (`wat round.json`) it is the agent's client: it starts the app if needed, sends the round,
  waits until you submit, and prints the answers on stdout.
- The client and the app talk over `POST http://127.0.0.1:4777/round`. That request stays
  open until you submit. Requests must come from `127.0.0.1` or `localhost` and be sent as
  JSON, so web pages can't send rounds.

```
ui/index.html            the page: renders a round, collects answers
src-tauri/src/main.rs    app: menu bar icon, window, commands the page calls
src-tauri/src/server.rs  local endpoint that receives rounds
src-tauri/src/cli.rs     `wat <file>` client
src-tauri/src/round.rs   data formats + validation (with tests)
```

## Install

Requires Node and Rust (`brew install rustup && rustup default stable`).

```sh
./install.sh                      # builds, installs /Applications/wat.app, links ~/.local/bin/wat
```

It runs these steps (set `BIN_DIR` to link the CLI somewhere else):

```sh
npm install
npm run build                     # → src-tauri/target/release/bundle/macos/wat.app (+ .dmg)
ditto src-tauri/target/release/bundle/macos/wat.app /Applications/wat.app
ln -sf /Applications/wat.app/Contents/MacOS/wat ~/.local/bin/wat   # any directory on your PATH
```

The app is unsigned. The first time you open it from Finder, right-click it, choose
**Open**, then confirm.

## Usage

```sh
wat round.json        # or: cat round.json | wat -
```

1. The menu bar icon shows how many questions are waiting, and the window opens. If wat
   isn't the focused window, a notification (with sound) tells you a round arrived.
2. Each question can be answered in one of two ways:
   - **Approve suggestion**: accepts the agent's suggested answer (only shown when the
     question has a suggestion). Shortcut: ⌘/Ctrl+Enter on an unanswered question.
   - **Type or pick**: what you type is recorded as you go. It can also be a question back
     to the agent. On a question with options, picking sends the picked options (radio
     buttons for single select, checkboxes for multiple select), with the typed text as an
     optional note. With nothing picked, the typed text is sent as a free answer.
3. **Submit** becomes active once every question has a response. The window hides, and
   `wat` prints the answers and exits with code 0.

- Closing the window only hides it. To quit, use **Quit wat** in the menu bar icon's menu.
- Drafts survive closing the window.
- Several rounds can be open at once, one tab each, labelled with the agent's repo and
  branch (`source` in the round, filled in by `wat` when absent). A new round opens a
  tab without taking you away from the one you're answering.
- Closing a tab (×) drops that round without answering: its `wat` call prints
  `Abandoned: …` instead of the answers.

| Exit code | Meaning                                                                     |
|-----------|-----------------------------------------------------------------------------|
| 0         | Done: the answers as JSON on stdout, or `Abandoned: …` if the user closed the round. |
| 1         | The app couldn't be reached or quit (message on stderr).                    |
| 2         | Bad usage or invalid round file (message on stderr).                        |

## Input format: a round

```json
{
  "title": "Round 1: Session storage",
  "intro": "Four decisions before I write the auth module.",
  "questions": [
    {
      "id": "store",
      "title": "Where should sessions live?",
      "body": "We run 3 app instances, so in-memory sessions break on failover.",
      "suggestion": "Redis, with a 24h TTL."
    },
    {
      "id": "flow",
      "title": "Is this the login flow you want?",
      "format": "html",
      "body": "<svg>…</svg><p>Cookie: <code>HttpOnly; Secure</code></p>",
      "suggestion": "Yes, ship this flow."
    },
    {
      "id": "logout",
      "title": "Should logout end the session on every device?",
      "options": ["Yes, on every device", "No, only on this device"]
    },
    {
      "id": "events",
      "title": "Which events should be written to the audit log?",
      "options": ["Login", "Logout", "Failed login", "Password change"],
      "multiple": true
    }
  ]
}
```

| Field                    | Required | Notes |
|--------------------------|----------|-------|
| `title`, `intro`         | no       | Round heading and plain-text lead-in. |
| `source`                 | no       | Tab label. `wat` sets it to `repo · branch` of the current directory when absent. |
| `questions[].id`         | yes      | Unique within the round. The matching answer comes back under this id. |
| `questions[].title`      | yes      | The question itself, in one line. |
| `questions[].body`       | no       | Context for the question. |
| `questions[].format`     | no       | `"text"` (default): shown as-is, line breaks kept. `"html"`: rendered for visual questions such as SVG diagrams, tables, code or images. Scripts don't run (sandboxed iframe). |
| `questions[].suggestion` | no       | Your proposed answer. When it is set, the question gets an **Approve** button. |
| `questions[].previously` | no       | When re-asking: what the user answered last round. Shown above the question as "You said", so your reply in `body` reads in context. |
| `questions[].options`    | no       | Choices to pick from: non-empty, unique strings. Shown as radio buttons (single select). |
| `questions[].multiple`   | no       | `true` shows `options` as checkboxes (multiple select). Default `false`. Needs `options`. |

See [`examples/round.json`](examples/round.json).

## Output format: answers

```json
{
  "round": "19ac1f2e3b4",
  "answers": [
    { "id": "store",  "kind": "approved", "text": "Redis, with a 24h TTL." },
    { "id": "flow",   "kind": "answer",   "text": "Why SameSite=Lax and not Strict?" },
    { "id": "logout", "kind": "selected", "text": "", "selected": ["Yes, on every device"] },
    { "id": "events", "kind": "selected", "text": "Also log role changes.", "selected": ["Login", "Failed login"] }
  ]
}
```

- `answers` has exactly one entry per question, in the order of the questions.
- `kind`:
  - `approved`: the user accepted your suggestion. `text` is your suggestion, copied back so
    you don't need to look it up.
  - `answer`: the user's own text. It may be a question back to you instead of a decision.
  - `selected`: the user picked from `options`. `selected` lists the picks (exactly one
    unless `multiple`), and `text` is an optional note (`""` when empty).

## Instructions for the agent

The full agent skill lives in [`skills/wat/SKILL.md`](skills/wat/SKILL.md). For a shorter
version, paste this into your agent's instructions (AGENTS.md, CLAUDE.md, or a skill):

> When you have several questions for the user, ask them with `wat` instead of in chat.
> Write a round to a JSON file and run `wat <file>` as a background command (it blocks
> until the user submits), then parse the JSON on stdout.
> Keep rounds to about 3–10 questions, and give a `suggestion` whenever you have a
> recommendation. Give `options` (and `"multiple": true` for multiple select) when the
> answer is one of a known set. Use `"format": "html"` when a diagram, table or code makes a question
> clearer. After each round:
> - Treat `approved` and `selected` as decisions (read the note in `text`, if any). Read each `answer`: it is a decision, or a question
>   back to you.
> - For each question back to you, answer it in the next round: re-ask the original question, put
>   the user's words in `previously`, your reply in the `body`, and update the `suggestion` if
>   your view changed.
> - Run another round if new questions came up. Stop when nothing is open.

## Development

```sh
npm run dev     # run the app with live reload of ui/
npm test        # cargo test: validation of the round and answers formats
```
