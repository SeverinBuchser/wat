# Coding standards

How code in this repo is written. Most of these rules describe what the code already does, and new code should match it. Tooling enforces some of them (see [Enforced by tooling](#enforced-by-tooling)); reviewers check the rest.

Read [`GLOSSARY.md`](GLOSSARY.md) and the ADRs in [`docs/adr/`](docs/adr/) first: several rules below point at them.

## Architecture

- **Logic lives in `wat-core`.** The `wat` crate is a thin Tauri shell: it shows what the core holds (`Inbox::rounds`, `Status::label`) and sends every user action straight back to it. If a function in `crates/wat` decides something about Rounds, Answers, the Inbox or Self-update, move it into the core and test it there ([ADR 0001](docs/adr/0001-tauri-shell-around-a-core-crate.md)).
- **Only `crates/wat` depends on Tauri** (`tauri`, `tauri-build`, `tauri-plugin-notification`). The core has no UI dependency at all.
- **The endpoints are the only ways in.** Agents reach the App through `server` and `client` in the core ([ADR 0002](docs/adr/0002-persistent-app-blocking-cli.md)). The window reaches it through the Tauri commands in `app.rs`, Remotes through Sharing's listener in `sharing` ([ADR 0005](docs/adr/0005-answer-rounds-from-other-devices.md)), and a Card's Backend through the agents' endpoint's `/api/` ([ADR 0006](docs/adr/0006-answer-rounds-in-yap.md)). All call the `Inbox` with the same commands and arguments, the HTTP ones through `commands`. Don't add another path into the state.
- **Keep the endpoints' checks.** The agents' endpoint answers only `127.0.0.1` and `localhost` hosts on its port and only JSON bodies, so web pages can't post Rounds, and opens its WebSocket only for requests without an `Origin`, so web pages can't follow the Inbox. Sharing's listener answers only its own `Host`, takes only JSON bodies, needs the token's cookie for everything but the page, and opens a WebSocket only for its own `Origin`. Any new path gets the same checks.
- **The core is blocking.** There is no async runtime: HTTP goes through `ureq` and `tiny_http`, and each waiting Round holds its own thread. The App never blocks Tauri's main thread on the network.
- **wat never launches agents.** Agents call the CLI, and the CLI stays agent-agnostic.
- **Hold locks briefly.** `Notifier` callbacks run on a request's thread, outside the Inbox's lock: they must return quickly. Network calls happen outside any lock.

## The page

- **`ui/index.html` stays one file with no build step and no framework**: plain HTML, CSS and JavaScript, loaded by Tauri as it is. `wat install-yap-plugin` cuts its last `<script>` out into the Card's `plugin.js`, so the page keeps all its code in that one element.
- **The page renders and collects; the core validates.** Never trust the page's Answers: `check_answers` takes an approval's text from the Round, not from the page.
- **HTML Questions stay sandboxed**: their iframe never gets `allow-scripts` ([ADR 0003](docs/adr/0003-html-questions-in-a-sandbox.md)). In a Card, where yap allows no frames, they go in a shadow root, and yap's policy keeps their scripts from running ([ADR 0006](docs/adr/0006-answer-rounds-in-yap.md)).

## Domain language

- **Use the glossary's terms** in identifiers, doc comments, error messages and CLI output: Round, Question, Suggestion, Options, Answer, Submit, Abandoned, Inbox, and so on. Don't use the synonyms it lists under _Avoid_.
- **Capitalise domain terms** as the glossary does ("the Round's Suggestion"). Use lower case when you mean the ordinary word.
- **A new domain concept goes into `GLOSSARY.md` first** (see `/domain-modeling`), before code names it.

## Modules and visibility

- **Every module starts with a `//!` line** saying what it is, in domain terms.
- **Keep modules private and re-export the API from the crate root** (`mod round;` and `pub use round::{…}`). Make a module `pub` only when its path is part of the API (`client`, `server`, `update`).
- **Use the narrowest visibility that works.** Use `pub(crate)` in the `wat` binary, where nothing outside can reach an item.
- **Split a module when it holds more than one concern**, as `update` is split into `install`, `releases`, `status` and `version`.

## Errors

- **Libraries return typed errors.** Each module boundary has a `thiserror` enum (`RoundError`, `AnswerError`, `SubmitError`, `ClientError`, `UpdateError`, `SettingsError`), wrapped upward with `#[from]` or `#[error(transparent)]`. Don't use `anyhow` or `Box<dyn Error>` in `wat-core`.
- **The binary uses `anyhow`** where it chains fallible steps (`wat update`), adding `.context("can't …")` to every call the user's environment can break.
- **Error messages are written for the person who reads them.** Start in lower case, end without a full stop, use domain terms, and when the reader can do something about it, say what: `"can't write to {}; reinstall wat with install.sh to update it"`. A Round error goes back to the agent, so it names the field: `questions[2].title must be a non-empty string`.
- **Don't panic on input, environment, disk or network.** Return an error instead. `unwrap()` is not allowed in production code. Use `expect("…")` only for an invariant the code itself guarantees, and write the message as the invariant (`expect("Answers serialise to JSON")`).
- **Recover from a poisoned mutex** with `into_inner()` (`lock().unwrap_or_else(|e| e.into_inner())`), so a panicking thread must not take down the App.
- **Best-effort work logs and carries on.** When a failure must not block what matters (a broken config, an update check that can't reach GitHub), log `eprintln!("wat: …")` and leave a comment saying why it doesn't fail.

## Documentation and comments

- **Document every public type, trait and non-trivial function** with `///`. Say what it does in domain terms, including edge cases (``"`false` when it wasn't waiting"``) and constraints (blocks on the network, blocks until the user acts). Trivial constructors and accessors can go without one.
- **Document a struct field or enum variant when its name doesn't say everything**: when it's `None`, where it comes from.
- **Name parameters and code in backticks** in docs and comments: `` `round_id` ``, `` `wat update` ``.
- **Comments explain why, not what.** Write them for a constraint, an OS quirk, a workaround, or a decision, and point at the ADR when one exists. Don't narrate code that reads plainly.
- **Name magic numbers.** A duration, limit or port becomes a `const` whose doc says why it has that value, as `UPDATE_CHECK_INTERVAL` and `MAX_BODY` do.

## Style

- **Group imports** in this order, each group separated by a blank line: `std`, external crates, then `crate`, `super` and workspace crates (`wat_core`). Prefer one `use` per crate with nested braces.
- **Prefer early returns and `let … else`** to deep nesting.
- **Prefer plain functions and data to new abstractions.** Add a trait only for a real seam that has more than one implementation, or one that tests fake (`Notifier`).
- **Builder-style options take `mut self` and return `Self`** (`Updater::new(releases, exe).target(target)`).
- **Borrow what you don't consume.** Take `&T` or `&str` unless the function keeps the value.

## Dependencies

- **Declare every dependency once, in `[workspace.dependencies]`**, and use `{ workspace = true }` in crates. If it isn't obvious why a dependency is there, say so in a comment.
- **Think twice before adding a dependency.** A short, tested function beats a new crate, especially in the core. Never add an async runtime to the core.
- **The Tauri CLI is pinned in `package-lock.json`**, and Node in `.nvmrc`. Upgrade Tauri's crates and its CLI together.

## Tests

- **Test through the seams, not through private functions.** There are no `#[cfg(test)]` unit tests: each behaviour is pinned through a public interface, in a crate's `tests/` folder.
  - **Seam A**: the core in-process (Rounds and Answers, the Inbox, settings, the update item), in `crates/wat-core/tests`.
  - **Seam B**: the CLI contract (what `wat` prints, its exit codes, that it blocks until the user acts), running the real binary against the core endpoint on a test port (`WAT_PORT`), in `crates/wat/tests`. Cover only what seam A can't.
  - **Seam C**: the core at its HTTP boundaries: the agents' endpoint over real HTTP on `127.0.0.1`, a Card's Backend talking to it and to yap through pipes, and self-update against a `mockito` GitHub, in `crates/wat-core/tests`.
  - **Seam D**: `install.sh` run as a process, in `packaging/install_test.sh`, against a `file://` copy of the Releases tree, a throwaway `HOME` and a fake `uname`.
  - **UI**: not automated yet. Keep the page thin enough that seams A to C pin what matters.
- **Every test file opens with a `//!` line naming its seam** and what it covers: `//! Seam A: the Inbox of waiting Rounds, in-process.`
- **Name a test after the behaviour it pins**, as a sentence: `submitting_hands_the_answers_to_the_waiting_agent_and_leaves_the_inbox`.
- **One behaviour per test, laid out as arrange, act, assert**, with each part separated by a blank line.
- **Use real things where they're cheap.** Use real throwaway git repositories (`wat_testkit::TestRepo`), temp dirs (`TestDirs`) and real HTTP on `127.0.0.1`. Fake only the boundaries: `Notifier`, GitHub. A test never touches the network, the running App, or the user's own config.
- **Don't sleep to synchronise.** Wait on a condition with a timeout (`wait_until`). A short sleep is fine only to prove that something does *not* happen.
- **Tests may `unwrap()`.** Give `expect` and `assert!` messages that say what went wrong: `assert!(child.try_wait().unwrap().is_none(), "wat returned before the user acted")`.
- **A bug fix starts with a failing test** at the seam where the bug shows.

## Commits

- **Write commit titles as [Conventional Commits](https://www.conventionalcommits.org/)**: `fix: fit HTML Questions to their card`. release-please reads them to choose the next version and write `CHANGELOG.md`. A `fix:` bumps the patch version and a `feat:` the minor one. While wat is below 1.0, a breaking change (`feat!:` or a `BREAKING CHANGE:` footer) also bumps the minor version. Other types (`docs:`, `test:`, `ci:`, `refactor:`, `chore:`) don't make a release.
- **Squash-merge pull requests** with a conventional title, so each change lands on `main` as one commit that release-please can read.
- **Don't bump the version by hand.** Merging release-please's Release PR does that.

## Enforced by tooling

CI (`.github/workflows/ci.yml`) runs these, and any warning fails the build:

- `cargo fmt --all --check`, with `rustfmt.toml` (`max_width = 120`).
- `cargo clippy --workspace --all-targets --locked -- -D warnings`, with the lints in `[workspace.lints]` in `Cargo.toml`: no `unsafe`, no `dbg!`, `todo!` or `unimplemented!`, and no `pub` items that can't be reached.
- `clippy::unwrap_used` in the production crates (`wat-core`, `wat`), set at each crate root, so tests and `wat-testkit` can still `unwrap()`.
- `cargo test --workspace --locked` on Linux and macOS.
- `shellcheck install.sh packaging/install_test.sh packaging/package.sh`.
- `packaging/install_test.sh` on Linux and macOS, plus its `installs_a_real_build` against the built binary.

Run all of them before you push.
