# The classroom inside T3 Code

T3 Code has no plugins, so the classroom uses what T3 Code offers. `crates/reporter/src/plugin_t3.rs` puts it there and takes it away
again; `t3_api.rs` talks to T3 Code's server on this computer.

| Way in | What it is | Where it works |
|---|---|---|
| **Classroom** in the list | A pinned thread that holds the page in its browser panel. It never starts Claude. | Desktop app |
| **Classroom** in the details of every thread | An action in T3 Code's `settings.json` (`defaultProjectScripts`) that opens the page beside the chat | Desktop app and web |

![The entry in light, under the mouse, and in dark](../../docs/images/t3-button.png)

The soft pink comes from the theme **T3 Code + Classroom**, which `place()` publishes in T3 Code's `themes` folder: T3 Code's own colours,
light and dark, and custom CSS (`plugin_t3.css`) for our entry alone. The person chooses it once in Settings → Appearance, for light and dark each. We do not switch
to it ourselves, because T3 Code would not remember which theme they had. With any other theme, only the icon is pink. T3 Code shows the
starry picture above the list only with its own themes, so it is missing here.

The action is a documented setting. The thread uses the protocol of T3 Code's own window (version 2), which may change with any
update. Then it is left alone, and the action still works.

## For the helper

- `place(url)` at installation, `unplace()` at removal. Both can be repeated, and their answers are for the person.
- `Keeper::tend(url)` every second or two, on a thread that may wait. T3 Code forgets its browser tabs at each start; this puts ours back.
- The page is a top-level page there, not in a frame. A `t3code://` link in it makes T3 Code ask each time. So a click on a character goes
  to the helper with `POST /do`, and the helper lets the system open the link. This then comes from a program of the person's, at their click.
- T3 Code itself registers `t3code://` at each start, also on Windows. The link says nothing about the panel: if our page stands maximized beside
  that thread, the person still sees only the classroom. So the helper closes our tab there (`uncover`), never the one of the Classroom thread:
  at once for "Open in T3 Code", and after a click on a character only when the page has seen that T3 Code went to another thread.
- Whether T3 Code really went there, only the page can tell: then it gets no more frames. If it still gets some after 8 seconds, it says what to do.
- The key stands in the address bar until the page removes it with `history.replaceState`.

## What stays with the person

- The first time, they open the right panel of the Classroom thread and maximize it. T3 Code remembers that.
- What they rename, move, archive or delete stays that way.
- `unplace()` keeps a thread in which they wrote something, with the folder that it works in, and says so.
- If T3 Code was removed first, nobody can take the entry away. `plugin uninstall --leave-t3` then removes everything else.

## Trying it against a real T3 Code

Never with your own home: use a throwaway one that T3 Code was started with (`HOME` or `T3CODE_HOME`).

    REAL_T3_HOME=/tmp/x/.t3 REAL_STATE=/tmp/x/ours REAL_URL='http://127.0.0.1:48291/?k=test' REAL_DO=place \
      cargo test -p claude-reporter plugin_t3::tests::real -- --ignored --nocapture

`REAL_DO` is `place`, `unplace`, `uncover` (then `REAL_THREAD` says beside which thread) or `keep` (then `REAL_SECONDS` says how long).
