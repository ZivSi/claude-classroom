# Claude Classroom: notes for Claude

Claude Code sessions as characters in a classroom, inside T3 Code: a page in its browser panel and a helper, in Rust. Read
`docs/ARCHITECTURE.md` before changing the protocol, hooks or drawing. All code is in `crates/`: `core`, `gfx`, `scene`, `web`, `note`, `reporter`, and the page is in `plugin/page`.

**Only the version for T3 Code is supported.** The user stopped the app with its own window (`crates/app`, `installer/classroom.nsi`), also for
other computers. Its code stays and must compile, but gets no new features, checks or setups. What is said about "the app" below is about that one.

## Commands

```
cargo test --workspace                                  # everything
cargo clippy --workspace --all-targets                  # no warnings
cargo run --release -p claude-classroom -- --demo       # made-up sessions, no server; add --busy for more life
scripts/page.sh                                         # dist/page/: the page of the T3 Code plugin (docs/plugin/PLAN.md)
scripts/publish.sh                                      # dist/: the setup for T3 Code; APP=1 also the old app
```

The app also runs on Linux, which is how to look at a change without Windows:

```
cargo build --release -p claude-classroom
xvfb-run -a -s "-screen 0 1280x800x24" bash -c \
  'target/release/ClaudeClassroom --demo & sleep 5; import -window root shot.png; kill $!'
```

## Decisions the user made

- One big shared table per account, with that account's sessions seated around it. Email addresses are in the way: above a table stands only the
  part before the @, and nothing if it is the only table.
- Flat 2D isometric drawing in the style of a light blue classroom with toy robots. Keep the robots original.
- Sessions run on other computers, so status arrives over the network.
- Robots are spread out. The label is one speech bubble of light glass with a tail: the name, and below it the current action (find, cd) or "Working",
  with moving dots after the words. There is no second bubble. Whoever needs the person or has stopped has a rosy pill with a red sign. Never blur behind labels: it
  made the room four times slower to paint (`label.rs`, `glow`).
- The default characters are Cubes; with Orbs and Slabs they are the sober ones: no face, no arms, no legs, they float (`figure/`). Nothing may give them limbs.
- A big bubble with a beating animation surrounds a robot when action is needed.
- Cubes are the default theme, and Orbs and Slabs are of the same kind (`figure/faceless.rs`): no face, arms, hands, legs or feet, anywhere. They float,
  and one glowing line shows how they are. What others hold floats beside them. Whoever once chose a theme keeps it.
- Other themes in Settings: robots, smirks, goofs, ninjas, Pips, Claude figures. The user had tiny humans and tiny figures removed.
- Smirks (`smirk.rs`) are many tiny people with the face from a comic drawing that the user sent: bald, white, one eyebrow up, half-closed
  eyes, a smirk. Keep that expression in every status, and the head round from all sides.
- Goofs (`goofs.rs`) are the user's wish for film-like little helpers, as characters of our own. Pips are our own characters too
  (drop-shaped, with a sprout and a scarf). They replaced a theme that came too close to film characters: never draw those.
  One clear Pip per seat and a tiny one on the table: a heap of them on one chair looked weird to the user.
- An L-shaped sofa with some beanbags stands away from the tables: never one long sofa. It looks like one piece: the backs join in the corner. Finished tasks lie there. When a
  person dismisses a finished session (× on its label, or its card), its character stands up, walks slowly to a free place and jumps
  on it. Never before, also not when the session is closed or lost (`Session::waits_to_be_seen`).
- In T3 Code's list, our thread shows only its icon and name: no buttons to settle, snooze or delete it, no computer, no AI. The row with the
  address above our page is hidden as well (`plugin_t3.css`). T3 Code's menu of the right mouse button cannot be changed; `Keeper` takes that back.
- Those who walk have tiny legs and rock from side to side (`stride.rs`), and walk upright in serious mode.
- White game controllers with blue light lie around the sofa and on an armrest (`gamepad.rs`). Only the controllers: no console, no screen, no logo.
  Whoever walks into one kicks it, and it slides, spins and bounces until friction stops it. While all lie still, that costs nothing.
- Whoever rests has "Return to Desk" (`bring_back`, un-settles the chat, sends nothing to Claude) and "Delete from Classroom" on its card.
- "Send to sofa" also settles the chat in T3 Code, and un-settling it there brings the Claude back to its table. The first time, the teacher
  explains that, bigger and under a spotlight (`lesson.rs`). Once only (`knows-sofa`, `KnowsSofa`).
- A session has the same character for ever, also after a restart: its look is a hash of the session id and of nothing else
  (`cast.rs`). Never let anything else decide it, such as the order, the computer or who else is there.
- A click on someone who walks to the sofa holds them still until the person is no longer focused on them (`Walk::hold_still`). Those on their
  way back to work only look up for a moment. Whoever goes to the whiteboard, writes there or comes back stands still like those on the way to the sofa.
- Whoever has finished waves for attention from the table, with pauses (`Figure::wave`), but not in the spotlight. "Needs you" stays the louder one.
- A right click on a character gives it a name for good, also after a restart. That name is then also what hovering shows. Without one, it has the
  title of its chat in T3 Code, also when that changes, or else the name of its folder (`Session::name`).
- A label has up to two lines for the name, and the status. Whoever has finished has only a green tick, and up to three lines (`label.rs`).
- An agent that is done is pulled into its parent like by a magnet (`merge.rs`).
- A thread that the person settles or archives in T3 Code has no character. When it goes on, the same character is back.
- Automatic messages are shown in easy words: `Delegated task "Review primes.py"`, no ids and no results (`plain_task.rs`).
- Characters walk on tiny legs and waddle from side to side like a small creature. No long human legs.
- On the sofa, the latest finished sits nearest to the tables and the oldest furthest away. At most 20 rest there.
- A finished session can get a new prompt from the app and goes on. Only for a computer installed with `--allow-prompts`.
- Sessions of T3 Code must appear on their own, and everything between the app and T3 Code has to work end to end: test it with the
  real T3 Code. The button "Open in T3 Code" on the card opens the chat, every time and for everybody.
  It says "Opening…" at once. A click on the character itself does not: it comes close and shows its card.
- The program stays clean and simple: few controls, few words.
- Small and light: the installer stays far below 10 MB, and memory use as low as possible.
- Hovering over a character shows its original mission in two words.
- The task stands right below the name on the card: a short name from Claude itself, not the prompt, which is only there without one or under "More".
- The card of a character shows the .md files it has read, but only under "More". The card of one of its agents shows them at once. Clicking a file shows it as
  formatted Markdown (`markdown.rs`, and the same in `room.js`). In the app, bold words within a line are plain.
- "Changed files" in Settings is off until the person switches it on. Then "More" has a button of its own that opens the list, never by itself: names only, because
  the card stays clean and easy to read.
  Each file has a sign with its kind, its folder and how often it was edited: not just text. A click shows what is not committed yet in it, with - and +, and says that this can also be from others.
- Whoever worked and has no connection for 3 minutes is "Offline" and sits still: never a character that is stuck in the middle of a movement. A long step on a computer that answers is not that.
- The card of an agent is like that of a Claude: its real name, task, what it does now, steps and DoD. The DoD is only what its prompt says, or else
  the agent itself: never made up, and never called met: a done one says "Not checked". Whoever looks at the card can still read what it reported.
  Agents are asked for these lines only while advanced monitoring is on.
- The card must be right and in sync above all else, also at the cost of tokens. Under each step that is done stands what came out of it, in Claude's own words
  (its line "FOUND: ..."): a finding, a number, what was hard. Never made up: without one, the reason stands there as before.
  At the end, only the steps that it began get a tick. The others stay open, so that the person sees what may be missing.
- "Advanced monitoring" is a switch in the header. On: the card says how it goes in a few words,
  then the tip, then the steps that Claude has done and intends to do, in at most three words each, with a "?" for why and how long. At most 8 are in view, the present one among
  them. The others fold into one line above and one below, and a click shows them.
  Rules make all that (`insight.rs`, `trouble.rs`, `plan.rs`). The program asks a model only when the person asks a question with the "?", while
  "Teacher checks" or "Your way" is on, or when it asks a Claude on another computer about its own work (below).
- "Teacher checks" in Settings is off until the person switches it on. About every 3 minutes, and for a step that runs for 5 or 15, a Claude without tools (`plugin/watch.rs`, `WATCH`)
  reads the latest steps of each Claude that works and has news, with those of its agents. The person said that tokens don't matter for this. It has to name the step that shows the problem, and be sure or say it twice. Then that Claude lights up (`Worry`), and the card
  has a message to send, or "No need". Nothing is sent by itself. False alarms are worse than a miss: after a change of its question, run the ignored test
  `how_often_the_teacher_is_right` with the cases in `watch_cases.txt`. It costs tokens. When a Claude has finished, the teacher checks once whether the definition of
  done is met (`Verdict`, `how_well_the_teacher_knows_the_end`, `done_cases.txt`). It takes the points only from what the person asked for. What cannot be seen from the
  steps is "not proven", and only "missing" lights up.
- While nothing is wrong, the same look can give one tip that is made for this very work (`Session::idea`, `plugin/tips.rs`): a limit of the task that nobody checked, a finding that it passed over, parts
  for agents. Only with Suggestions on. It calls nobody loudly, none comes twice, and "no tip" is the usual answer. It must quote where it comes from, and may name no file, address or
  dangerous command that is not in the task or the diary. After a change, also run `how_good_the_tips_are` (`tip_cases.txt`) and `tips_and_warnings_go_together`.
  A tip stays for at least 3 minutes, also if the next look has none: the user does not want it to vanish while reading it.
- "Your way" in Settings is off until the person switches it on. The user does not want a Claude that decides about the others ("otherwise I'd give all of them auto mode"): the classroom only
  words a question that the person would ask, by a rule from their own decisions, and only their click makes a rule or sends a question. It never guesses about a permission or
  about what is hard to undo. At most one question after the plan and one near the end, always with its rule, and silence is the usual answer. The rules stay in one file on this computer
  (`plugin/way.rs`), and what the person forgets, or keeps "only this time", must never be offered again, also not in other words: the words are kept for that, the program knows
  most of them again and the model is told the rest. The opposite is a new wish. Only the person brings a rule back. After a change of the questions to the model (`plugin/way_asks.rs`), run the ignored test `how_well_it_asks` (`way_cases.txt`). It costs tokens.
- With "Your way", the program also keeps an agenda of the user: `agenda.md` in its own folder (`plugin/agenda.rs`), what they are after. The user wants it to grow by itself from what they write to
  their Claudes, and to be made shorter every two hours. So nobody has to approve a line, but each one has to quote a message of theirs, and nothing about their private life goes in. It is internal:
  the user wants no list, button or "Forget" for it on the page. What says the same as a forgotten rule stays out of it. What they write into the file themselves counts more than any answer of a model. It only helps to word questions, and is no rule.
  After a change, run the ignored test `how_the_agenda_reads`.
- A Claude that an error or a limit stopped gets one ready message to go on, never before a limit has reset and never with a guessed time. If the same program is missing for two Claudes
  of one computer, a tip says so once (`plugin/missing.rs`). Both are rules, no tokens.
- Whoever has finished and says itself that it did not run or test its work gets "It says itself that it did not run this. Ask it to run it now." (`unchecked.rs`): rules, no tokens.
- Settings has a soft box in a colour of its own for each part: Look, Suggestions, Start and reminders, Other computers, When something went wrong. A long text is behind a "?".
- The violet "?" is the last button on the right, after "Whole room". It is for questions about the program. A new Claude reads `docs/GUIDE.md`, which is in the helper, and
  answers on a card (`guide.rs`). Only a click on "Ask" starts it. It has no tools, none of the person's settings or hooks, and is no character in the room.
- "How can I improve?" in that window: the teacher comes to the front beside a board (`day.rs`, `Lesson::with_board`). One tip at a time: what it saw, with a real
  example from the last day, what to try, and a better prompt if that was the problem. The first tips are measured and come at once, the others from a Claude
  without tools (`TEACH`). No tip comes twice, also after a restart. It may name what went badly, but stays friendly. Only a click starts it.
- `docs/GUIDE.md` is brought up to date in the same commit as each change that a user can notice, from the code as it is: simple words, real names
  of buttons, at most 16,000 characters, because it goes along with each question. If nobody can notice the change, the commit message has the line
  "Guide: no change needed". A Stop hook (`.claude/settings.json`, `scripts/guide-stop.sh`) and `scripts/hooks/commit-msg` ask for that.
- The user drew the header too: round pills, "Next step", "Suggestions" and "Advanced monitoring" with the switches after the name, and at the right
  Timeline with a clock, a gear for Settings, "Whole room" and the "?". The number in "Next step" says how many wait. The line below the title never
  reaches that button and its ring.
- The font of the page is Inter Display (`plugin/page/font.woff2`, license in `docs/font-license.txt`), as in that picture. It is in the page, because Windows
  does not have it. Only Latin letters, 400 to 700; others come from Segoe UI. The notes on the Windows desktop have the font of Windows.
- The card folds the boosts until one fits now. A click of the person wins until that changes.
- Every X on the card is the same red sign (`signOf`), and says in exactly three words what went wrong (`Trouble::in_short`).
- Whoever has got an answer needs nobody, wherever it was given: on the card, in the small chat or in T3 Code. But a question that still waits must never
  disappear: without a sure sign that it is over, it stays.
- What it does now stands below the task as "Current sub task". A finished one says "Was DoD met?", and "Not checked" if no check has been made: never claim one.
- "Suggestions" is a second switch beside it, with a "?" that explains it, and only there while advanced monitoring is on. It turns the boosts
  (`boost.rs`, `docs/BOOSTS.md`) on and off: on the card, in what the teacher says, and as a reason for "Next step". Several can be sent as one
  message: they are chips, and an outline says which are picked, no check boxes. All are in view until "Show less" folds them away. "Wrap up" and
  "Only needed tests" (`checks.rs`) are only there while they fit. They must never push a Claude to skip a check that is needed. Whoever has finished gets none.
- "Claude wrote" is only for the middle of the work. Whoever has finished has "Why Claude thinks he is done" instead, below the steps: the sentences of
  its last message about what it has finished, what is left or stopped it, and how it checked, or else what its steps show (`proof.rs`). Nobody is asked for it.
- While nobody needs the person and it has no other advice, the teacher offers "Click here for a motivation boost." A click makes it tell, large,
  how much got done in the last day, as "5X" and "+400%": all work of the Claudes against the time in which any of them worked (`Timeline::cheer`).
  Always measured, never made up, and never a number that is no gain, such as 1X or below.
- Teacher is short: a few words on what is wrong, then what to do: "The tests fail. Send it "No shortcuts"." Without the first part the user
  asks why. What is clear by itself has none: "Allow or deny it.", "Nobody needs you." No long explanations and no alternatives.
- The one who gives advice is called Teacher, with that name above its words, big round glasses, a dark suit with a purple tie and a pointer stick (`teacher.rs`).
- The tip is never guessed: Claude itself is asked with each prompt what it needs from the person, and "nothing, I'm good" is a fine answer
  (`ASK_FOR_TIP`). Where Claude has no to-do list, as in T3 Code, it is asked for its steps too (`ASK_FOR_STEPS`). With "Teacher checks" off, this is the only
  thing in the program that costs tokens by itself, together with the invisible question below, so keep it short.
- The card has to match what a Claude really does. Each Claude in T3 Code, here or on another computer, is asked itself every minute, and sooner while its card is open, in a
  side chat in fixed lines (`plugin/itself.rs`): the user wanted that, also if it costs tokens. Never write into its real chat for it. It may do nothing without permission,
  and only while it works, has news and the room is open: waiting costs no tokens. What it said goes from the card once it is old.
- Under a tip that asks for something is one line to answer it, and nothing under "nothing, I'm good". In T3 Code the answer goes into that chat at
  once, also while Claude works (`plugin_t3::say`). In the app it goes through `PromptDesk`, for T3 Code sessions of a computer with `--allow-prompts`.
- With T3 Code, a permission or question is answered right on the card (`plugin/asked.rs`). Always the whole command or change, else no "Allow".
  Only "Allow" and "Deny" for this one time, never "always". No shortcut and no focus on them. Only for the request that the card shows. Plans stay
  in T3 Code.
- The speech bubble beside the card opens a small chat (`plugin/chat.rs`, `GET /chat`): two lines at most for each message of Claude, a click shows all. What is sent there asks for short
  answers (`SMALL_CHAT`, which every reader of prompts takes off again). The quick answer stays on the card too. "By the way" in the chat asks something on the side: a forked side chat
  answers, and its work goes on (`Aside`).
- On the card, "Open in T3 Code" stands beside the name: a blue link, and a red button when Claude needs the person. "Whole room" and then the "?" are always
  the last buttons. While the box below shows what Claude wants, the line with its status says only "Needs you".
- The user drew the card (the info window) themself: one white sheet 420 wide, thin lines between its parts, small gray capitals as titles, blue for
  what can be done (`#card.session` in `room.css`). Keep to it. Only the task (amber) and "Claude wrote" (blue) stand on a colour, in bold, and a small
  rocket is beside "Boost this Claude". It takes the place of the earlier soft colours, only there: other
  cards still tell their parts apart by colour. "New tokens" are one bar with two parts, and the old chat that is read again is only a small line
  below: it made people think that so much was used. The old app still has its earlier card.
- There is no switch of its own for going to people. With monitoring on, the program goes to the one who needs the person most, who is in a spotlight,
  while the rest of the room is a bit darker (`spotlight.rs`). They wave to the camera once when the light comes, and again and again only if
  they need the person or an error has stopped them. "Next step", the
  button beside the switch, goes to the next one. It never jumps by itself. That button is gray and off, so a click does nothing,
  while nobody else needs the person or they are not done with the one in view: an answer, help after an error, a result, a pull request (done when they come
  back from their browser). A closed card counts as done. Then it turns green, and a light runs around its edge (only a turning layer, no repaint). "Send to sofa" goes to the next one as well, if there is one. The teacher says what to do for the one in view (`productive.rs`). A click on it does the same as "Next step", but only
  while that is green: otherwise it does nothing. It always stands at the top left, below the title,
  whatever is in view or open. That strip of the window belongs to it, so the room begins below it and it hides nobody (`teacher.rs`).
- One in four has cool sunglasses with tinted glass (`Figure::shades`), always the same ones, by the id of the session. They mean nothing. Whoever needs the person, has stopped or sleeps wears them on the forehead, so that
  the eyes stay visible. Whoever tests has the square glasses instead, and the Teacher never has any.
- Everyone works on a tiny computer, except whoever runs tests: a small laboratory stands there instead (`laboratory.rs`), with a white coat and square
  glasses, and the label says "testing" with moving dots. They let drops of colour fall, take notes, measure and swirl. Calm, no explosions.
  It lasts at least 20 seconds, and ends at once when somebody needs the person, has finished or is gone (`core/src/testing.rs`).
  A team keeps its shared screen: there, only the session itself gets the coat and the glasses. Whoever tests has full hands: no high fives, no tossing,
  no calls, no whiteboard. The kit moves away while they write, and a body hides what is behind it.
- Whoever makes a plan has a paper notebook instead of the computer (`notebook.rs`), writes some lines and scratches its head with the end of the pencil. That is
  plan mode, or a step of its own list that is a plan (`core/src/planning.rs`). The label goes on showing what it does, and "planning" instead of "Working".
  Tests come first. A team keeps its shared screen. Its hands are full like those of whoever tests.
- Whoever has finished lets the eyes wander to the ceiling and to the sides (`wondering` in `figure.rs`). No closed, happy eyes: the user does not like them.
- Ctrl and dragging turns the room as one solid piece: never change the distance between tables or the scale during
  the drag. The unturned view must keep its flat 2D look exactly: the user loves it. After any
  change to the drawing, compare a `--demo` screenshot with `docs/images/classroom.png`.
- A turn that ends with a question to the person is not finished: it needs them (`asks.rs`), however Claude asks. Its label says "Needs acknowledgement".
  Claude says so itself: it is asked to end each turn with "Expecting input: Yes" or "No" (`ASK_FOR_TIP`), and that decides. Only without that line do fixed rules read its sentences.
  If the question is a choice, it also offers two answers ("ANSWERS: A | B"): they are buttons on the card and in the small chat, and a click sends one. The line below is for any other answer.
- Whoever waits for a command in the background is not finished either (`waiting.rs`, `Session::is_waiting`): the label says "Waiting", and it looks at its
  wristwatch (`wristwatch.rs`). A step whose command still runs never gets a green tick, and the steps go on one by one, never all at the end.
- A session that an API error or a limit stopped: lightning in its eyes, a red warning sign that floats and spins above it, the error when
  the mouse is over it, and a button to resume. It is no ghost, even if its Claude Code has closed.
- Everybody who works moves like the Claude Code mascot in the GIF that the user chose (`typing.rs`): grabs the laptop, slams it on the table, both
  arms up, then bent over the keys and hammering at them. Nothing flies around. The slam is rare, once in 4 minutes: more was too much for the user.
- Ghosts: a session that ends or dies with unfinished work stays as a ghost until its × is pressed, the app restarts, or a timer runs out.
- Long tables turn corners instead of getting long and boring. They never touch another table, the sofa or their own chairs.
- The mouse alone is enough: the wheel zooms, dragging moves, no zoom buttons. The right button turns. On the page, the arrow keys also go from one
  Claude to the next: around the tables, then along the sofa, then again from the start (`SceneView::neighbour`). Not while the person types.
- A click on a character glides close to it, and a click outside shows the whole room again (`follow_selected`). Whoever moves the view then keeps it.
- It must run fast on a weak Windows computer. Measure before and after any change to the drawing.
- A high five happens only when a session has just completed its work, never at random. Neighbours toss things now and
  then. Later the user asked for two more things, phone calls and the whiteboard. Nothing else: the user had hugs, visits to help and
  chatting removed, and any words with it. Bubbles only show real actions.
- A phone call (`phone.rs`): every 2 to 4 minutes, one in the whole room, between two who only work and do not sit beside each other. They
  talk in turns, nod or shake the head, and hang up at once when one of them has something else to do. No words, only small arcs of sound.
  A yes bends the head at the neck (`Camera::bent`), and never slides it down. Nobody gives the answer that the other one has just given: the
  user saw it as copying.
- The whiteboard (`whiteboard.rs`): every 3 to 5 minutes one of those who work walks there, writes for 10 to 20 seconds and walks back. Only
  one at a time. It must be readable at the normal zoom, and only true things stand there: its present step and the next one. It takes
  room that is free, or almost, and stays until the next one wipes it.
- When a session fans out agents, they all sit at one shared computer, and each has its own keyboard and mouse, like a
  team that works on something together. Teams never face each other: each has its own stretch of the table.
- Tables keep their order, also after a restart of the app.
- No budget on the tables: it was there and the user had it removed.
- At most one energy can on a whole table, the black one with the green claw mark, beside whoever has been there longest with a context
  that is a quarter full. The user wants it clean: no heaps of cans. Dust and cobwebs collect where nothing happens for days.
- It gets dark in the evening, with lamps. By day the light blue look stays exactly as it was.
- Permission questions can be answered in the app, but only for a computer that was installed with `--allow-answers`. Always show
  the whole command, and never make this the default.
- The timeline, in the app and in T3 Code, shows the faces and names of the characters, how long each worked, and one bar split into worked and
  waited. The user found bars along the hours of the day hard to read. Not chosen: branch stacks, replaying the day, sounds, search.
- Computers find the app by host name, never only by address: the address can change.
- In T3 Code, the Classroom entry is a soft, subtle blue with a yellow edge and a robot, set apart from the others by a thin line. The user
  wants no pink there, and a bold colour was too much. When a Claude waits or was stopped, it turns warm yellow and beats like a heart. When
  one has finished and is not on the sofa yet, it is green. The name says how many (`title` in `plugin_t3.rs`). Its text keeps T3 Code's own colours (`plugin_t3.css`).
- Whoever has finished and opened a pull request shows a pill of golden glass, "PR for you", instead of the green tick (`core/src/pull_request.rs`). It is
  also the last step, bold, on the card. A click there, and nothing else, opens its address in the person's browser (`links::open_pull`). No orange for it.
- In T3 Code, nobody can settle, archive, snooze or unpin Classroom, and it is always the first in the list. T3 Code cannot forbid that, so the helper
  takes it back within about a second (`Keeper::guard`). If the person deletes it, a new one is made. Only a removal takes it away.
- The Claudes of another computer (T3 Code on Windows, Claude Code on a Linux server) sit in the room as well. The classroom reads them from T3 Code
  there (`crates/reporter/src/plugin/remote.rs`), and nothing is installed on that computer. The person only types its name or IP: pasting codes was too
  hard. The helper logs in with the PC's own ssh and lets the T3 Code that runs there make a code (`plugin/ssh.rs`). A password is never saved or logged.
  A pasted link still works. Never take T3 Code's own saved sign-ins for that. This was "super important" to the user.
- In T3 Code, a click on Classroom has to show the room in the full window, without panels, Maximize or Settings. T3 Code itself allows this only
  through the theme (`plugin/t3/README.md`): one click more the first time. The Windows setup asks before it replaces the person's theme.
- T3 Code starts in the classroom, and a switch in Settings turns that off. It never takes a person away from a chat later (`Room::begin_at_home`).
- Do not touch the user's Claude Code status line.
- Whoever needs the person gets a note on the screen (`crates/note`), in the app and with T3 Code. It stays until that is answered, clicked or put
  away. With T3 Code, a click on it leads to that Claude in the classroom, with its card open, and never to the chat (`Room::noticed`). The user did not want the popups of Windows that leave after 5 seconds. Only "is finished" is still one of those.
- First version: details on click. Not chosen: widget mode.
- Nothing goes to the internet: no telemetry, no update check, no website, not even as a fallback. The version in T3 Code only talks to
  127.0.0.1 and to T3 Code on computers that the person connected in Settings, and the app and its reporters only to others, all in the same local network (`crates/core/src/near.rs`): the program is airgapped.
  An address or name that does not look like the local network works only for a connected computer that the person has confirmed with a second click.
  `crates/reporter/tests/airgap.rs` fails if new code opens a connection, names a website or brings a network library. For a question with the "?",
  the helper starts the person's own Claude Code, which has a connection of its own, or asks a Claude on a connected computer. The helper still opens none.

## Rules that are easy to break

- No crash, ever: no `unwrap`, index or arithmetic that outside data can make panic. Everything from the network is hostile.
- Memory: no needless copies per picture, no caches without a limit, and small stacks for threads.
- Few and small dependencies, each with a reason. No async runtime, GPU, regex or date crate.
- Everything must compile for Windows (`cargo check --target x86_64-pc-windows-gnu`) and Linux, the reporter also for macOS.
- `crates/reporter/src/scenarios.rs` plays real hook input, `card_scenarios.rs` beside it compares the card and the watcher after each event, and
  `crates/core/tests/all/random_life.rs` plays whole random days.
  Extend them when a rule about sessions changes.
- The watcher must never hold on to pipes of a hook, or Claude Code waits for it.
- `claude-reporter ask` is the only command that may print a decision, and only one that a person made in the app.
- `claude-reporter hook` must print nothing and exit with 0, whatever happens. Output from some hooks is
  added to the user's conversation, and exit code 2 blocks Claude. Errors go to `failures.txt` beside the program (`failures.rs`), with the place in the code
  and, in the helper, a traceback. Log whatever goes wrong with `log`, and never what a person wrote, or a key. The page tells its own errors with
  `POST /failed`, and "Copy failure log" in Settings reads them with `GET /failures`. The names of the functions stay in the release for that.
- Hooks are async and finish in any order. The hub orders reports by `sent_at`, the hook's process start time.
- The user's `settings.json` is theirs. Refuse to write if it is not understood, and remove only our own entries.
- Never read or send Claude credentials. From `.claude.json`, only `oauthAccount` ids and email are used.
- Every hook starts the reporter, so its start time and size matter: few dependencies, and on Windows no library for windows or drawing in its
  import list. What needs one loads it late (`late!` in `crates/gfx/src/late.rs`, `core/src/links.rs`).
- A prompt never goes through a shell or into arguments, only through a pipe, and one that was handed out is never handed out again.
- Report fields are optional, and null means "unchanged". New fields must follow that, so versions can mix.
- Events of `SessionStore`, `AskDesk` and `PromptDesk` arrive on server threads. They only wake the window.
- In a scene, whatever is added or drawn first is behind.

## Older T3 Code and serious mode

- Older versions of T3 Code have to keep working, on this computer and on connected ones. Decide by what is there (protocol number, file, table), not by the
  version. `plugin/t3/README.md` says what was tried. A reason why the entry is not in T3 Code is never hidden: setup, `failures.txt`.
- `SceneView::serious`: no sofa, high fives or waving, and a normal walk. `SceneView::no_sofa` (Settings, "Sofa") only takes the sofa away. No text may say "sofa" then.

## Not verified yet

`docs/INFO-CARD-AND-YOUR-WAY.md` is the record of the work on the card, "Your way" and the agenda. **The agenda has many known bugs** (its section 7), each with a failing test in
`docs/agenda-bugs/`. Read that before you touch `plugin/agenda.rs`, and take a bug out of the list once it is fixed. No real model has answered for "Your way" yet.

Written and built on Linux, and tried in Wine. These have never run on a real Windows 10 or 11 by us: the note on the screen, notifications, the firewall rule of the
installer, the click that opens T3 Code, and new prompts through T3 Code's `t3.cmd`. Remove this section once the user confirms them.
