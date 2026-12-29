# Claude Classroom inside T3 Code

Goal, in this order: 1. easy to install, seamless in T3 Code. 2. lightweight.
T3 Code has no plugin system (checked in its source, December 2026). So the plugin has these parts:

- **Page** (`crates/web`, `plugin/page/`): the room of `crates/scene`, compiled to WebAssembly and drawn on one canvas.
  No framework, no npm packages, no build step besides cargo. All drawing stays in Rust.
- **Helper** (`crates/reporter`, command `claude-reporter plugin ...`): one small program without a window. It knows the sessions
  (hooks of Claude Code and the database of T3 Code), keeps them in a `SessionStore`, and serves the page on 127.0.0.1 only.
- **Place in T3 Code** (`plugin/t3/`): how the page appears there.

## Between page and helper

- `GET /` and the other files of the page, always compressed with gzip. They are inside of the program (`crates/reporter/build.rs`).
- `GET /state`: the same as one `data:` of the events, for a page that hears nothing for 40 seconds because a virus scanner holds the stream back.
- `GET /work?hours=4`: who worked and waited how long, for the timeline.
- `GET /cheer`: how much got done in the last day, in a sentence, for the teacher.
- `POST /ask`: a question about the program, `{"question":"...","before":[{"q":"...","a":"..."}]}`. 200 with the answer as Markdown, or 503 with a
  sentence for the person. Takes up to 90 seconds, and ends when the page hangs up.
- `GET /events`: server-sent events. `beat` comes every 15 seconds, `trouble` is a line that stays under the title, `hint` one that goes. The first, `event: page`, names the version of the page; an open page of another
  version loads itself again. After that, each `data:` is a whole `RoomState` (`crates/core/src/room_state.rs`), at once and after each change that
  somebody can see. That includes what time alone does: a ghost leaves, heartbeats stop, a working session becomes quiet. The page never decides
  that by itself. Another heartbeat alone is no change.
- `GET /doc?key=<session key>&n=<number>`: the text of the n-th entry (from 0) of that session's `docs`, as `text/plain; charset=utf-8`, with the
  limits of `crates/core/src/local_doc.rs`. 404 if there is none. No path ever comes from the page.
- `GET /asks?key=<session key>`: the oldest permission or question that waits in that chat of T3 Code, as JSON (`Request::for_page`). 204: nothing
  waits. 503 with a sentence: T3 Code does not answer. The answer is the act `respond` with the `id` from here: `allow`, or `answers` with the
  numbers of the options (`picked`) or own words (`own`) for each question.
- `POST /do`: one `RoomAct` as JSON. Answers 204, or 200 with a sentence that the page shows to the person. `{"act":"open","key":"<session key>"}` shows the session's thread in T3 Code: the helper lets
  the system open the link of `Session::t3_link`, for sessions that it knows, and at most once per second.
  `{"act":"uncover","key":"<session key>"}` closes the page's tabs beside that thread, so that they do not hide its chat. With `"late":true` only those that stood there at the last `open`. `{"act":"clearSofa"}` removes all who rest on the sofa, also those
  whom the page does not show.
- Every request needs the secret of this installation. The page is opened with `?k=<64 hex digits>`, which sets a `SameSite=Strict`, `HttpOnly`
  cookie. After that the page removes the secret from its address with `history.replaceState`. Programs send the header `X-Classroom-Key`.
  `POST` never takes the secret from the address. The helper also refuses any `Host` other than 127.0.0.1 or localhost with its port, and any
  foreign `Origin`. Default port 48291. Port and secret stay the same as long as the plugin is installed.
- A page that nobody sees has no connection: T3 Code keeps the pages of all threads, and a browser has only six connections to one address. It
  notices that by the animation frames that do not come. When it is seen again it connects, and shows everybody where they are now.
- The page stands alone in T3 Code's browser panel. Nobody may put it into a frame (`frame-ancestors 'none'`).
- `Content-Security-Policy`: scripts, styles and images only from files of the page, none of them inside of the HTML.
- `POST /report`: what the hooks tell, sealed with a key of its own (`envelope.rs`). A report without a session makes the helper look at once whether
  its program or its settings have changed.
