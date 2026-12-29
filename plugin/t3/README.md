# The classroom inside T3 Code

T3 Code has no plugins, so the classroom uses what T3 Code offers. `crates/reporter/src/plugin_t3.rs` puts it there and takes it away
again; `t3_api.rs` talks to T3 Code's server on this computer.

| Way in | What it is | Where it works |
|---|---|---|
| **Classroom** in the list | A pinned thread, always the first, that holds the page in its browser panel. It never starts Claude. | Desktop app |
| **Classroom** in the details of every thread | An action in T3 Code's `settings.json` (`defaultProjectScripts`) that opens the page beside the chat | Desktop app and web |

![The entry in light, under the mouse, and in dark](../../docs/images/t3-button.png)

The soft blue with the yellow edge comes from the theme **T3 Code + Classroom**, which `place()` publishes in T3 Code's `themes` folder: T3 Code's own colours,
light and dark, and custom CSS (`plugin_t3.css`) for our entry and our thread alone. `plugin look on` switches T3 Code to it the way `t3 theme set` does.
T3 Code would not remember which theme they had, so this needs a yes: the Windows setup asks. With any other theme, only the icon has these colours. T3 Code shows the
starry picture above the list only with its own themes, so it is missing here.

A theme cannot open the panel, and nothing else from outside can either. So while our thread is open and its panel is closed, the CSS
spreads T3 Code's own panel button over the empty chat as **Open the classroom**. T3 Code remembers per thread that the panel is open.
An open panel gets the whole window beside the list; T3 Code's own "maximized" would need a second click. The CSS knows our thread by
the open entry in T3 Code's list, which stays in the page when the list is folded away. If T3 Code changes these marks,
everything is as without the theme. In a window of up to 980 pixels, T3 Code slides the panel over the chat, and it covers all of it. Closing the panel brings the big button back. Closing the tab with its X does, too: that would
leave an empty panel until the next start, so `keep_tab` puts the tab back once nobody looks. After a closed panel, T3 Code shows the page in a small
player over the chat; the button would hide it, so the CSS puts it away, and the page rests. Other threads never change.

The action is a documented setting. The thread uses the protocol of T3 Code's own window (version 1 or 2), which may change with any
update. Then it is left alone, and the action still works.

## Older versions of T3 Code

Decided by what is there (protocol, files, tables), and only for the look by the version. Tried with the real servers of 0.0.22, 0.0.28, 0.0.30, 0.0.36, 0.0.39, 0.0.45, 0.1.0, 0.1.3, 0.1.9, 0.1.12, 0.1.14, 0.1.17, 0.1.18 and the nightly 0.1.19, and in Wine with the
real Windows apps of 0.0.30, 0.0.39, 0.0.45, 0.1.0, 0.1.12 and 0.1.18. There, the app itself runs from 0.1.12 on with `--no-sandbox --disable-gpu --headless`, and
of older ones the server alone. Before 0.0.45, a command can be missing, so there a refusal is no failure (`unless_unknown`): 0.0.30 cannot pin,
and 0.0.39 cannot keep a thread from being settled by itself. 0.0.28 has no address for a list or one thread and answers with its page, so its database says it
(`or_from_database`). Earlier ones have no browser panel, and get no thread, but the reason (`NO_PANEL`). Up to 0.1.0, T3 Code never answers a question that comes a
moment before it is ready, so the first one is asked twice (`T3Api::first`). Somebody can also go back from 0.1 to 0.0.45: then
the command `t3` and `statev2.sqlite` of the newer one are still there, so a key is checked, and the database that was written last counts. A thread of ours that
an earlier installation left behind (`--leave-t3`) is used again (`left_behind`), or there would be two.

| | 0.0.45 (protocol 1) | 0.1.0 to 0.1.9 | from 0.1.12 |
|---|---|---|---|
| Our thread, its tab, and `Keeper` | yes, `Server` in `plugin_t3.rs` has the differences | yes | yes |
| `t3` in T3 Code's folder | no: `restart::t3_commands` starts the app itself as Node, as `t3` does it later | yes | yes |
| Database | `state.sqlite`, with columns instead of `payload_json` | `statev2.sqlite`, without the index of the list: all threads are looked through | with the index |
| The look (custom CSS in themes) | no: open the right panel and maximize it by hand | no | yes |
| The chat of a Claude | from the database (`t3_threads::of_session`) | the same, if `T3CODE_THREAD_ID` is not set (up to 0.1.3) | from `T3CODE_THREAD_ID` |
| `t3code://threads/...` opens a chat | no, it only brings T3 Code to the front | yes | yes |

If the entry cannot be there, `place()` is an error with the reason, also in `failures.txt`, and says what to click instead. That T3 Code is only closed is
no error. The Windows setup shows the reason in a box (`--why-file`), and `plugin status` says at any time whether the entry is in the list, or why not
(`whereabouts`). `Keeper` tells each reason once, with the version of T3 Code, and goes on trying, at least every 160 seconds. Without any T3 Code, it adds the entry once there is one.
A reason that lasts longer than 90 seconds (`Keeper::missing`) is also a note on the screen, and in the page that somebody opens in a browser.

What the helper cannot repair:

- **"Local environment" is off** (`localEnvironmentEnabled` in `desktop-settings.json`, since 0.0.45 at the latest): T3 Code then only shows other computers and runs no
  server here, so there is no place for our thread. This is told. A window that shows other computers *and* this one lists the threads of all of them.
- **The list shows only one project:** T3 Code filters our thread out, also a pinned one, and nobody outside can see that. Since 0.1.3, opening it with a link, as the helper does at a start, shows it.
- Whether Claude is installed or switched on in T3 Code does not matter for our thread (tried with 0.0.45, 0.1.12 and 0.1.18).

## For the helper

- `place(url)` at installation, `unplace()` at removal. Both can be repeated, and their answers are for the person.
- `Keeper::tend(url)` every second or two, on a thread that may wait. T3 Code forgets its browser tabs at each start; this puts ours back.
- `Keeper::has_started()`: T3 Code was opened just now, and the helper leads it to our thread with a `t3code://` link (`Room::begin_at_home`). T3 Code
  keeps a link until its window is ready. Only within a minute, once for each start of the app (`t3_api::app`: its server can start again while the
  person reads a chat), not if a chat was opened from the classroom just before, and not if it is switched off in Settings (`no-start`).
- `Keeper::guard(url)` after it: T3 Code cannot forbid to settle, archive, snooze or unpin one thread, or to pin another above it. So this takes it
  back, usually within a second, makes a new thread if ours was deleted, and puts the tab back if it is gone. Each second it looks at the dates of T3 Code's database, and only after a
  change it reads our thread and the order of the pinned ones (`pinOrderKey`). After 30 times in a row the pauses grow, up to 40 minutes, in case
  something works against it.
- The page is a top-level page there, not in a frame. A `t3code://` link in it makes T3 Code ask each time. So the button "Open in T3 Code" goes
  to the helper with `POST /do`, and the helper lets the system open the link. This then comes from a program of the person's, at their click.
- T3 Code itself registers `t3code://` at each start, also on Windows. The link says nothing about the panel: if our page stands maximized beside
  that thread, the person still sees only the classroom. So the helper closes our tab there (`uncover`), never the one of the Classroom thread.
  Looking for tabs at the click and closing them take turns (`Turns` in `plugin/room.rs`): if one were left out, the chat could open behind the page.
- Whether T3 Code really went there, only the page can tell: then it gets no more frames. If it still gets some after 8 seconds, it says what to do.
- The key stands in the address bar until the page removes it with `history.replaceState`.

## What stays with the person

- The first time, they click **Open the classroom**. Without the theme, they open the right panel of the thread and maximize it. T3 Code
  remembers both.
- What they rename stays that way, and then the number of those who wait is not in it. If they delete the thread, a new one with the same name is there within seconds, also by a new installation. Only a removal takes it away.
- `unplace()` keeps a thread in which they wrote something, with the folder that it works in, and says so.
- If T3 Code was removed first, nobody can take the entry away. `plugin uninstall --leave-t3` then removes everything else.

## Trying it against a real T3 Code

Never with your own home: use a throwaway one that T3 Code was started with (`HOME` or `T3CODE_HOME`).

A server without the app is one for us if it is started like the app does it: `t3 --mode desktop --bootstrap-fd 3`, where 3 is a file with
`{"mode":"desktop","noBrowser":true,"port":4310,"t3Home":"/tmp/x/.t3","host":"127.0.0.1","desktopBootstrapToken":"...","tailscaleServeEnabled":false,"tailscaleServePort":443}`.
Whoever starts it has to stay, or it ends. From 0.1 on, `bin/t3` in that folder has to start the same version.

`scripts/t3-matrix.py` does this for many versions and situations: installed before, during and after the start of T3 Code, twice, after updates and crashes, and with
a thread that was archived, settled, unpinned or deleted. It reads back from T3 Code itself what is there. `--quick` takes two minutes, all of it twelve.

    REAL_T3_HOME=/tmp/x/.t3 REAL_STATE=/tmp/x/ours REAL_URL='http://127.0.0.1:48291/?k=test' REAL_DO=place \
      cargo test -p claude-reporter plugin_t3::tests::real -- --ignored --nocapture

`REAL_DO` is `place`, `unplace`, `uncover` (then `REAL_THREAD` says beside which thread) or `keep` (then `REAL_SECONDS` says how long).
