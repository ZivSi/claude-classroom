# Claude Classroom

> Only the version inside T3 Code (`ClaudeClassroom-for-T3Code-Setup.exe`) is supported now. The app with its own window gets no more updates.

Shows your running Claude Code sessions as robots in a classroom. Each account
has its own table, each session has its own seat, and a big orange bubble shows who needs you.

![The classroom with demo data](docs/images/classroom.png)

## Try it

Run `ClaudeClassroom.exe --demo` in a terminal to see made-up sessions. It connects to nothing.

## Set it up

There are two programs:

- **ClaudeClassroom.exe** is the app. Run it on the PC where you want to see the classroom.
- **claude-reporter** runs on every computer that uses Claude Code, and tells the app what is happening there.

1. Run `ClaudeClassroom-Setup.exe` and start the app. The setup asks for an administrator once, to let other computers through
   the firewall. If Windows Firewall asks later, allow the app on **private networks**.
2. Click **Connect**, then **Connect this computer**. Your Claude Code sessions now appear on their own, also those
   that you start in T3 Code.
3. For another computer, copy the reporter there, open a terminal in its folder, and run the command that the app shows.
   It says `Connected` when everything works. There are reporters for Windows, Linux (x64) and Macs with Apple silicon.

A session that was open before appears at its next prompt.

Windows may warn about an unknown publisher, because the programs are not signed.
On macOS and Linux, first run `chmod +x claude-reporter`.

### Several accounts

The reporter sees which account is signed in, so each account gets a table by itself. Above it stands the part of the email address before the @,
or nothing if there is only one table. If you use
separate config folders on one computer (`CLAUDE_CONFIG_DIR`), run the install command once for each. Without `--config-dir`,
folders that T3 Code uses for its Claude accounts are found by themselves. Connect again after you add one there.

```
claude-reporter install --hub ... --key ... --config-dir "C:\Users\me\.claude-work" --label "Work"
```

### Options for install

| Option | Effect |
| --- | --- |
| `--address 192.168.1.5` | Where the app's PC is right now. The command from the app has it already |
| `--label "Work"` | Shows this name above the table instead of the one from the email address |
| `--no-text` | Keeps prompts, commands and file names on that computer, also the names of .md files |
| `--text` | Sends them again, after an earlier `--no-text` |
| `--allow-answers` | Lets you allow or deny permission questions of that computer in the app |
| `--no-answers` | Turns that off again |
| `--allow-prompts` | Lets you start finished sessions of that computer again from the app |
| `--no-prompts` | Turns that off again |
| `--config-dir <folder>` | Uses another Claude Code config folder |

Run these in the folder of the reporter too, as `.\claude-reporter.exe` on Windows and `./claude-reporter` on Mac and Linux:
`claude-reporter test` checks the connection. `claude-reporter uninstall` removes everything it added to
Claude Code's settings. The installed copy is in `.claude-classroom/bin` in your home folder.

## Answer from the app

When Claude asks for permission, you can click its character, read the whole command, and press **Allow once** or **Deny**.
Claude Code still asks in its terminal as well: the first answer counts.

This is off until you turn it on for a computer: tick the box in **Connect** before you connect, or add `--allow-answers` to the
install command. Think about who can reach the app first: anyone who uses it, or has your pairing key and can act as the
app in your network, could approve commands on that computer. It does not work together with `--no-text`, because you have to
see what you approve. Questions with several choices and plans still need the terminal, and so does a command that is
too long to show.

## Start a finished session again

Click a character on the sofa, write what to do next, and press **Enter**. The session goes on where it stopped, and its
character walks back to its table.

- Sessions of T3 Code go on in the same thread there. T3 Code has to be open on that computer.
- Other sessions go on in the background, without a terminal. What Claude asks there, you answer in the app.
- A session that is still open in a terminal gets no prompt from the app: write there.

This is off until you turn it on for a computer, with the same box in **Connect** or with `--allow-prompts`. Then
anyone who uses the app, or has your pairing key, can give Claude work on that computer. After a restart, a computer takes prompts
again as soon as Claude Code or the app has run there.

## T3 Code

Click a character, then **Open in T3 Code** on its card: the chat of that session opens. The button is there for every session that was started in T3 Code.
Only Claude sessions are shown, not those of other agents such as Codex.

When you settle or archive a thread there, its character leaves within a few seconds. Go on with the thread, and the same character is back.

**By the way** in the small chat beside the card asks a Claude something on the side. A side chat that knows the same answers, and the answer appears in the small chat. The Claude
goes on with its work meanwhile. In the app, this needs the box for prompts in **Connect** (`--allow-prompts`).

## Inside of T3 Code, without the app

The classroom can also live inside T3 Code, for the sessions on this computer and on others that T3 Code is connected to. On Windows, run `ClaudeClassroom-for-T3Code-Setup.exe`. On Mac
and Linux, run `claude-reporter plugin install`. Then open T3 Code and click **Classroom** at the top of the list.
It always stays there: if it is settled, archived, snoozed or unpinned, it is back after a moment. If you delete it, a new one is made. Only
removing the classroom takes it away.

The **Classroom** entry also tells you what is going on: it beats in warm yellow when a Claude needs you, and is green when one has finished.
It goes back to blue when you have answered, or have sent the finished one to the sofa. If you rename the entry, it keeps your name and shows no news.

The Windows setup asks whether the classroom may fill the window of T3 Code by itself. With **Yes**, the first time shows one big button,
**Open the classroom**; after that, the click on **Classroom** is enough. It uses a theme that looks like T3 Code itself, light and dark, so
say **No** if you chose a theme of your own: T3 Code would not remember it. Then open the panel at the top right and click **Maximize**,
once. On Mac and Linux, `claude-reporter plugin look on` is the **Yes**, and `off` takes it back. `claude-reporter plugin uninstall`, or the list of installed apps in Windows, removes
it again. T3 Code has to be open for that.

### Claudes on another computer

T3 Code on this computer, and the Claudes on a Linux server? They sit here too, at a table of their own, and nothing is installed on the server:

1. Connect to the server in T3 Code, as always.
2. In T3 Code: **Settings**, **Sharing & access**, **Create link**, pick the server, **Create link**. Copy the link or the code.
3. In the classroom: **Settings**, paste it under **Other computers**, **Connect**.

With SSH, the code alone is enough. Otherwise write the address before it: `192.168.1.7:3773 ABCD1234`. It lasts 30 days, and only works over SSH or
in your own network.

Questions and new prompts are answered in T3 Code itself. The app and this can run side by side.

## Questions about the program

Click the violet **?** beside **Whole room** and ask, for example "What does it mean when I send someone to the sofa?". A new Claude reads
[the guide](docs/GUIDE.md) and answers. This starts Claude Code on this computer, or asks a Claude on a connected one, and uses about 5,000 tokens of a small model for each
question. Only then does the classroom ask a model. That Claude has no tools and does not see your files or chats.

The arrow keys go from one Claude to the next: around the tables, then along the sofa.

## Timeline

Click **Timeline** to see who worked how long: the face and name of each character with its time, and one bar that is split into the time it
worked (blue) and the time it waited for you (orange). Who worked longest is at the top. It covers the last 1, 4 or 12 hours, and only
time in which the app, or T3 Code's classroom, was running.

## Advanced monitoring

Switch on **Advanced monitoring**, and the card of a character also says how it goes, and lists its steps: done, going on, and still to come.
A click on **?** says why a step is on the list, and how long it took. If Claude keeps no list of its own, you see what it did.

It also takes you to the character that needs you most. **Next step** beside it takes you to the next one, and turns green when it is time for that: once the one in view has what it needs, or when nobody is in view and somebody still needs help. While it is gray, it is off. When it is green, you can also click the teacher. "Send to sofa" takes you to the next one too. While nobody needs you, a click on the teacher tells how much more got done in the last day because your Claudes worked side by side.

**Suggestions** is a second switch, and only there while advanced monitoring is on. With it, the card offers short messages that help a Claude work better, taken from Anthropic's guides and from research papers. Nothing is sent until you click. **?** beside it explains it.

## An energy can, evenings and dust

- A mug next to a character shows that its conversation is less than 25 % full. Of those with more, the one who has been there longest gets
  an energy can, the only one on the table. For the exact number, click the character, then **More**.
- From six in the evening it gets dark in the room, and the lamps on the tables go on. At half past seven in the morning it is
  light again. You can turn this off in **Settings**.
- Where nothing happens for more than a day, dust collects. Cobwebs follow.

## Ghosts

When a session ends or is killed before its work was finished, its character turns into a ghost. The ghost leaves after
10 minutes, when you press its ×, or when you restart the app. You can change the time in **Settings**. If a computer only
slept, its characters come back as they were.

To notice this, the reporter keeps one small process running on each computer while Claude Code sessions are open.

## If nobody appears in T3 Code

The page says what is wrong, and so does `claude-reporter plugin status`. New accounts in T3 Code are connected by themselves within a minute.
Sessions in WSL cannot appear in T3 Code's classroom. The normal app shows them: treat WSL like another computer.

## The sofa

A character that has finished stays at its table and waves at you now and then, also when its session is closed. Once you have
seen it, press the × on its label, or **Send to sofa** on its card: it stands up, walks slowly to the sofa and jumps on a free place.

This also settles its chat in T3 Code. Un-settle it there, and the character comes back to its table. The teacher explains that the first time. T3 Code
settles no chat that is still running or waits for an answer: then settle it there later. The app can only do it for a computer that takes prompts
(`--allow-prompts`).

The latest sits nearest to the tables, and who finished longest ago sits furthest away. At most 20 rest there, for up to 7 days: then the
oldest leaves first. Click a sleeper for its details or to start it again, or click the sofa to see all of them and to clear them.
That list also has whoever finished today and is still at its table, and **Copy** takes the work of today as text.

Click someone who walks to the sofa: they stop, turn to you and wait until you close their card or click somebody else. Someone who
hurries back to work only looks up for three seconds.

## Themes

Click **Settings** to choose who sits at the tables: calm floating cubes, orbs or slabs, robots, smirks (tiny people who all
raise one eyebrow), goofs (silly little helpers), ninjas, Pips or Claude figures. The change is immediate, and a session keeps its character for ever, also after a restart. The switches for
notifications are there too.

## When a Claude needs you

On Windows, a note comes up at the bottom right of the screen: who needs you, what for, and since when. It stays there, in front of everything,
until you have answered. Click it to go there: the chat opens in T3 Code, or the app comes to the front. The × puts it away, until that Claude
asks something else. It also comes when an error or a usage limit has stopped a Claude. It never takes the keyboard from you, and waits while you
play a game or give a presentation. You can switch it off in **Settings**.

## What the statuses mean

| Status | Meaning |
| --- | --- |
| Working | Claude is thinking or using a tool |
| Needs you | Claude asked a question (in its question box, or at the end of its answer), wants permission, or has a plan ready |
| Stopped | An error or a usage limit of the API stopped Claude |
| Finished | Claude completed its reply, and its agents are done too. Becomes Idle after 30 minutes |
| Idle | The session is open with nothing running, or you interrupted it |
| No signal | It was working, but has been silent for 15 minutes |
| Offline | It was working, but its computer or the classroom has had no connection for 3 minutes |

A stopped character has lightning in its eyes, and a red warning sign spins above it. Point at it to read the error. The card
also has a **Resume** button that tells the session to continue. This needs "Let me answer questions and send prompts from this app" for that
computer in **Connect**, like every prompt from the app. A session that is still open in a terminal goes on there: write "continue", or "/compact" if its chat is full.
After a restart of the app, stopped sessions are still there; after a day they leave.

A character that needs you sits in a big orange bubble that beats like a heart until you respond.

Everyone works on a tiny computer. Code runs over the screen while Claude works, and it shows `!` or a check mark
when it needs you or is finished.

A speech bubble shows what a character is doing right now: the commands it runs (`cd · find`, `git push`), the file it
edits, or three dots while it thinks. Each action stays for at least 4 seconds unless a newer one replaces it.
With `--no-text`, bubbles only name the tool.

When a session starts several agents, they sit down next to it as a team: all look at one big screen, and each has its own
keyboard and mouse. Click them to see which agents they are. An agent that is done is pulled into its parent like by a magnet.
Agents that T3 Code runs as threads of their own sit with their parent in the same way. When a session finishes, a neighbour gives it a high five.

Hold the mouse over a character to see its original mission in two words.

Right-click a character to give it a name. It keeps the name for good, also after a restart. **Use its own name** takes it away: then it has the title
of its chat in T3 Code, or else the name of its folder. Whoever has finished has a green tick in front of the name.

The card of a character says **how it goes**: whether all is well, or what Claude seems to struggle with ("Seems to struggle to find the git repository"), what you can
do about it, and what Claude wrote last. Once it has finished, it says why Claude thinks that its work is right. This changes while it works. It is worked out on your computers and costs no tokens.

Click a character for details. Behind **More** are also the .md files that Claude read with its Read tool, latest first. Click one of its
agents to see only that agent's files. For sessions on the app's own computer, click a file to read it right there, with its headings and lists. For other
computers only the name is shown, because the app never fetches files. Files that Claude Code loads by itself, such as
`CLAUDE.md`, are not in the list.

| Mouse | Effect |
| --- | --- |
| Wheel | Zoom |
| Click on a character | Comes close to it and opens its card |
| Click on the floor | Closes the card and shows the whole room again |
| Drag | Move the room |
| Right-click on a character | Give it a name |
| Drag with the right button, or **Ctrl** + drag | Turn the room |
| Double-click on the floor, or **Whole room** | Back to the normal view |

## Good to know

- Only Claude Code sessions that run on a computer with the reporter are shown. Sessions in the claude.ai
  cloud are not, and neither are normal Claude chats.
- After you approve something in the terminal, "Needs you" stays until that tool has finished: Claude Code does not report
  the approval itself.
- When Claude runs several tools at once and one waits for permission, another one finishing can briefly show Working.
- Reports are encrypted with your pairing key. The app needs no cloud service. It never
  talks to the internet: other addresses than those of your own network are refused, in both directions.
- The reporters find the app by its PC's name, so a new network address does not matter. If you rename that PC, run the install
  command again. The name is only asked for in your own network, never at a name server. If a computer cannot find it (this can happen in WSL, and on some Linux systems), use the PC's
  address in `--hub` and give it a fixed one in your router.

## Problems

| What you see | What to do |
| --- | --- |
| `no answer in time` | Is the app open? Is it allowed in the firewall? Is the network set to Private in Windows? |
| `pairing key does not match` | Copy the command from the app again |
| `clocks differ` | Turn on automatic time on both computers |
| No character appears | Restart that Claude Code session, then look in `.claude-classroom/reporter.log` in the home folder |

## Build it yourself

Install [Rust](https://rustup.rs), then:

```
cargo run --release -p claude-classroom -- --demo
cargo test --workspace
scripts/publish.sh      # on Linux; its first lines say what it needs. Writes everything to dist/
```

How it works inside: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
