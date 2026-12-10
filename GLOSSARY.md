# wat

An agent-first questioning app. When an agent has several questions for the user, it sends them to wat as a Round, the user answers in a menu bar app, and the agent reads the Answers as JSON.

## Asking

**Round**:
A batch of Questions an agent sends in one `wat` call. Shown as one tab; the call blocks until the Round ends.
_Avoid_: Batch, form, survey

**Question**:
One thing the agent asks within a Round, with an id unique in it and a one-line title.
_Avoid_: Prompt, item, field

**Suggestion**:
The agent's proposed answer to a Question, which the user can approve in one click.
_Avoid_: Default, recommendation (in identifiers)

**Options**:
The choices a Question offers, picked one at a time (single select) or several (multiple select).
_Avoid_: Choices, alternatives

**Previously**:
What the user answered last Round, shown above a Question the agent asks again.
_Avoid_: History, last answer

**Source**:
A Round's tab label, `repo · branch` of where the agent runs unless the Round names one.
_Avoid_: Origin, label (in identifiers)

**Glossary**:
The repo's GLOSSARY.md, whose terms the App explains when the user hovers them in a Round.
_Avoid_: Dictionary, terms list

## Answering

**Answer**:
The user's response to one Question. Its kind is approved (the Suggestion), answer (the user's own text, which may be a question back) or selected (picked Options, with an optional note).
_Avoid_: Reply, response

**Draft**:
An Answer the user is still writing. The App keeps one per Question until the Round ends, and every page that shows the Round sees it. The last save wins.
_Avoid_: Work in progress, unsaved answer

**Submit**:
The user handing all of a Round's Answers back to the agent at once. Possible only when every Question has one.
_Avoid_: Send, save

**Abandoned**:
How a Round ends when the user closes its tab without submitting. The agent's call prints `Abandoned: …` and exits 0.
_Avoid_: Cancelled, rejected

**Inbox**:
Every Round waiting for Answers, oldest first. The menu bar icon counts their open Questions.
_Avoid_: Queue, pending list

## Running

**App**:
The menu bar app: the one window with a tab per Round, and the endpoint agents' calls reach. One instance at a time.
_Avoid_: Server, daemon, GUI

**CLI**:
The same binary run with arguments, as agents call it: it sends a Round to the App, launching it if needed, and prints how the Round ended.
_Avoid_: Client (in prose)

**Self-update**:
The App replacing its own install with a newer GitHub release, checked against the release's `SHA256SUMS`, then restarting into it.
_Avoid_: Upgrade, auto-update

**Sharing**:
The App serving its Inbox to other devices on the local network, through a secret link the user starts and stops from the menu bar.
_Avoid_: Handoff, mirror, exposing

**Remote**:
A browser on another device that reached the App through the Sharing link. It answers, submits and closes Rounds as the App's window does.
_Avoid_: Companion, client, phone (in identifiers)

## In yap

**Card**:
A Round shown in yap, the terminal app, as one of its Cards, through wat's Plugin. The App keeps the Round as it keeps every other, but leaves its window closed while the Card shows it.
_Avoid_: Panel, embed, yap tab

**Plugin**:
wat's Plugin for yap: the page that draws a Card, and the Backend yap runs beside it, which is the `wat` binary passing the Card's calls to the App and the App's changes to the Card. `wat install-yap-plugin` installs it.
_Avoid_: Extension, add-on, integration
