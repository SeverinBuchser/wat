# Answer Rounds in yap, through a Plugin

An agent that runs in a Terminal of yap asks its Round there, as a Card, through wat's Plugin for yap (yap's ADR 0009 and 0013). Agents notice nothing: they run `wat round.json` and read the same output.

The App still keeps every Round, and the CLI still waits on the App for the Answers (ADR 0002). In a Terminal of yap (`YAP_TERMINAL` is set), the CLI names the Round's `id` itself and marks it as a Card, so the App leaves its window closed and doesn't notify. Once the Round is in the App, the CLI runs `yap plugin open wat --input '{"round":"<id>"}' --wait`, which shows the agent as blocked in yap, and ignores what it prints. When that command fails (no wat Plugin, a yap too old), or ends because yap quit, the CLI asks the App to show the Round, and the App opens its window and notifies as usual. The Round is also in the window and on Remotes, and the first Submit wins.

The Plugin's Backend is the `wat` binary itself, named in `plugin.json` by its full path and run as `wat yap-backend`. It is one more page following the Inbox: it reaches the App through the agents' endpoint, which gains the commands Remotes already send (`/api/rounds`, `drafts`, `save_draft`, `submit`, `close_round`) and a WebSocket of changes. It passes the Card's calls on, sends the Card the changes to its Round, and exits when the Round ends, which closes the Card. When the Card closes, yap writes `closed` to the Backend, which abandons the Round. yap writes `closed` when it quits too, but sends SIGTERM right after it, where closing a Card waits a second; so the Backend waits a moment after `closed` before it abandons the Round, and yap quitting ends it first. The Round stays in the App, and the Card comes back with yap's Layout. That moment is a guess at yap's timing; a yap that stopped writing `closed` as it quits would make it unneeded.

The Card's page is the window's own `index.html`, with a third transport beside Tauri and HTTP: `yap.send` and `receive`. `wat install-yap-plugin` cuts the page's script out into `plugin.js`, since yap runs only that, and hands the folder to `yap plugin install`. `index.html` keeps no build step.

HTML Questions render in a shadow root in a Card, not in an iframe, which amends ADR 0003 there. yap removes the frames a Plugin's page adds, and its page's policy runs only yap's and the Plugin's own script, so a Question's `<script>` and `on…` attributes still don't run, and its images load only as `data:` URLs.

## Considered Options

- **The CLI relays everything** (`yap plugin open --wait --messages`, passing Drafts both ways, printing the Answers yap prints): needs no Backend, but the Answers would come from yap rather than the App, and the Round would end with the CLI.
- **The Backend posts the Round**: then the Round would live as long as the Backend, and a Card restored with the Layout would post it again.
- **Changes as a streamed HTTP response**: keeps the JSON-only rule, but `tiny_http` buffers chunked bodies, so a change could wait. The WebSocket instead refuses any request with an `Origin`, which every browser sends and the Backend doesn't.
- **A build step for the Plugin**: `index.html` stays one file loaded as it is; cutting it at install is a few lines of code.

## Consequences

- Any process on the machine can read the waiting Rounds and their Drafts from the agents' endpoint. It could already post Rounds; web pages still can't do either.
- The window doesn't show a Card's Round by itself; it is in the tab strip when the user opens the window.
- A Round asked in yap outlives the agent, as one in the window does: the CLI runs its yap command in a process group of its own, so Ctrl+C on the agent leaves the Card open.
- Self-update reinstalls an installed Plugin, so the Card's page and the Backend always come from the same `wat`.
