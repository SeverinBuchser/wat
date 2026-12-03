# Answer Rounds from other devices over the LAN

While Sharing is on, the App serves its Inbox to browsers on the local network (Remotes), so the user can continue answering on a phone. This amends ADR 0002, which kept the App on `127.0.0.1`. Sharing gets its own listener (port 4778, or any free port if that one is taken). It binds only the IPv4 address of the default-route interface and serves only the answering page, its API and a WebSocket. It never accepts `POST /round`, so the agents' endpoint and its Host and JSON checks stay as they were.

A random 128-bit token in the link that the App shows as a QR code lets a device in. The Remote swaps the token for a cookie, which every other request needs. Only the page itself loads without it: it holds no secret, and it has to load before it can read the token from the link's fragment. Scanning the code already proves the user can see the screen, so there is no PIN or pairing step. Only the user starts and stops Sharing. It survives App restarts and Self-updates with the same token, and it follows the machine to a new network. Stopping and starting it again is how the user replaces a leaked token.

Remotes need the same drafts as the App's window, so drafts move from the window's `localStorage` into the App. The core sends each change (a Round added or ended, a draft saved) to every page: to the window through Tauri events, and to Remotes over WebSocket. For each Question, the last save wins.

## Considered Options

- **HTTPS with a self-signed certificate**: encrypts traffic, but every phone shows a certificate warning. Sharing uses plain HTTP and accepts the risk.
- **Bind `0.0.0.0`**: simpler, but it would also answer on VPN and container interfaces.
- **The window also over HTTP**: one transport, but the window would then need a listener and auth even with Sharing off.
- **Pausing Sharing on a network other than the one it started on**: safer on public Wi-Fi, but the user wants full control over when Sharing starts and stops.

## Consequences

- Traffic is plain HTTP. Anyone on the same network who can read it sees the Rounds and the token, so Sharing is for trusted networks. Because it persists, it is still on when the machine moves to an untrusted network.
- Anyone with the link can answer while Sharing is on. That includes a link sent with the share sheet.
- Cookies aren't scoped to a port, so a Remote's browser also sends Sharing's cookie to other servers on the same address. The JSON-only API and the WebSocket's `Origin` check keep their pages from using it.
- A new address or port means each Remote has to scan the QR code again.
- Drafts no longer outlive the App. Neither do the Rounds they belong to (ADR 0002).
