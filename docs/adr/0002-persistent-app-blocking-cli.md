# A persistent menu bar app, and a blocking CLI call per Round

An agent asks through a blocking CLI call (`wat round.json`). The call starts the App, or reaches the one already running, over `POST http://127.0.0.1:4777/round`, and that request stays open until the user submits or closes the Round. It prints the Answers as JSON, or `Abandoned: …`, and exits 0 either way; exit codes are left to real failures (1: the App couldn't be reached or quit, 2: an invalid Round). The App outlives each call and holds every waiting Round as a tab, so several agents can ask at once.

The endpoint accepts only requests whose `Host` is `127.0.0.1` or `localhost` on its port, which blocks DNS rebinding, and only `application/json` bodies, which forces a CORS preflight, so web pages can't post Rounds.

wat never launches agents, so it stays agnostic about which agent asks.

## Considered Options

- **A window per call, inside the blocking process**: simpler, but parallel agents would scatter windows, and a closed window would lose the user's drafts.
- **An MCP server**: ties wat to agents that speak MCP. Any agent with a shell can run the CLI.
- **A Unix socket**: private to the user by file permissions, but the HTTP endpoint is simple to reach from any language and its checks keep web pages out.

## Consequences

- If the agent's call is killed, its tab stays until the user answers or closes it, and the Answers reach nobody: the agent runs the same file again.
- Restarting the App (after a Self-update) ends every open call with exit 1.
