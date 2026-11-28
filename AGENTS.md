## Agent skills

### Issue tracker

Issues are tracked in GitHub Issues for SeverinBuchser/wat, managed with the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Uses the five default triage labels (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.

### Coding standards

Code follows `CODING_STANDARDS.md` at the repo root. Read it before writing code. Run the checks its last section lists before you push.

### The agent skill

`skills/wat/SKILL.md` is what `wat agent-help` prints and what agents install. Change it in the same commit as any change to the Round or Answer format, the CLI's output or its exit codes, and keep the README's formats in step.
