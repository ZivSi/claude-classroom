# Claude Classroom inside T3 Code

Goal, in this order: 1. easy to install, seamless in T3 Code. 2. lightweight.
T3 Code has no plugin system (checked in its source, December 2026). So the plugin has these parts:

- **Page** (`crates/web`, `plugin/page/`): the room of `crates/scene`, compiled to WebAssembly and drawn on one canvas.
  No framework, no npm packages, no build step besides cargo. All drawing stays in Rust.
- **Helper** (`crates/reporter`, command `claude-reporter plugin ...`): one small program without a window. It knows the sessions
  (hooks of Claude Code and the database of T3 Code), keeps them in a `SessionStore`, and serves the page on 127.0.0.1 only.
- **Place in T3 Code** (`plugin/t3/`): how the page appears there.

## Between page and helper

- `GET /` and the other files of the page.
- `GET /events`: server-sent events. Each `data:` is a whole `RoomState` (`crates/core/src/room_state.rs`), at once and after each change.
- `POST /do`: one `RoomAct` as JSON. Answers 204.
- Every request needs the secret of this installation: `?k=<64 hex digits>` on the first page load, which sets a `SameSite=Strict`,
  `HttpOnly` cookie, or the header `X-Classroom-Key`. The helper also refuses any `Host` other than 127.0.0.1 or localhost with its port,
  and any foreign `Origin`. Default port 48291.
- The page opens a thread by `window.parent.postMessage({ classroom: "open", link }, "*")` when it is embedded, and otherwise by following `link`,
  the `t3code://` link of `Session::t3_link`.
