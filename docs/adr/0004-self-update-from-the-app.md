# wat updates itself, and only the App checks for updates

wat installs into locations the user can always write to, with no sudo: `~/.local/bin` (plus the launcher entry and icons) on Linux, and `~/Applications/wat.app` with a `~/.local/bin/wat` symlink on macOS. It replaces its own install in place, from its menu bar menu or from `wat update`, after checking the release's `SHA256SUMS`, as akshually does. Only the App checks for a newer release, at launch and then daily, and only it notifies. The CLI calls agents make never touch the network for this and never print a hint: their output is parsed by agents, so a check there would add latency and noise for a reader who can't act on it. The check can be turned off with `check_for_updates = false` in `config.toml`.

## Considered Options

- **Tauri's updater plugin**: less code and signed updates, but a signing key to keep for as long as wat is released, and losing it strands every install.
- **Only an update check, with "re-run the install script" as the remedy**: simpler, but leaves the user to do by hand what the App can do itself.
- **Installing into `/Applications`, as the first install script did**: conventional on macOS, but an install the user can't write to can't update itself.

## Consequences

- `SHA256SUMS` catches a broken download, not a release replaced by someone who controls the repository: both come from the same place.
- An update refuses an install it can't write to and points to `install.sh`.
- After an update the App must restart to run the new version; agents waiting on open Rounds lose their call and must run it again.
