# Architecture

```
 other computer                                        app PC
 Claude Code ──hook JSON──▶ claude-reporter ──HTTP──▶ HubServer ▶ SessionStore ▶ SceneView
                            reads transcript           decrypts     merges         draws
                            and account name                          └─────────▶ Notifier
```

| Crate | Role |
| --- | --- |
| `core` | What both programs share: report format, encryption, `SessionStore`, `AskDesk`, `PromptDesk`, `Timeline` |
| `reporter` | `claude-reporter`, a small command-line program that Claude Code starts on each event |
| `app` | `ClaudeClassroom`: the window and its cards (`main_window.rs`, `ui/`), and server, files and notifications (`services/`) |
| `scene` | The room and everybody in it. It knows nothing about windows |
| `gfx` | A small software renderer. It has no dependencies |
| `note` | The note on the screen that says who waits. The app and the plugin's helper have the same one |
| `web` | The same room as a page inside T3 Code, in WebAssembly. See `docs/plugin/PLAN.md` |

## The timeline

`Timeline` (`core`) looks at all sessions after each change and at least once a minute, and lengthens or starts a span. A gap of over 90
seconds means that the app was off, and stays empty. It keeps 12 hours in `timeline.json`.
`shares` adds them up for the picture. The plugin's helper has one of its own, saved every five minutes.

## The note on the screen

`Notes` (`note`) gets everybody at the tables after each change. Whoever waits or was stopped by an error is on the list, and after 1.5 seconds
on the screen: many permissions are given by a rule at once. Its window has a thread of its own that ends when nobody waits. It is above all others but
never active, so it takes no keys. At most four stand in it, the longest wait at the bottom, so that nobody moves when one more comes.
What the person puts away is remembered by session and question (`notes.json`), so the next question comes up again. In the helper, a click brings T3 Code to the Classroom and says `lookAt` in the room's state for two
minutes: each page goes to that Claude once, also one that only opens because of it.

The functions of Windows for it are only loaded when they are called (`late!` in `gfx`): `claude-reporter` starts with every hook, and would load
those libraries each time.

## Why hooks

Transcript files alone do not say that Claude is waiting for permission. Hooks do, at the moment it happens.
The cost is one short process per event; `async` keeps
Claude from waiting for it. The [hooks reference](https://code.claude.com/docs/en/hooks) describes the input.

`hook_installer.rs` adds one entry for each event in the list of `hook_translator.rs`. It uses `args`, so Claude Code starts the
program without a shell and paths with spaces are safe. All are async except `SessionEnd` and `Interrupt`: there Claude Code may
exit or ignores `async`. The first install saves `settings.json.before-classroom`.

| Hook event | Status |
| --- | --- |
| SessionStart | Idle (unchanged after compaction). A question or error that ended the last turn stays until the next prompt |
| UserPromptSubmit, PreToolUse, PostToolUse, PostToolUseFailure | Working. A tool that failed because of an interruption changes nothing. The prompt that says that something in the background is done (`goesOn`) is no new task |
| PreToolUse for AskUserQuestion or ExitPlanMode | Needs you. T3 Code keeps a question with choices when it closes, so such a session goes on waiting, as with `reply` |
| PermissionRequest, Notification that asks for input | Needs you |
| Stop whose `last_assistant_message` says "Expecting input: Yes", or without such a line ends with a question (`asks.rs`) | Needs you, with `reply`: the next prompt answers it. If the session closes by itself, it goes on waiting; if the person closes it (`prompt_input_exit`), it counts as finished |
| StopFailure of an agent | Like SubagentStop: Claude hears of it and goes on |
| StopFailure | Needs you, with `error` in the words of Claude Code. The app shows it as `Failed` (see `Session::failure`) until the next prompt. `claude --print` ends right after it; such a session stays and can be resumed |
| Stop | Finished, or Working while `background_tasks` still lists running agents or a workflow. Working with `waits` ("Waiting") while a command runs there that Claude waits for (`waiting.rs`): a server or a monitor is no reason, unless Claude says so. The reminder `idle_prompt` does not end that |
| Interrupt | Idle |
| SubagentStart | Unchanged; the agent joins the team. A session whose agents still work counts as Working |
| SubagentStop | Unchanged; the agent leaves, and that subagent's questions are over |
| SessionEnd | Gone: a ghost. If its work was finished, it stays at the table as Finished until the person sends it to the sofa. After /clear and /resume it is removed at once, because another session continues |
| Notification `idle_prompt` | Finished, if it still counted as working: its end was missed |

`Session::status_at` adds what only time can tell: Working becomes Quiet after 15 minutes (12 hours for whoever waits for a command), Finished becomes Idle after 30 on
the sofa, and missing heartbeats make a session Gone, unless it has finished and nobody has seen that yet.

Several agents and tools work at the same time, so a session keeps a list of open questions (`question.rs`, by `agent` and
`call`). What one agent does never hides that another waits. The app and the watcher use the same rules.
Hooks do not say when a permission is given, so "Needs you" stays until that tool has finished.
An answer on the card of the classroom in T3 Code ends it at once (`SessionStore::answered_there`).

## Agents

`Session::agents` lists the subagents (`sub_agent.rs`, the same rules in the app and the watcher). Any report with an `agent`
that was not known adds it, so a lost start does no harm. Several agents report at the same moment, so each has its own
order: a report that is late for the session can still be news about its agent. Agents that ended are remembered for
2 minutes, so that a late report does not bring them back. An interruption or the end of the session ends them all, and one
that was silent for 30 minutes is dropped. At the end of a turn, `SessionReport::running` names the agents that really go on, and
all others are done, and their questions are over. That repairs whatever was lost.
While a session only waits for its agents, its activity says for how many still (`Session::count_agents`).

`Session::aides` holds what each agent does, as a small session with the agent's id: its title is the real name, its folder the type. Reports bring it in `own`.
At most 50 are kept. They stand beside the sessions, for the page in `RoomState::aides` and in the file in `SavedSessions::aides`. The page reads sessions only from
JSON objects (`json::objects`), which saves about 11 KB. The steps of agents never change what the card of their Claude says that it does.

`crew.rs` of the reporter adds to each hook of an agent what its own files say (`subagents/agent-<id>.meta.json` and `.jsonl`): real name, task, words, steps and DoD.
The files come after SubagentStart, so that async hook waits up to 5 s and sends a second report. `hook --tip` also runs at SubagentStart and gives `ASK_AGENT`
(about 160 tokens). For other computers, `Reader::look_at_aide` reads the agent's own chat in T3 Code.

## The watcher

A session that is killed runs no hook. So the first hook starts `claude-reporter watch`, one small background process
per computer. Hooks leave each session's latest state in `~/.claude-classroom/sessions`. The watcher (`watcher.rs`):

- checks every 5 seconds whether the Claude Code process still exists, and says goodbye for it if not;
- sends a heartbeat every 20 seconds, which repeats the latest state with `happenedAt`. If the app missed the original,
  because it was off, this repairs it, and an app that starts later sees every open session;
- notes when a hook could not deliver its report (`missed`). The next heartbeat then counts as news and corrects
  the app, instead of only repeating what is known;
- tells the app when a thread of T3 Code is settled, archived, brought back or gets another title (`t3_threads.rs`, see below);
- ends by itself when no session is left, none can be started again and no thread is followed, and hands over to the new version when the program was updated;
- treats every config folder by itself: one app that is off, or one damaged file, must not stop heartbeats for the others.
  A report that an app refuses concerns only its own session.

Hooks that run at the same moment take turns on a session's file with a lock file, or they would lose each other's
news. When Claude Code waits for the hook, it waits for its turn for at most a second.

A hook opens as few files as it can: on Windows, that is most of its cost. The file of a session also keeps what its hooks have `learnt`: the
account, with the date of the file it came from, and what was added up in the transcript up to some place. The next hook reads only what was
written since. With the plugin, a report says in its address which folder has the session (`/report?folder=`). The helper answers 202 if it
watches that one and stays, and then the hook need not look for a watcher. Any other answer is 204.

Its files are kept per computer (and per container on Linux), because a home folder can be shared.

If heartbeats stop for 2 minutes, that computer is off or asleep: its sessions become ghosts too, and return as they
were with the next heartbeat, even after their ghost disappeared. The status line would be a simpler heartbeat, but Claude
Code does not run it while a permission question is open, and it belongs to the user.

Ghosts leave after the time in the settings, with their ×, or when the app closes. `SessionStore` allows for its own computer having
slept, by checking when it was last looked at.

## Finished tasks

`Session::completed_at` is when a session last finished and has not started on something new. When such a session leaves the
table, for any reason, `SessionStore` keeps it in a separate list (at most 20, for 7 days, saved in `sessions.json`).
`SessionStore::look` splits everything between the tables and the sofa: a finished task goes to the sofa
once the person has sent it there (`Session::dismissed`, set by `SessionStore::dismiss`), and a new task resets that. Files from
before that existed have no `dismissals`: who had finished then counts as seen. `kept` are the seats that stay empty for those who can still come back: their session is open,
and it finished today.

Sending a session to the sofa also settles its thread in T3 Code (`thread.settle`): the helper does it for this computer, and for the app the watcher
of a computer with `--allow-prompts`. T3 Code refuses while a run is active or a request waits. The character lies on the sofa all the same, and the
person is told to settle the chat there. The first time, `SOFA_LESSON` explains it (`KnowsSofa` in the app, the file `knows-sofa` of the helper).

`Session::hidden` takes a session out of the room, but not out of the lists: it is set while its thread of T3 Code is settled or archived.
With `sent_off`, set by `dismiss`, it rests on the sofa although it is settled. Un-settling clears both and `dismissed`, so it is back at its table.
Archiving takes it off the sofa.
Names that the person gave are kept by session id in `names`, apart from the sessions, so they outlive them (at most 40 letters).
Without one, `Session::name` takes the title of the thread, or else the project.

## Mission and .md files

`Session::goal` is the first prompt. `mission.rs` picks the two words from it, on the app's computer and without a model.

`Session::docs` (`read_doc.rs`) are the .md files that were read, at most 50, latest first, each with the agent that read it. A
hook reports each file as it is read. `local_files.rs` takes the earlier ones from the transcript. Only paths travel.

A transcript above 5 MB is only read when a turn starts or ends, and then after the status was sent: its tokens, model, start and files follow in a
second report without a status, with the same `sentAt` and rank, so whatever overtakes the first one overtakes the second one too.
`local_doc.rs` opens a file only if the session runs on the app's own computer, and only a full local path to an .md file.
`markdown.rs` (`core`) splits it into headings, lists, code and quotes for the card, and `paragraphs` in `room.js` does the same for the page. In the app,
bold words within a line are plain.

## How it goes

With "Advanced monitoring" on, the card says in a few words how it goes, what to do about it, and which steps come. Rules make this, not a
model: no tokens, and nothing leaves the network. Only the tip comes from Claude itself.

- `trouble.rs`: the reporter looks for well-known words in the output of a step and sends only what kind of trouble it was (`trouble`), with the
  name of a missing program or package, and how many tests or errors were left (`left`). The output itself never travels.
- `insight.rs`: `Trail` counts the steps of the session itself since its latest prompt, not those of its agents. `Session::insight` makes a mood,
  a few words, one short line and the latest 8 steps as marks. Trouble is over when the same step goes well, or after some good ones.
- `checks.rs`: what a step says about tests (`tests`: whether all of them ran, and whether they passed) and whether it surely changed no file (`looks`).
  The reporter works both out from the command, which stays there. In `core`, `Checks` in the `Trail` follows them for two of the boosts: when the tests
  passed with all changes in, and how long the runs of all tests took. T3 Code of another computer gives real times but no output, so there
  "npm test | tail" counts as unknown (`result_of` in `remote.rs`). A failed command has only its exit code or a mark there (`outputIndicatesFailure`), so its
  name says what went wrong (`kind_of` in `trouble.rs`).
- `doubt.rs`: from what Claude writes while it works, the reporter takes only whether it guesses, does not know what is wanted, or has no idea any more, with
  the few words that show it (`doubt`). For another computer, `words_of_turn` in `remote.rs` reads these messages. `docs/BOOSTS.md` has all rules.
- `plan.rs`: `Session::steps` are the steps of the to-do list that Claude keeps itself (`todo`: `TodoWrite`, `TaskCreate`, `TaskUpdate`), in at
  most three words, with the reason and the time. Without a list they are the kinds of work it did, and what usually comes next is a `Guess`.
  Claude Code switches its to-do list off in sessions that a program starts, as T3 Code does, and for models after Claude 4.7 (`has_list`, seen
  in version 2.1.358). There `ASK_FOR_STEPS` asks for the steps in one line of text: "STEPS: Read code (why) > Fix bug (why)", and later "STEP: Fix bug" (`Todo::told`, `Todo::now`). They count for one task only.
  Reports overtake each other, so the times of the reporter decide. The watcher keeps the list for an app that missed its beginning, or a part while it was closed
  (`Plan::catch_up`). A list of the tool takes the place of a told one, and never the other way round within a task. `core/tests/all/steps_in_sync.rs` plays random tasks and compares the card after each event.
- The steps go on while it works, also if Claude forgets its "STEP:" line: `Plan::move_on` compares the kind of each action with the words of the steps. It
  skips at most one step, and only after the present one had a success. Such a step is `guessed`: a later "STEP:" line may go back to it.
- `Todo::found`: what came out of a step, Claude's line "FOUND: ..." (`ASK_FOR_FINDS`, about 70 tokens with each prompt, also where Claude has a to-do list). It belongs to the step that
  went on before the same message, and stands under it once it is done. A "STEP:" that is not on the list becomes the present step. A new list takes over what was done
  only within the same prompt, or if all its words are the same. With every connection, the page tells the helper again whose card is open.
- A message of the person in the middle of the work changes neither task nor steps (`Session::update`, `is_between`): it helps the work along. It counts as one only if that is sure (`SessionReport::steers`):
  the transcript shows that the turn goes on (`Transcript::is_in_turn`), or T3 Code calls it `steer`. Any other message is a new task. Claude names the task anew
  and writes a new "STEPS:" line if the work has changed. A list from before the last message is old (`has_old_plan`), so the side chat may replace it.
- `plugin/repeats.rs`: the hook of each step brings along what Claude wrote last, also if that is not new. Only the first time counts, or old words would undo what came after them.
- `job.rs`: the commands in the background (`jobs`: the whole list, `job`: one more, `job_done`). A step whose command still runs is `Background`, not done.
  For another computer they come from `pendingBackgroundTasks`: in the list of chats once the turn is over, and in `providerThreads` of the chat while
  it works. T3 Code 0.0.45 only says "monitoring", without the command.
- `tip`: what Claude says that it needs from the person. The hook `hook --tip` gives it `ASK_FOR_TIP` with each prompt: about 300 tokens, and
  about 80 more with the steps and 30 with the name of the task. Only while "Advanced monitoring" is on in the app or in
  T3 Code: the app answers a report with 202 instead of 204 while it is off, and the reporter remembers that for each app in a file `no-tips-*`. It may
  answer "nothing, I'm good", or not at all. `sort_out` takes these lines out of its message. We never make one up. Not for scripts
  (`claude -p`, also those that a session in T3 Code starts: `works_for_another`), not with `--no-text`. The marks only count in capitals, and
  never in a quote (`>`) or a block of code: that is somebody else's text.
- "Expecting input: Yes" or "No" at the end of a turn, also asked for in `ASK_FOR_TIP`: Claude says itself whether it waits for an answer (`Words::question`), and that counts more
  than the rules in `asks.rs`. These still read the message if the line is missing: another computer, monitoring switched off, or Claude forgot it. They also
  read it after a "No" beside a `BLOCKED` line. T3 Code itself shows the line in its chat; we take it out, also half written.
- `answers`: two answers to that question, its line "ANSWERS: A | B" (`two_answers`), each at most 60 characters. They go with the question. Whoever clicks one sends it like a typed
  answer, and it never becomes the name of a new task (`is_offered` in `session.rs`).
- `blocker`: what holds Claude up, its line "BLOCKED: ...". It goes with its next message without one, and at the end of the turn. The card says "Blocked by".
- `plugin/itself.rs`: each Claude in T3 Code is asked itself (`ASK_ITSELF`, with its last answer), in a side chat (`remote::ask_itself`: `thread.fork`,
  `thread.runtime-mode.set` to "approval-required", the question, `thread.delete`). T3 Code tells a side chat what the main thread has done since, so also a turn that still
  runs is known. It answers in the same lines (TASK, STEPS, STEP, DOING, STATE, BLOCKED, TIP), read by `sort_out`. When: advanced monitoring is on, a page is open, it works, 1 step (one that still runs counts too)
  after 15 seconds, then every minute with 2 new steps. A question holds up those to others for 10 seconds at most, and an answer may take 50. The one whose card is open (`RoomAct::Viewed`) waits for nobody else: every 20 seconds with 1 new step, 10 seconds after new words, and each minute, but less and less often (up to 8 minutes) while nothing new is there.
  After a failure, that chat has 2 minutes of rest. An answer never replaces what Claude itself has written meanwhile. Who only waits for others is not asked. Our hooks do nothing in
  such a side chat (`OWN_QUESTION`), or it would sit at a table. One that a closed helper left behind is deleted after 10 minutes (`tidy_up`). T3 Code before 0.1.0 has no side chats. What it does, with files and commands, still comes from T3 Code.
- `standing` (`core/src/standing.rs`): its lines DOING and STATE (working, testing, waiting, guessing, stuck). The card shows them for 2 minutes or 4 steps at most;
  "Testing" and "Waiting" only until the next step. "Stuck" and "Guessing"
  also count for how it goes, and light up the boosts that fit. What the tool does right now stands below, from the hooks.
- `plugin/sync.rs`: a hook can get lost, and then a status would stay wrong. While somebody looks, the room compares its Claudes with the list of T3 Code every 5
  seconds. If both say the same two different things for 8 seconds, and nothing new came, T3 Code is right. A question that waits is left to `answers.rs`.
- `task_name`: a short name for the task from Claude itself: its line "TASK: ..." (`ASK_FOR_NAME`), or else the first of its own sentences that says what it
  will do (`core/src/task_name.rs`), which costs no tokens and is all there is for a computer that T3 Code tells about. Without one, the card has the prompt.
- **Auto mode** beside Allow and Deny (`asked.rs` `auto`): T3 Code changes the mode only between two turns, so the turn is stopped, `runtimeMode` set to `auto`,
  and `GO_ON` sent, also if the switch was refused. The request itself is not allowed: Claude tries the step again, and Claude Code decides.
  Checked with a real 0.0.45 and 0.1.18. A model without Auto (Haiku 4.5) asks as before.
- `about`: what Claude wrote around the question that it ended its turn with (`asks::around`), at most 1,200 characters. For what waits in T3 Code,
  `GET /asks` has the same as `before`: Claude's last message in this turn. The card shows it above the question. Without either, it shows the present step.
- `tip_answered`: the page tells the helper with `RoomAct::Heard` that its answer has arrived, until Claude says another tip or gets a prompt.
  `Session::tip_now` gives the tip for the card: "Nothing, I'm good" only while it works, and nothing holds it up.
- `plugin/answers.rs`: whether the person has answered in T3 Code itself, as Claude Code only tells when the tool has finished. While a Claude of this
  computer waits, the helper reads its chat in T3 Code, each second at first and at most every 10 seconds later. A question is over only if it was seen
  there and is gone. No model is asked. For other computers, their events tell the same.
- `RoomAct::Say`: the person's answer to a tip. The helper gives it to T3 Code as its own windows do (`message.dispatch`, `deliveryIntent: auto`):
  who works gets it at once. Only for a session with a thread on this computer, and at most 2000 characters. The steps stay, because the work goes on.
  Each answer has a mark of the page (`id`), from which `plugin_t3::say` makes the id of the command. T3 Code does each id once, so whoever sends
  an answer again after a silence does not write it twice.
- `RoomAct::Ask`: a question by the way. `plugin_t3::ask` forks the thread into a side chat, `classroom-btw-…` (`thread.fork`, `sideChat`), and asks there, so
  the work goes on. The side chat has no character of its own: `SessionStore::look` puts the latest question and its answer on the card of its parent (`Aside`).
  With `--no-text`, the answer stays in the side chat.
- `said`: what Claude itself has just written, from the end of the transcript (`last_words`), or its last message. Not with `--no-text`.
- `pull`: a step opened a pull request (`gh pr create`, an MCP tool), pushed, or merged it, or the last message says so with its address. T3 Code on another
  computer does not tell what a command wrote, so there the address comes from that message (`core/src/pull_request.rs`).
- `proof`: at the end of a turn, the sentences of the whole last message that say what is done, what is left, and how it was checked (`core/src/proof.rs`).
  Claude Code writes the words in front of a step a moment after the hook starts, so the hook looks again every 50 ms, until they are there, or
  their call (`tool_use_id`), which always comes after them, or 0.6 seconds are over. It only opens the transcript again if that has grown.
- `productive.rs`: who comes next while advanced monitoring is on. `Productive::next` is the session that needs the person most, and `Session::advice` what they can do. It goes
  there once at the start (`go`) and after each "Next step" (`step`), never by itself. `next_step` says how that button is. It is green when the one in view needs
  nothing more, or got a message, or its pull request was looked at (`reviewed`), or nobody is in view, and somebody else waits.
  Whoever has just finished keeps it gray until the person closes the card, writes to it or sends it to the sofa.
  Otherwise it is gray and off.
- `boost.rs`: messages that make a Claude work better, from Anthropic's guides and from papers (docs/BOOSTS.md). `Session::boosts` chooses the first one
  from the reported steps, and lists the others that make sense. The `Trail` remembers which it got (`got`), so none is offered again at once. Whoever needs nothing but has a first one comes last in "Next step", and only once.
  `Boosts::chosen` is what the person has picked, and `Boosts::text` joins it to one message, which `is_boost` knows again.
  A click sends it on the way of an answer to a tip. Without such a way, the card copies it. Nothing is sent by itself.
- In the picture, `spotlight.rs` draws the light on the one in view and the darker room around it, and tells the figures when to wave:
  once when the light comes, and every 11 seconds only while they need the person or were stopped by an error.
  `teacher.rs` draws the teacher with the advice, always at the top left. `SceneView::set_has_teacher` keeps that strip free of the room.
  Meanwhile notes and problems stand at the bottom left instead of under the title, so that nothing covers it or moves it.
  `lesson.rs` is the teacher in the middle of the window, who explains something once, for 15 seconds or until a click.

To teach it a new kind of trouble, add a line to `KINDS` and an example to `core/tests/all/insight.rs`.
`reporter/src/teacher_cases.txt` has made-up work, with something wrong or only looking like it, as real hooks tell it. Its test plays all of it and fails for each miss
and each false alarm. Add a case there with each change of these rules.

## Actions

`action_name.rs` makes the text for the current action. For shell commands it takes program names only, never arguments, because those
can hold secrets. A first word in quotes is data too, unless it is a path. The end of a tool call repeats the name with
`actionDone`, so a fast command is seen even if its first report is lost. The label keeps it on screen for 4 seconds.

A command that runs tests keeps the word that says so ("npm test:unit", "gradlew test"), and is found behind `timeout` and after other commands.
`core/src/testing.rs` knows these words. After each report the helper works out `testingUntil`, and the page only compares it with the clock
(`Session::is_testing`), so the lists of words are not in the page. The step of its own list that Claude is at counts too.

## Accounts

`local_files.rs` reads `oauthAccount` from Claude Code's `.claude.json`. The table's identity is account id
plus organization id, so one person in two organizations gets two tables. Without a signed-in account, sessions
are grouped as "API key" per computer. A label changes the name on the table, not the grouping.
Above the table stands only what is before the @ (`AccountTable::title`), "sam · gmail" if two tables would look the same, and nothing if there is only one.

## Protocol

`POST /report` on port 47800, with a binary body: nonce (12 bytes), tag (16 bytes), ciphertext. The cipher is AES-256-GCM
with the pairing key, and `claude-classroom/1` as associated data. Inside is a `SessionReport` as camelCase JSON.

| Answer | Meaning |
| --- | --- |
| 204 | Accepted. Also for old reports that were ignored, and for connection tests (empty `sessionId`) |
| 400 | Encrypted with the right key, but without a session or with an unknown status. Also for broken HTTP |
| 401 | Wrong key, or not a report |
| 409 | `sentAt` differs more than 10 minutes from the hub's clock |
| 413 | Larger than 64 KB. The reporter leaves out its lists before it comes to that |
| 503 | Too much to do right now |

`hub_server.rs` is a small HTTP server of its own, with one thread per connection. The network is not trusted, so everything has a
limit: how many connections and waiting questions there are, how long a request may take, and how large each part of it is.

Reports carry `sentAt`. The hub ignores one that is older than the last it applied, and remembers when a session
ended so that a late report cannot bring it back. A step back of more than a minute means that the clock was corrected.
Start times are too coarse for hooks that start together, so within 50 ms the higher `rank` wins. The clock check limits replays to 10 minutes.
The hub cleans and shortens all text, because it is shown on screen.

Encryption protects against others on the network. Anyone who has the pairing key can send reports, but the hub has no
way to act on a computer by itself. There are two exceptions, each only where the person allowed it at the installation:
answers to permission questions, and new prompts with what goes the same way (settling a chat, a question by the way).

### Finding the app

The install command holds the name of the app's PC, not its address, which a router can change. `hub_link.rs` asks the local
network for `NAME.local` (`local_name.rs`, which Windows 10 and 11 answer) and tries the address that worked last, both at once. It never asks
a name server, the install command brings the first address along (`--address`), and `near.rs` refuses every address outside the local network: the program is airgapped. The first
that connects wins and is remembered in `address-*`. Where somebody else answers, or nobody, the name goes first the next time,
and the old address is only tried a moment later.

### Answers

Only a computer installed with `--allow-answers` has a second, synchronous `PermissionRequest` hook: `claude-reporter ask`. Claude
Code shows its own dialog at the same time, and the first answer wins.

- `ask` sends an `Ask` (`permission.rs`) to `POST /ask`, sealed like a report. The hub (`AskDesk`) holds the request for up to 20
  seconds: 200 is a sealed `Answer`, 204 means ask again, 410 that the question was settled elsewhere.
- Claude Code does not stop this process when the person answers in the terminal. So it ends on 410, when Claude Code itself is
  gone, or when the hook's time is up. It prints a decision only for an answer from the app. On any error it prints
  nothing, and the terminal decides.
- Reports, asks and answers are sealed with different associated data, so none can pass for another. An answer names the random id
  of its question, so an old one is useless.
- The whole input is shown, with hidden and direction-changing characters made visible (`hidden.rs`). What is too long to show
  can only be answered in the terminal.
- Both hooks for one question run at once, so the question itself also sets "Needs you" (`SessionStore::asked`).
- It leaves at once in scripts (`claude -p`), where nobody sees a question.

### New prompts

Only a computer installed with `--allow-prompts` takes prompts. Its hooks then remember each session in `known/` beside the watcher's
files: config folder, folder, T3 Code thread, process. The watcher (`restart.rs`) asks each app with `POST /prompt`:

- It sends a `Ready` (`prompt.rs`), sealed like a report, with a new random id and the sessions it knows. The hub (`PromptDesk`)
  holds the request for up to 5 seconds and answers 204 (nothing, ask again) or 200 with a sealed `Prompt`.
- The prompt repeats the id of the `Ready`. An answer to another id is ignored, so a recorded one starts nothing. The hub refuses a
  `Ready` that it has seen before.
- The hub hands each prompt out once. If the outcome never comes, the card says so after a minute, and nothing is sent again.
- The next `Ready` tells the outcome.
- `settle` (the sofa) and `aside` (a question by the way) come the same way, with an empty `text`, so that an older reporter starts nothing.

Sessions of T3 Code go on with its own command, `<T3 home>/bin/t3 thread send <thread> -`. Others go on with
`claude --resume <id> --print` in their folder, unless their process still lives: two would write into one conversation. The prompt
goes through standard input in both cases. `CLAUDE_CLASSROOM_PROMPT` tells `ask` that somebody in the app can answer, although
the session has no terminal.

The watcher stays as long as there are sessions to start again (7 days). The app starts it as well, for its own computer.

## Drawing

Everything is code, with no image files.

- `iso.rs`: `P3` is a point in the room (X along the table, Y towards the viewer, Z up). `Camera` knows how far the room
  is turned, puts points on screen, and tells what faces the viewer and what is nearer. `Sprite` is a small 3D model. It is
  turned into flat shapes once per angle, with its parts sorted from far to near. `bias` corrects that order where parts
  wrap around each other.
- `figure.rs`: everyone who sits at a table, and the list of themes. It has the arms, eyes and movement for each status, and
  chooses looks from a hash of the session, so a session keeps its look.
- `robot.rs`, `smirk.rs`, `goofs.rs`, `ninja.rs`, `pips.rs`, `critters.rs` (Claude): the themes. A Pip and the head of a smirk are round, so
  their outline is flat and only their surface turns.
- `table_shape.rs`: where a table goes on the floor. It is a chain of straight parts (`Wing`), each with its own direction and
  its own two rows. After every two or three columns it turns, alternately towards the viewer and back. How many depends on the
  account only, so a table never changes its shape while people come and go. It also says who gets which part: a team moves
  along until it is past all teams on the other side.
- `account_table.rs`: furniture and seats. Sessions alternate between the two sides.
- `picture.rs`: the flat shapes of a model. Once the view stands still or is only dragged, they are painted into an image and only that is
  copied, which makes a picture of the room about 2.5 times cheaper. While the zoom glides, images are stretched and get
  sharp afterwards. While the room turns, shapes are drawn. All images together stay below one and a half times the size of
  the window (6 to 24 MB), and unused ones go. It is part of `gfx`.
- `draw_order.rs`: which part of which place is drawn first.
- `computer.rs`: the tiny laptop in front of each figure.
- `crew.rs`: a session with agents. Who sits where around the shared screen, and how wide their place is. Neighbours move
  aside and the table grows. At most 8 are drawn; the details card counts them all.
- `shared_screen.rs`: that screen, with everybody's pointer in their own colour, and `DeskKit`, a keyboard with a mouse.
- `merge.rs`: an agent that is done rises, is pulled into its parent along lines of a magnetic field, and a ring spreads.
- `label.rs`: the name and the status, up to three lines. The status is written out, except for whoever has finished: a green tick, never colour alone.
- `bubble.rs`: the words for the current action, which `label.rs` shows, and the popup with the task.
- `alert_bubble.rs`: the big beating bubble around a robot that needs the person.
- `table_state.rs`: what survives an update: who sits where, and the length of the table. Seats never change. The length
  moves smoothly, and `floor_plan.rs` works out all places anew for each picture, so tables never touch (`tests/room.rs`).
- `failure.rs`: the sign, the eyes and the card of a session that an error stopped.
- `typing.rs`: the moves of someone who works, shared by hands, head and computer. One round takes 4 minutes: a slam, then typing with short rests.
- `laboratory.rs`: what stands on the table while somebody tests, the coat, the glasses and the sunglasses (`put_on`). Four acts of 8 seconds by time and seat, so neighbours
  differ. Rack and flask stay, and go further away while it writes. The rest is only there during its act. It is drawn with the hands
  (`Figure::draw_hands`), so a body seen from behind covers it. Everything is in lists of small numbers, because the page has to stay small.
  `Figure::is_testing` and `Seat::is_testing` tell the others.
- `notebook.rs`: the notebook and the pencil of whoever makes a plan, in rounds of 9.5 seconds by time and seat: three lines, then the pencil goes up to the
  head. After two rounds the page is full and a new one comes. `Figure::kit` says how far the computer has made way for this or the laboratory. Claude Code
  tells plan mode as `permission_mode` with its hooks, and T3 Code as `interactionMode` of a chat on another computer: `SessionReport::plan_mode`.
- `ghost.rs`: someone whose session is gone.
- `together.rs`: a high five when `table_state.rs` sees that a session has just finished (with agents: when they are done too),
  and now and then tossing something. No words.
- `pastime.rs`: when somebody makes a call or goes to the whiteboard, and who may: everything follows from a hash of the time and the
  keys of the sessions, so every window shows nearly the same. `has_other_work` is true for whoever tests or plans: a call ends, and from the board
  they walk back before the coat goes on.
  `scene_view/life.rs` starts both. `SceneView::call_now` and `write_now` make one happen for tests and pictures, `set_pastimes` turns both off.
- `phone.rs`: a call, as a `Pose` for each of the two in every picture. `figure.rs` draws it.
- `whiteboard.rs`: the board, a `Place` like a table, and how somebody writes on it. Its side (`beside`) and size are part of the `Layout`
  that `floor_plan.rs` chooses. From behind there is nothing to read. `handwriting.rs`: what is written, and the letters as strokes of a pen.
  It only knows Latin letters: what it cannot write, or what looks like a secret, it leaves out.
- `lounge.rs`: the corner sofa and the beanbags, 9 places. The longest finished lie furthest from the tables. From the 10th
  guest on there is a second, lilac corner with more beanbags (20 places together), until 7 or fewer are left. When all places are
  taken, the oldest fades away and the others move up. A sleeper is the normal upright picture, tipped over. The floor plan puts
  the sofa behind or beside the tables, wherever everything stays largest.
- `drinks.rs`: a mug beside whoever has a young conversation, and one can for the whole table. `TableState::give_can` says whose it is.
- `walk.rs`: the way from a seat to the sofa: stand up, walk, jump. `path_finder.rs` finds a way around the furniture, and
  `stride.rs` is the waddle on tiny legs, and the upright walk of serious mode. A walk that is held has a clock that stands still.
  `Errand`: somebody on the way to the whiteboard or back.
- `scene_view.rs`: arranges tables to be as large as possible, handles the mouse, and says when the next picture is due: 30 per
  second while someone walks, 20 while someone is busy, otherwise 8. `scene_view/walking.rs` has those on the way to the sofa and back,
  `scene_view/mouse.rs` the mouse, and `cast.rs` who plays whom.
- `serious.rs` and `scene_view/quiet.rs`: serious mode, and a room without a sofa (`SceneView::no_sofa`, the file `no-sofa` of the helper). In serious mode: no sofa, no waving, no high fives. Whoever has finished and is missing in the next
  `set_sessions` walks out of the room. `SceneView::serious` can change at any time: the next picture arranges the room anew.

Everyone is modelled looking along +Y, and is turned by the angle of their seat. A table can reach in front of one thing and
behind another, so `Place::parts` gives each straight piece and each row of chairs separately, with the floor it covers. `draw_order.rs`
sorts the parts of all places and those who walk together. Areas on the floor must not overlap, or there is no right order.
Labels at the inside of a corner push each other apart (`account_table.rs`).
`SceneView` turns the floor plan as one solid piece. The view holds still during the turn and then glides until the
whole room fits again.

The room is drawn many times per second, so what does not change is kept: text is laid out once, a `Sprite` remembers its shapes for
eight angles, and furniture and computers stay in `TableState` between updates. What moves is drawn with ellipses, rectangles or
a kept shape that is shifted: a new shape in every picture costs far more. `Camera::surface` gives the transform for drawing on a
screen. What is outside the window is left out (`visible`). In a very small picture, `Sprite::set_coarse` leaves out the fine steps of
rounded corners. It is on in small views and, for speed, while the room turns.

The page has to stay small, and two things of the standard library are surprisingly large: `sort_by` costs 3 KB for each kind of list
(`sorting.rs` instead), and a `clamp` with limits that are not constants brings the code that writes numbers (`between` instead).

When other windows hide the app completely, it draws nothing and looks twice per second whether that is still so
(`window_cover.rs`). When minimised, it draws nothing either, and lets go of its images.
While the person works in another window and the mouse is not on ours, it draws only 8 pictures per second (`ASIDE_FRAME`). News still shows at once.

Whoever is selected comes close (`follow_selected`): the view glides until they are in the middle, and follows them if they walk. When nobody is
selected any more, it goes back to the whole room, but only if it came closer by itself. Dragging or the wheel frees it.

To add a theme: add it to `FigureTheme` with its choices of looks, and write its drawing like `robot.rs`. Its name is what the settings card shows and
what the settings file holds.

### The renderer

- `Canvas` only records what is drawn. `Surface::finish` gives each tile of the screen a number for all that touches it, compares it
  with the last picture, and paints only the tiles that changed, with up to 4 threads. In such a tile, only the rectangle around the
  operations that are not in both pictures is painted. A still picture costs almost nothing.
- What lies in such a tile below everything new is kept as pixels (`Below`), and the next picture goes on from there: a hand that moves in front of a
  table does not need the table painted anew. At most 128 tiles have that, and it goes after 100 pictures without use.
- Shapes, brushes and pens follow the rules of Avalonia: gradients are relative to the bounds, and `a * b` applies `a` first.
- The typeface is Inter (SIL Open Font License), Regular and Bold in one file, with the weights between them worked out. To make
  `fonts/inter.bin` anew, use `fonts/make.py`. Monospaced text and characters that Inter does not have, such as Hebrew, Chinese and
  emoji, come from the system: GDI with Uniscribe on Windows, the DejaVu fonts on Linux.

### The page

`scripts/page.sh` builds `crates/web` and copies it with `plugin/page/` to `dist/page/`, without comments and indentation: at most 1,220,000 bytes.
There is no
wasm-bindgen: the program asks for six things (the module `page` in `room.js`: time, and the browser's fonts), and the script calls the functions of
`exports.rs`. Texts go both ways as JSON.

- `page.rs` has the rules of `main_window.rs`: what a click does, and which card is open. `card.rs` says what is on it, and `room.js` makes HTML of
  that, always as text and never as markup. The script decides nothing.
- `Surface` paints into the memory of the program, in the order of bytes that a canvas wants, and only the changed areas are copied.
- News go to the card as soon as they arrive, at most once in 15 ms, and the picture follows. The helper tells several events together, up to 40 ms late, but never
  those of the Claude whose card is open (`Viewer::pause`). What time alone changes on an open card, such as "Offline", is looked at every second, only with a picture that comes anyway.
- The next picture is due after `SceneView::next_frame`, and comes with the next refresh of the screen. Nothing is drawn while the page is hidden or the helper is gone.
- A browser gives no outlines of letters. `system_browser.rs` has it paint a text in large, and `trace.rs` finds the outline. Inter is our own as always.
- A click on a file asks the helper for its text (`GET /doc`) by its place among the files of the session. If that place changes about then, the
  script asks again, because the answer may have been that of another file.
- A click on a changed file asks the helper for its change (`GET /changes`, `plugin/changes.rs`): what Git knows and is not committed. The page names the file, and the helper only
  compares that with the files of the session. Git starts nothing of the project, and ignored files are never shown. It asks again after each edit.
- When the helper is silent for 2.5 seconds, the room pales and stands still. After 3 minutes `Page::offline` makes whoever worked "Offline", and the room is drawn again, so that nobody
  stays in the middle of a movement. The same for whoever works on a computer that does not answer (`Session::cut_off`, which only the page knows). It never turns people into ghosts by itself: only the helper knows about heartbeats.
- If the program ever fails, the script starts it again with the last news.

The arrow keys send `step` to the page, and `SceneView::neighbour` finds who comes next. `room.js` leaves out presses with Ctrl, Alt, Meta or Shift, and
those in a text field or on the card of the "?".

### Questions about the program

The "?" opens a card of its own (`#guide`, a popover), which is no part of the program's cards: news never make it anew, so nothing that is written there
gets lost. The last answers and the draft are in `sessionStorage`, for when the page loads itself again.
`POST /tip` gives the next tip for "How can I improve?" or 204, and `POST /learn` has a Claude look for new ones and says how many wait. `plugin/day.rs` keeps the
last 24 hours in `day.json`: each prompt with its work, waits and problems, and the last 60 tips. A tip of Claude counts only with the number of a real prompt, and
not if most of its words are in an earlier one. It is asked in the same way as a question, but with the model of `TEACH`.

With "Teacher checks" on (the file `teacher-checks`, off at first), `plugin/watch.rs` keeps a diary of the last 90 steps of each session and its agents, in memory only. It takes the whole
command, path or prompt from `detail` of a report, which the old app never gets and no file keeps, except for the paths of changed files (`Trail::changed`). The helper's
loop calls `Room::look_after`: one look at a time, 3 minutes after the last one (1 if the rules see a problem or it was unsure), only for who works and has 3 new steps (1 if it was unsure). A step that runs for 5 minutes gets a look of its own, and another one after 15. If a
command hangs (`Worry::HANGS`), the button sends with `stop`: T3 Code ends the command first (`deliveryIntent: restart`, or `thread.turn.interrupt` up to 0.0.45, where a
message would wait for the command). The answer is strict
JSON with the number of a step as proof. An unsure answer only counts if the next one is of the same kind. While a warning stands, the same one changes nothing. A finished leader is only checked once its whole T3 Code team has been done for a minute, and while a Claude waits for its own agents, only their steps count as news. At the end (after 3 steps or more), one more look (`DONE`) writes the
definition of done from the prompt and says for each point whether the steps show it: `Session::verdict`, with `verdict.rs` for what follows from it. Its cases are in
`done_cases.txt`. What it finds during the work is `Session::worry`, which `insight` puts before the rules, so the label, "Next step" and the teacher follow. A new
prompt, a sent message or "No need" (then 40 minutes of peace) ends it. After a problem, such as a used-up limit, it rests for 15 minutes and Settings says why.

The same answer can hold a tip (`plugin/tips.rs`, `Session::idea`), if monitoring and suggestions are on, nothing is wrong and Claude asks for nothing. A look comes also 90 s after the last one once
a step of its plan is done. A tip only counts with words copied from the diary, without files, addresses or dangerous words that are not there. It goes after 10 minutes, a new prompt, a worry or a wish,
and stays at least 3 minutes, also if the next look has none, so that nothing changes or goes under the mouse. The question also has what each step found, which files changed and whether tests ran since then, and what failed more than once.

With "Your way" on (the file `way`, off at first), `plugin/way.rs` keeps the rules of the person in `way.json`: at most 100, with at most 20 offers and, in `never`, the last 100 that were forgotten or refused, with their words. `is_like`
compares the words that matter of each new offer with those, and the model that reads a message gets them as `<refused>`. Of older ones, of replaced ones and of dropped lines of a file, only hashes are left, which know the very same words. A rule from a project counts in all of its worktrees. "Look in CLAUDE.md" reads points below headings about rules or decisions, without a model, and only
as offers. `plugin/way_asks.rs` has a diary of its own, so it works without the teacher. `Room::look_after` asks a model (`guide::WAY`) at two moments of a task, and only if a rule counts
there: once it has looked around and has a plan or changes a file, and when it has one step left or is done. The answer only counts with the number of a rule and words copied from the diary, as a question without
dangerous words. It is `Session::nudge`, and the card shows it after everything else that speaks there. A later message of the person is read for a lasting wish, at most 6 in an hour and never one with a secret, and with
a quote of their words it becomes an offer. `RoomAct::Say` sends a question as it does a tip, and `is_hint` keeps the task. Nothing of this is in the state while it is off. A call that fails is tried once more
at that moment. A damaged `way.json` is kept as `way.json.damaged`.

`plugin/agenda.rs` keeps `agenda.md` beside it, with the parts Character, Goals, Now and Ideas. Only lines such as "- Ship it (2026-05-04)" in these parts are the program's. All else is the person's and stays letter by letter
where it is, and only what they wrote in the four parts goes to a model. What they write to any Claude waits in `agenda.json`, at most the last 40 messages for 3 days, with `[hidden]` in the place of what looks like a password (`hide`).
10 minutes after the first one, and 30 after the last time, a model names up to 6 new lines. Each counts only with a quote from its message. Two hours after the last time, if it has got longer, a model puts lines together (`shorter`):
what it does not name stays, and at most half may just go. The file from before is `agenda.before.md`. If the person has changed the file meanwhile, or forgotten a rule, the answer is thrown away. `look` takes out what is like a refused rule, also
from the copy. A hook only ever waits for the lock of `State`, never for that of `Doc`. `told` gives up to 2,000 letters to the questions of `way_asks.rs`, of each part its share. At most 12 times an hour, a model is asked whether a question fits (`LOOKS_PER_HOUR`).

`plugin/missing.rs` uses the same box without a model: once two chats of one computer have missed the same program (`trouble.rs` knows its name), one of those that work says so, once. Windows and its Linux are two
computers. Warnings, wishes and tips of the teacher come first. Whoever an error or a limit stopped gets a ready message to go on there, in `worry()`: after a limit only once the time of its reset has passed.

`POST /ask` sends the question and the last three with their answers. `guide.rs` starts Claude Code for it:

- `--print` with everything through the pipe: our rules, `docs/GUIDE.md` (`include_str!`), what was asked before, and the question. Nothing of it is in the arguments.
- `--tools ""` and `--setting-sources ""`: it can touch nothing, and no hook of ours shows it in the room. A Claude Code that does not know one of
  these two is not used. Options that only save something are left out if it does not know them.
- `--model haiku`, no thinking, no saved session, 90 seconds. It ends when the page hangs up. One question at a time, up to 2,000 letters.
- The config folder is the first of those that are connected in which somebody is signed in. From its `settings.json` only the names of servers and of
  the small model are taken (`own_servers`), never a password: whoever signs in with a key in that file is told that Claude Code is signed out.
- `Desk::ways` is a list of functions that are tried one after the other, so that another way to ask a Claude can be added.

A question is about 5,000 tokens, most of them the guide.

### The helper

`claude-reporter plugin install` makes the reporter bring the room into T3 Code without the app (`crates/reporter/src/plugin/`). Page and helper talk
as `docs/plugin/PLAN.md` says.

- The helper is the watcher with a `SessionStore` and a web server in the same process. While the plugin is installed, `claude-reporter watch` becomes
  the helper, so everything that starts or replaces the watcher works for it too. A lock lets only one run.
- One hook entry serves the app and the plugin. `claude-classroom.json` says with `hub` and `plugin` who gets the reports. A report counts as
  delivered when all of them have it, and otherwise the watcher tells it again.
- It starts at sign-in, because T3 Code opens the page and cannot start a program: an entry in the registry's `Run` key on Windows, a LaunchAgent on
  macOS, `~/.config/autostart` on Linux. On Windows, that starts `claude-classroom-start.exe`: the same program, marked as one without a terminal, so
  no black window flashes. Hooks and `plugin url` start the helper too.
- After 10 minutes without a session or an open page it rests: it only waits for a connection and looks for T3 Code every few seconds. With
  `--no-autostart` it ends instead, and the next hook starts it.
- `plugin uninstall` takes away the program only if the plugin brought it and no other hook uses it, and only files that it knows by name (`removal.rs`).
- The Windows setup goes by the exit codes. `plugin install`: 0 fine, 1 nothing was changed, 2 the helper does not answer yet, 3 not in T3 Code yet.
  `plugin uninstall`: 1 something could not be removed, 3 only the entry in T3 Code is left. Then T3 Code has to be opened, or `--leave-t3` leaves it.
- Installing again takes another port if a different program has the old one. The new address then also replaces the old tab in T3 Code.
- `CLASSROOM_PAGE=<folder of scripts/page.sh> cargo build ...` puts the page into the program. Without it there is a line of text for a page.

## Files on disk

| File | Content |
| --- | --- |
| `%APPDATA%\ClaudeClassroom\settings.json` | Pairing key, port, theme, switches, and whether the teacher has explained the sofa (`KnowsSofa`) |
| `%APPDATA%\ClaudeClassroom\sessions.json` | Last known sessions, so waiting ones survive a restart, the order of the tables, and names (with a copy from the last start, in case of damage) |
| `%APPDATA%\ClaudeClassroom\timeline.json` | The bars of the timeline |
| `%APPDATA%\ClaudeClassroom\notes.json` | Which notes were put away |
| `<Claude config>/claude-classroom.json` | Reporter: address, pairing key, options |
| `~/.claude-classroom/` | Reporter: installed program (`bin/`) and beside it `failures.txt`, `address-*`, and the watcher's `sessions/` |
| `~/.claude-classroom/plugin/` | Helper: `settings.json` (port and keys, only for its owner), `sessions.json` (with a copy from the last start, in case of damage), `theme`, `timeline.json`, `notes.json` (what was put away), `no-notes`, `no-suggestions` and `no-start` (switched off), `monitoring`, `serious` and `changed-files` (switched on) and `knows-sofa` (explained). `t3/` and `t3-room.json` beside it: its place in T3 Code |

On Linux, the app uses `~/.config/ClaudeClassroom`. A `settings.json` that cannot be read is kept as `settings.json.damaged`.

## Evening, drinks and dust

`night.rs` puts one translucent dark layer over the finished room, then the light of each lamp, then bubbles and name plates, so
that text stays readable. At level 0 nothing of this is drawn. `drinks.rs` shows how full a conversation is: the tokens of the last
request in the main conversation, from the transcript, divided by the window size that the hook input gives. `dust.rs` depends on
when a session was last seen at a table, and on when it finished on the sofa.

## T3 Code

T3 Code starts Claude Code with `T3CODE_THREAD_ID` in the environment, and hooks inherit it. The reporter sends it with the id of
the T3 Code installation (`<T3 home>/userdata/environment-id`). The app builds `t3code://threads/<environment>/<thread>` from the two
ids. The button on the card opens it, and so does a click on a note. Where T3 Code is not
registered, nothing opens: its website could show the thread, but the ids would go to the internet. Both ids come from the network, so nothing but this one form of link is
ever opened, with everything in the ids percent-encoded.

Before a prompt that nobody typed (scheduled tasks, other agents, `t3 thread start`), T3 Code puts a line `[T3 Code: …]`, and it wakes a
parent with long texts about its agents. `plain_task.rs` (`core`) turns all of them into a few words. The app does it as well, for older reporters.

### Answering on the card

`plugin/asked.rs`. While a card shows somebody who needs the person, the page asks for `GET /asks`, and the helper reads the open requests of that
chat from T3 Code. The answer goes back as `RoomAct::Respond` and becomes `runtime-request.respond`, with the same key and scope as all other
commands.

A plan is such a request too, `What::Plan`, though T3 Code has it as an item of the chat (`proposed_plan`). A yes does what "Implement" does there:
`thread.interaction-mode.set` and one message with `sourcePlanRef` (`plugin_t3::build`). What Claude may do without asking does not change.

`plugin/chat.rs`: the small chat beside the card asks for `GET /chat?key=` while it is open, after news of its card (1.5 seconds apart at least) and every
8 seconds. The helper makes the short version of each message, without a model.

- Only the oldest request is shown. The helper remembers what it has shown, and takes an answer for just that id. Before the second click after a
  restart of the helper, the card is read again.
- Only `accept` (this once) and `decline`. T3 Code also has decisions for the whole session: they are never sent.
- **The whole of it.** T3 Code's own words for a request are short. For a chat of this computer, the full input of the tool comes from Claude Code's
  transcript (`local_files::tool_input`), up to 2 seconds later. For another computer it comes from T3 Code (`orchestration.getTurnItem`), which knows commands and most
  other tools, but not the new text of a file or the address of a web page until the tool has run. What is not whole gets no buttons, and the helper
  refuses an answer to it, too.
- The id of the command comes from the request and the answer. T3 Code does each id once, so a click after a silence cannot count twice. If T3 Code
  refuses, the chat is read again: a request that is gone was answered elsewhere.

### Claudes on other computers

`plugin/remote.rs` reads T3 Code on computers that the person connected, over the same HTTP and WebSocket as `t3_api.rs` uses here.

- **Connecting.** `RoomAct::Link` has a pairing link, a code, or an address and a code. `exchange` trades the code for a key that may only read chats
  and give commands (`orchestration:read`, `orchestration:operate`), good for 30 days. It is kept in `plugin/computers.json`, only for the person's own
  account, and never reaches the page. Every address has to pass `near.rs`.
  Closed networks also use other addresses and names that only their name server knows. Those are refused once, with the reason, and the next click on
  Connect for the same place confirms them (`Remote::is_sure`, `Link::is_confirmed`). Only then is a name server asked, and only for that name.
- **By name.** `RoomAct::Link` with a name or address (`name_in`): `ssh -G` says where it leads, `near.rs` checks that, and then `ssh.rs` runs a short script
  there over the person's own ssh. It asks the program of the server that runs (`server-runtime.json`, `/proc`) for a pairing code, never another version,
  and installs nothing. The code only goes to the server with the same environment id, at that address or through T3 Code's tunnel. Without a key, the page
  asks for user and password. ssh gets the password from this program (`SSH_ASKPASS`, `answer_ssh` in `main`). `Link::ssh` renews the key when it has
  5 days left (`Remote::renew`), but never one that was taken away. `look_for_offers` shows computers that T3 Code holds a tunnel to.
  `scripts/ssh-check.py` tries all of it with a real sshd and real versions of T3 Code.
- **Finding it again.** With SSH, T3 Code reaches a computer through a port on 127.0.0.1 that is another one after each start. `process::ports_of` lists the
  ports of `ssh` and `wslrelay`. If nobody is there, all other ports of this computer are asked too, at most once a minute. Before the key goes anywhere, that place has to give the right environment id without it.
- **Reading.** One thread per computer (`Reader`) reads the list of chats once and then listens: `orchestration.subscribeShell` is what T3 Code's own
  windows use, and the reading key is enough for it. `take_in` keeps the list up to date, and one whole chat is read only when its entry changed, or every
  5 seconds while it works, or 2 while its card is open (T3 Code answers 304 if nothing is new). Without news (another version, or they end within 10 seconds) it asks for the list every 1 to 5 seconds, and tries the news again after
  a minute. After each look it rests for as long as the look took. Answers come packed (`gunzip.rs`), about fifteen times smaller.
  Each step of a chat becomes the event that Claude Code gives to a hook, and goes through `hook_translator`. So all rules about sessions are
  the same. A session is `t3-` and a hash, and its account is the environment. Its clock can be wrong: each answer has its date, which is compared with ours.
- **A bad line.** No answer may be silent for more than 5 seconds or last longer than 30, and one that is cut short counts as a broken line. After 3 quiet seconds
  it asks whether T3 Code is still there. A chat that fails twice in a row is left alone for a minute, so the others go on.
- **Differences.** There are no hooks there, so no text of files and no tokens so far (T3 Code gives only snapshots). A computer that does
  not answer makes no ghosts: whoever sat there stays as last seen.
- **Writing** (`say`, `ask`, `settle`) goes to the T3 Code of that computer: `Room::far`. If the line breaks, `Room::insist` sends it once more with the same
  id, which T3 Code takes only once.
- **The "?"** can be answered there, too (`Remote::answer`): a chat `classroom-guide-…` with a small model that may do nothing, deleted right afterwards.

### Agents and settled threads

T3 Code's own agents (`delegate_task`) are Claude sessions of their own, each in a child thread. Hooks do not say so. It stands only in
T3 Code's database, `<T3 home>/userdata/statev2.sqlite`, table `orchestration_v2_projection_threads`: `lineage.parentThreadId` in `payload_json`,
`archived_at`, `deleted_at` and `settledOverride`. `sqlite.rs` reads single rows of it, with the write-ahead log and without ever writing or locking. It
is our own because the Linux reporter is static and SQLite itself would be larger than the whole reporter. What it does not understand counts as unknown.

- A hook looks up title and parent when a session starts or gets a prompt (`t3Title`, `t3Parent`). `SessionStore::look` puts such a session
  beside its parent (`Look::helpers`) while it works.
- Hooks remember the thread of each session in `threads/` beside the watcher's files. The watcher looks every 5 seconds whether the database has
  changed, and reports `hidden`.
- T3 Code closes Claude when its thread is settled, and ends all that this Claude has started: by a mark in the environment, or on Windows with
  its job. So the goodbye already says `hidden`, the watcher does not inherit the mark, and the app wakes the watcher of its own computer once a minute.
- The Classroom's own thread is never away for long: `Keeper::guard` (`plugin/t3/README.md`) looks every second and brings it back, or makes a new one if it was deleted. The order of
  the pinned threads comes from the index `…_active_shell_idx`, which is much smaller than the table (`Database::entries`).
- `testdata/threads.sqlite` and `pins.sqlite` were written by the real SQLite.
  `T3_DATABASE=… T3_KEYS=… cargo test -p claude-reporter reads_a_real -- --ignored --nocapture`
  shows what is read from any other one.

In T3 Code, a permission question appears in both places. Claude Code starts the `PermissionRequest` hook and calls `canUseTool` at
the same time, so `ask` never delays T3 Code's own question. The first answer counts: if it comes from the app, Claude Code aborts
T3 Code's question; if it comes from T3 Code, the app withdraws its question and `ask` ends without printing anything.

## Updating the reporter

The Windows setup runs `claude-reporter update`: if this computer is connected, the copy in `~/.claude-classroom/bin` that the
hooks use gets the new version. On other computers, `install` does that. Both replace the program and start `claude-reporter
watch --after-update`, which waits up to 15 seconds for the old watcher to end. A watcher hands over by itself when its program
file changes.
