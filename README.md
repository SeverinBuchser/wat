<p align="center"><img src="packaging/icons/hicolor/256x256/apps/wat.png" alt="wat's icon" width="128" height="128"></p>

# wat

An agent-first questioning app.

When an agent has several questions for you (a grilling session, triaging issues, a design review, a spec interview), it sends them to wat as a round. wat lives in your menu bar: you answer in its window, and the agent gets your answers as JSON. Questions can carry HTML, so an agent can ask about a diagram, a table or code.

```
agent ──round.json──▶ wat (CLI) ──▶ wat (menu bar app) ──▶ you
agent ◀──answers JSON── wat (CLI) ◀──────── Submit ──────── you
```

> Status: early development.

## Install

On Linux (x86_64 or arm64) or macOS (Apple Silicon or Intel):

```sh
curl -fsSL https://raw.githubusercontent.com/SeverinBuchser/wat/main/install.sh | bash
```

It installs the latest stable release from [GitHub Releases](https://github.com/SeverinBuchser/wat/releases), after checking it against the release's `SHA256SUMS`, and never asks for sudo. To install a given release, pre-releases included, name its tag: `curl -fsSL … | WAT_VERSION=v0.1.0-rc.1 bash`. Run it again to replace the install in place.

There's one binary: it is both the `wat` CLI that agents call and the wat app. Run it with no arguments to open the app. The script puts it here:

- **Linux**: `~/.local/bin/wat`, and under your data home (`$XDG_DATA_HOME`, `~/.local/share` by default) the `applications/wat.desktop` launcher entry and the icon in `icons/hicolor/`.
- **macOS**: `~/Applications/wat.app`, and a `~/.local/bin/wat` symlink to the binary inside it, so the CLI and the app stay one binary.

`~/.local/bin` must be on your `PATH`, both for agents and for the Linux launcher entry, which runs `wat`. The script prints the line to add when it isn't; it doesn't edit your shell's startup files.

Check the install with `wat --version`.

If you built wat from source before, the script warns about the old `/Applications/wat.app`: remove it, and quit a running copy (**Quit wat** in its menu) so the next round starts the new one.

### Installing by hand

Download the asset for your platform and `SHA256SUMS` from [GitHub Releases](https://github.com/SeverinBuchser/wat/releases), and check the asset with `sha256sum -c --ignore-missing SHA256SUMS` (`shasum -a 256 -c --ignore-missing SHA256SUMS` on macOS). Install it to the same places the script does, so that self-update can replace it later.

#### Linux (Wayland or X11)

The `x86_64-unknown-linux-gnu` (x86_64) and `aarch64-unknown-linux-gnu` (arm64) tarballs each hold the `wat` binary, a `wat.desktop` launcher entry and the `icons/hicolor` tree with the icon. The binary is built on Ubuntu 24.04, so it needs glibc 2.39 or newer, and it needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0` on Debian and Ubuntu) and, for the menu bar icon, `libayatana-appindicator3-1`. GNOME shows the icon only with an AppIndicator extension.

```sh
tar -xzf wat-<version>-<target>.tar.gz
cd wat-<version>-<target>
install -Dm755 wat ~/.local/bin/wat
data=${XDG_DATA_HOME:-$HOME/.local/share}
install -Dm644 wat.desktop "$data/applications/wat.desktop"
for icon in icons/hicolor/*/apps/wat.png; do
    install -Dm644 "$icon" "$data/$icon"
done
```

#### macOS (Apple Silicon or Intel)

The `aarch64-apple-darwin` (Apple Silicon) and `x86_64-apple-darwin` (Intel) zips each hold `wat.app`. Unzip it and move it to `~/Applications`, then link the binary inside the bundle onto your `PATH`:

```sh
mkdir -p ~/Applications ~/.local/bin
mv wat.app ~/Applications/
ln -sf ~/Applications/wat.app/Contents/MacOS/wat ~/.local/bin/wat
```

The app isn't signed with an Apple Developer ID or notarized, so Gatekeeper blocks a copy downloaded in a browser on first launch ("wat can't be opened" or "is damaged"). Clear the quarantine flag once:

```sh
xattr -dr com.apple.quarantine ~/Applications/wat.app
```

Alternatively, try to open it once, then choose **Open Anyway** in System Settings > Privacy & Security.

## Updating

wat looks for a newer release at launch and then once a day. When there is one, it notifies you, and its menu bar menu offers **Install wat X.Y.Z**, which installs it in place after checking it against the release's `SHA256SUMS`; then **Restart to Run wat X.Y.Z** relaunches the app into it. An agent waiting on an open round during the restart gets an error and must run `wat` again. A stable install is offered stable releases only; a pre-release install is offered the newest release of either kind. **Check for Updates** in the same menu looks right away.

From a terminal, `wat update` does the same install, and tells a running app, whose menu then offers the restart. Agents' commands never look for updates.

To turn the daily check off, add this to `config.toml` (`~/.config/wat/` on Linux, `~/Library/Application Support/wat/` on macOS):

```toml
check_for_updates = false
```

Self-update replaces the install the running `wat` belongs to, so it needs to be able to write there. An install it can't write to is refused: reinstall with the install script instead.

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
     **Clear selection** unpicks every option; the typed text, if any, stays as the answer.
3. **Submit** becomes active once every question has a response. The window hides, and
   `wat` prints the answers and exits with code 0.

- On Linux the menu bar icon is white, for a dark panel. For a light panel, make it black in
  `config.toml` (`~/.config/wat/`) and restart wat:

  ```toml
  menu_bar_icon = "dark"
  ```

- Closing the window only hides it. To quit, use **Quit wat** in the menu bar icon's menu.
- Drafts survive closing the window, but not quitting wat: the app keeps them with their
  rounds.
- Several rounds can be open at once, one tab each, labelled with the agent's repo and
  branch (`source` in the round, filled in by `wat` when absent). A new round opens a
  tab without taking you away from the one you're answering.
- If the agent's repo has a `GLOSSARY.md` at its root, its terms are marked with a dotted
  underline wherever they appear in a round, in the capitalised form the glossary uses
  (`Round` and `Rounds`, not `round`). Hover or tap one to see its definition. Each entry is a
  `**Term**:` line followed by its definition; an `_Avoid_:` line is never shown.
- Closing a tab (×) drops that round without answering: its `wat` call prints
  `Abandoned: …` instead of the answers.

### Answering on another device

**Start Sharing** in the menu bar icon's menu shows a QR code. Scan it with your phone (or
open the link in any browser on the same network) to keep answering there: every round,
live, with the same drafts as the window. Type on one device and the other follows.

- Anyone with the link can answer while Sharing is on. The traffic is plain HTTP, so share
  only on networks you trust.
- Sharing stays on, with the same link, across restarts and updates, until you
  **Stop Sharing**. Starting it again makes a new link, and old links stop working.
- It follows your computer to a new network. Each other device then scans the QR code again
  (**Show QR Code…**).
- It listens on port 4778, or any free port if that one is taken, and only on the address
  of your computer's main network interface.

### Answering in yap

In a Terminal of [yap](https://github.com/SeverinBuchser/yap), a round opens as a Card in
yap instead of in wat's window, once wat's Plugin for yap is installed:

```sh
wat install-yap-plugin       # yap shows the Plugin's command and asks first
```

Agents run `wat` as before, and read the same answers.

- The app still keeps the round: it is in the menu bar's count, in the window's tabs and on
  other devices, but the window doesn't open and nothing notifies. Answer wherever you like;
  the first Submit wins, and the Card closes when the round ends elsewhere.
- yap shows the agent as blocked on the Card. Closing the Card drops the round without
  answering, as closing its tab does.
- Quitting yap keeps the round: the window opens with it, and the Card comes back when yap
  starts again. Stopping the agent with Ctrl+C leaves the Card open, as it leaves a tab.
- Without the Plugin, or with a yap that can't open it, the window opens as usual.
- `wat update` and the menu's **Install wat X.Y.Z** update an installed Plugin too.
- HTML questions render without a frame in a Card, still without scripts, and load images
  only as `data:` URLs.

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
| `questions[].format`     | no       | `"text"` (default): shown as-is, line breaks kept. `"html"`: rendered for visual questions such as SVG diagrams, tables, code or images. Scripts don't run (sandboxed iframe). It must fit the card's width without scrolling sideways: give SVGs a `viewBox` and no fixed `width`, and keep tables narrow. |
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

## Teach your agent

`wat agent-help` prints a guide for agents: the loop, the round and answer formats, and the exit codes. It is also an agent skill ([`skills/wat/SKILL.md`](skills/wat/SKILL.md)), so you can install it where your agent looks for skills, for example:

```sh
mkdir -p ~/.claude/skills/wat
wat agent-help > ~/.claude/skills/wat/SKILL.md
```

Run it again after each update: the guide changes with the CLI, and an installed copy doesn't follow on its own.

Agents without skills can run `wat agent-help` themselves: tell them to, in your project's agent instructions.

For a shorter version, paste this into your agent's instructions (AGENTS.md, CLAUDE.md, or a skill):

> When you have several questions for the user, ask them with `wat` instead of in chat.
> Write a round to a JSON file and run `wat <file>` as a background command (it blocks
> until the user submits), then parse the JSON on stdout.
> Keep rounds to about 3–10 questions, and give a `suggestion` whenever you have a
> recommendation. Give `options` (and `"multiple": true` for multiple select) when the
> answer is one of a known set. Use `"format": "html"` when a diagram, table or code makes a question
> clearer, and make it fit the card's width without scrolling sideways (SVGs get a `viewBox`, no fixed `width`). After each round:
> - Treat `approved` and `selected` as decisions (read the note in `text`, if any). Read each `answer`: it is a decision, or a question
>   back to you.
> - For each question back to you, answer it in the next round: re-ask the original question, put
>   the user's words in `previously`, your reply in the `body`, and update the `suggestion` if
>   your view changed.
> - Run another round if new questions came up. Stop when nothing is open.

## Development

Requires Node (see `.nvmrc`) and Rust (`rust-toolchain.toml` pins the version; `brew install rustup` or [rustup.rs](https://rustup.rs)). On Linux, install Tauri's [system dependencies](https://tauri.app/start/prerequisites/#linux) first.

```sh
npm ci
npm run dev                          # run the app with live reload of ui/
cargo test --workspace               # seams A to C
packaging/install_test.sh            # seam D: the install script
npm run build -- --bundles app       # macOS: target/release/bundle/macos/wat.app
npm run build -- --no-bundle         # Linux: target/release/wat
```

A release build must go through `npm run build` (the Tauri CLI), which embeds `ui/` in the binary. To install your own build on macOS, copy it over the installed one: `ditto target/release/bundle/macos/wat.app ~/Applications/wat.app`.

```
ui/index.html                the page: renders rounds, collects answers; also yap's Card
crates/wat-core              rounds, the inbox, the agents' endpoint and its client, the Card's Backend, self-update
crates/wat                   the Tauri app (menu bar, window) and the CLI
crates/wat-testkit           fixtures shared by the tests
packaging/                   release packaging and the install script's tests
```

Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) before you change code, and [`GLOSSARY.md`](GLOSSARY.md) and [`docs/adr/`](docs/adr/) for the terms and decisions. To release, merge the Release PR that release-please keeps open: it bumps the version and `CHANGELOG.md` from the Conventional Commits since the last release, and the release workflow then builds, publishes and installs it. For a pre-release, set `version` in `Cargo.toml` to it (`0.2.0-rc.1`) and push a matching tag (`v0.2.0-rc.1`).

## License

Licensed under the [MIT license](LICENSE-MIT).
