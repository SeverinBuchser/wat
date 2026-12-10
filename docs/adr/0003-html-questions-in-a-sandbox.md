# HTML Questions render in a sandboxed iframe

A Question with `"format": "html"` shows its `body` as HTML, so an agent can ask about a diagram, a table, code or an image. The page renders it in an iframe sandboxed without `allow-scripts`, so an agent's HTML can't run code in the window, read other Rounds or call the App's commands. Text Questions (the default) are shown as they are, with line breaks kept. In a Card in yap, the page renders them in a shadow root instead (ADR 0006).

## Considered Options

- **Markdown**: safer by construction, but SVG diagrams and laid-out tables are what visual Questions are for.
- **HTML injected into the page**: simplest, but any `<script>` or event handler in a Round would run with the page's access to the App.

## Consequences

- Interactive HTML (a slider, a clickable mock-up) doesn't work; the user answers in the Question's own fields.
- The frame is sized to its content and re-fit when it reflows, so it never scrolls vertically. The page shrinks images and SVGs to the frame's width and wraps long lines, but an SVG without a `viewBox` or a wide table can still overflow, so the agent skill tells agents to keep HTML within the card's width.
