---
name: wat
description: Ask the user a Round of questions in the `wat` menu bar app and read their answers as JSON. Use when you have several questions for the user at once (a grilling session, triaging issues, a design review, a spec interview), or when asked to use wat.
---

# wat

wat is a menu bar app for questions, on macOS and Linux. You write a **Round** (a batch of questions) to a JSON file, the user answers it in a window, and you get one answer per question on stdout. Rounds repeat until nothing is open.

## The loop

1. **Write the Round** to a file in your scratchpad (format below). Keep it to 3–10 questions. Done when every open question has one entry with a one-line `title`, and each one you have a view on carries a `suggestion`.
2. **Run `wat <file>` as a background command.** It opens the window and **blocks** until the user clicks Submit or closes the Round. The user can take minutes or hours, so give it no timeout. Then branch on the first line of stdout: `Abandoned: …` means the user closed the Round without answering, so stop and ask them in chat before sending it again; anything else is the answers JSON.
3. **Read every answer** (format below). Done when each answer is a decision you act on or a question back to you.
4. **Run the next Round** while anything is open: re-ask each question the user asked back about, with their words in `previously`, your reply in its `body` and an updated `suggestion`, plus any new questions the answers raised. Stop when no question is open.

| Exit | Meaning |
|------|---------|
| 0 | Done: the answers JSON on stdout, or `Abandoned: …` if the user closed the Round. |
| 1 | The app couldn't be reached or quit (stderr says which). |
| 2 | Invalid Round file: fix what stderr names and run again. |

Several Rounds can be open at once, one tab each, labelled with your repo and branch. If your call is killed (tool timeout, restart), the user's later Submit reaches nobody: run the same file again.

## Round format

```json
{
  "title": "Round 1: Session storage",
  "intro": "Four decisions before I write the auth module.",
  "questions": [
    { "id": "store", "title": "Where should sessions live?",
      "body": "We run 3 app instances, so in-memory sessions break on failover.",
      "suggestion": "Redis, with a 24h TTL." },
    { "id": "flow", "title": "Is this the login flow you want?", "format": "html",
      "body": "<svg>…</svg>", "suggestion": "Yes, ship this flow." },
    { "id": "logout", "title": "Should logout end the session on every device?",
      "options": ["Yes, on every device", "No, only on this device"] },
    { "id": "events", "title": "Which events go to the audit log?",
      "options": ["Login", "Logout", "Failed login"], "multiple": true }
  ]
}
```

- `id` (required, unique) is how the answer comes back; `title` (required) is the question in one line.
- `body` is context. It is plain text with line breaks kept; set `"format": "html"` when a diagram, table or code makes the question clearer (rendered in a sandbox, no scripts). The HTML must fit the card's width (about 700px, less in a narrow window) without scrolling sideways: give every `<svg>` a `viewBox` and no fixed `width` so it scales down, keep tables to a few short columns, and put long commands or URLs in a `<pre>`, where they wrap.
- `suggestion` is your recommended answer; the user can approve it in one click.
- `previously` (only when re-asking) is what the user answered last round, shown above the question as "You said".
- `options` (non-empty, unique strings) when the answer is one of a known set: single select, or multiple select with `"multiple": true`.

## Answer format

```json
{ "round": "19ac1f2e3b4", "answers": [
  { "id": "store",  "kind": "approved", "text": "Redis, with a 24h TTL." },
  { "id": "flow",   "kind": "answer",   "text": "Why SameSite=Lax and not Strict?" },
  { "id": "events", "kind": "selected", "text": "Also log role changes.", "selected": ["Login"] }
] }
```

One answer per question, in question order. By `kind`:

- `approved`: the user accepted your suggestion (copied into `text`). A decision.
- `selected`: the picks are in `selected`; `text` is an optional note (`""` when empty). A decision, qualified by the note.
- `answer`: the user's own words. Either a decision, or a question back to you for the next Round.
