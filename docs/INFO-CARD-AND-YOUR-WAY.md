# The info card and "Your way": everything that was done

Work of 31 December 2026 to 2 January 2027, on the branch `your-way`. It starts from `unseen-messages` (`04f36d5`). This file is the full record: what was
built, why, how it works, what was taken out again, what is known to be broken and what nobody has checked yet.

- For how to use it: [GUIDE.md](GUIDE.md). For the design of the whole program: [ARCHITECTURE.md](ARCHITECTURE.md). For rules and decisions: [CLAUDE.md](../CLAUDE.md).
- Tests that prove the open bugs: [agenda-bugs/](agenda-bugs/).

## 1. Where it stands

| Part | State |
|---|---|
| The info card: edits, results, changed files, offline, state, steps, speed | Done and reviewed |
| The Teacher and the boosts: fewer misses, fewer false alarms | Done and reviewed |
| "Your way": rules, questions, offers | Done and reviewed. **No real model has worded a question yet** |
| "Nothing like a forgotten rule comes back" | Done, tested, not reviewed by anybody else |
| `agenda.md`, the internal agenda | Works in the simple case. **48 known bugs are open, 16 of them to fix first**: see section 7. Do not rely on it before they are fixed |

"Your way" and the agenda share one switch in Settings, which is off at first. While it is off, no model is asked and nothing is collected.

### Before a merge

1. `cargo test --workspace` and `cargo clippy --workspace --all-targets`. Here, the real crates could not be downloaded: all tests ran with stand-ins that were written by hand.
2. `scripts/page.sh`. The page may have 1,220,000 bytes (1,210,000 before). "Your way" adds about 5,700 bytes of script and style, and the growth of the WebAssembly part could not be measured.
3. `cargo test -p claude-reporter how_well_it_asks -- --ignored --nocapture` with a real model (50 cases, costs tokens). If more than 3 of 10 questions are ones that you would not ask, leave the switch off.
4. `cargo test -p claude-reporter how_the_agenda_reads -- --ignored --nocapture` with a real model (12 messages, costs tokens).
5. Fix at least the bugs of section 7 that are marked **first**, or keep the switch off.
6. Try it in real T3 Code: section 8 says what.

## 2. The info card

### Edits before you allow them
A permission card for Edit, MultiEdit or Write shows each old line with `-` and each new one with `+`, in order and whole. Colour alone said it before. Nothing is ever hidden on such a card.

### What came of finished work
- A click on the sofa lists the finished tasks by day ("Today", "Yesterday", a date). Under each stands what came of it: Claude's own last words, or what its last step found. If the Teacher found something missing: "Not done: ...".
- The card is called "Finished", not "Settled", because it also has those of today who still sit at their table. "Copy for today" takes it as text.
- What Claude wrote on the way is never shown as a result. It can be a plan.

### Changed files
- A switch in Settings, **off at first**. Then **More** has a button of its own. The list never opens by itself. All of that is the wish of the user: "our goal is clean and readability".
- Each file has a sign with its kind, its folder and the number of edits. A click shows what is not committed yet in it, with `-` and `+`.
- `crates/reporter/src/plugin/changes.rs`, `GET /changes`. Git is asked at that moment and nothing is kept. External diff programs, filters, text conversion and fetching are switched off, so a click starts nothing of the project. Ignored files are not shown.

### How new it is
- "Last news 2m ago" on a card that can be old.
- **Offline** after 3 minutes without a connection (`OFFLINE_AFTER`). The character sits still, and is not stuck in the middle of a movement. A long step on a computer that answers is still "Working".

### What was built and taken out again
| What | Why it went |
|---|---|
| "Deny" with a line for the reason | "I can just send the reason why not" |
| "First asked" on the card | It repeats the chat |
| The agenda on the page, with "Forget" for each line | "Keep only the internal md" |

## 3. The check of the card

Five agents checked it from five sides, and a sixth reviewed their fixes. They wrote the made-up stories and judged them themselves, so real work will score lower.

| Question | Before | After |
|---|---|---|
| Two events close together, until the step is on the card | 42.7 ms | 22.3 ms |
| A step on another computer that T3 Code does not announce | 4,281 ms | 1,172 ms |
| Real problems that the Teacher finds without a model | 24 of 38 | 30 of 38 |
| Its false alarms | 14 of 37 | 0 of 37 |
| Boosts on the list that do not fit the moment | 238 | 3 |
| Wrong best boost | 3 of 66 | 0 of 66 |

- **State:** 1,500 random stories of 25 events were compared after each event, with no contradiction left (`card_scenarios.rs`).
- **Steps:** over 13,344 events the step on the card was right, except for two identical steps in a row. If Claude forgets to name its step, the card stays behind for a while: with about 1 in 6 lines left out, 6.2% of the events showed the wrong step (`steps_in_sync.rs`).
- **The open card** gets its steps at once, no longer with the next batch of 40 ms. The chat of the open card on another computer is read every 2 seconds instead of 5.
- **The review** found 11 problems in these fixes. The worst: a click on a changed file started the Git filters of the project. All were fixed, one of them only in part (next list).

Still open from that check:
- If you write to a Claude while its background agent asks for a permission, the card can drop that question. Keeping it left Claudes on "Needs you" for too long. It needs one try in real T3 Code.
- The rules of the Teacher miss a force push, secrets in a commit and a deleted failing test.
- "Running tests" does not count as the step "Run tests".
- After one unreadable answer of the model, the Teacher rests for 15 minutes.
- A late report of an agent after an interruption can leave a Claude on "Working".

## 4. "Your way"

### The idea, and its limit
The classroom keeps what the user has decided, and words a question to a Claude by it. The user does **not** want a Claude that decides about the others: "otherwise I'd give all of them auto mode". So:

- **The program** picks the moment and checks each answer of the model.
- **The model** only words things. It has no tools and sees no files.
- **The user** makes each rule and sends each question with a click. Nothing else can.

### Where a rule comes from
| From | How |
|---|---|
| A message to a Claude | After it has worked, short messages of the user are read by a model for a lasting wish. "Remember this?" shows the rule and the user's own words. At most 6 an hour |
| `CLAUDE.md` | "Look in CLAUDE.md" reads the points below headings about rules or decisions, without a model. This repo gives 109, offered 20 at a time, those with words such as "never" first |
| The user | Writes it in the list |

An offer that takes the place of an older rule says which one. "Remember" and "Only this time" do nothing in the first 0.6 seconds and not with the second half of a double click.

### When it asks
| Moment | When exactly |
|---|---|
| The first one | After 2 to 30 steps, with at most 3 changed files, and a plan or a first edit |
| The second one | After at least 3 steps, if it has finished or at most one step of a plan of 3 or more is open. With Teacher checks on, the Teacher speaks first, for at most 2 minutes |

At most one question at each moment. **For the program, a message that comes after the work is done begins a new task**, so a chat with ten such messages can have up to 20 looks of the model. See "What it costs".

The question is shown only if nothing else speaks on the card: a permission, a question, an error, a warning, a verdict, a tip and a boost go first. The first question goes away after 15 more steps, but never in its first 3 minutes.

### What the program checks in an answer
1. It names one of the rules that count here. The card shows that rule.
2. It copies at least 3 words in a row from the diary, the plan or the task. The program looks them up.
3. It is a question, one line, at most 200 letters, not asked before in this task.
4. It has none of the words for what is hard to undo: delete, publish, deploy, pay, push, merge, release, reset, commit, permission and so on, in English and Hebrew, and some in German, French and Spanish. This is a list of words, so a rare one can pass. Then the user still has to click.
5. Nothing in it looks like a password or a key.

Everything else is thrown away, and silence is the usual answer.

"Not now" keeps the rule quiet for that task. After "Not now" in 3 tasks without a single send, it stays quiet until the helper starts again.

### What is never offered again
What the user forgets, or keeps "only this time" after saying it in a chat, goes to a list with its words. Nothing like it is offered again:

- **The program** compares the words that matter (`is_like` in `way.rs`): small words, endings and the order do not count, and two thirds of all words have to be the same. "Never ..." and "Always ..." are not alike, because the opposite is a new wish.
- **The model** that reads messages gets the list as `<refused>`, for other words and other languages.
- Only the user brings a rule back: **Show forgotten rules**, **Bring back**, or by writing it.
- The list has the last 100. Of older ones, of replaced rules and of dropped lines of a `CLAUDE.md` only hashes are left, which know the very same words.

### Files and code
| File | What is in it |
|---|---|
| `crates/core/src/way.rs` | `Rule`, `Offer`, `Nudge` (the prepared question), `Session::nudge` |
| `crates/reporter/src/plugin/way.rs` | The store: rules, offers, what is refused, `CLAUDE.md`, worktrees |
| `crates/reporter/src/plugin/way_asks.rs` | The moments, both questions to the model, all checks of the answers |
| `crates/reporter/src/plugin/way_cases.txt` | 50 labelled cases for a real model |
| `crates/reporter/src/plugin/agenda.rs` | The agenda |
| `crates/reporter/src/plugin/room.rs` | Joins all that: `look_at_way`, `ask_by_way`, `look_at_agenda`, `ask_for_agenda` |
| `crates/web/src/card.rs`, `page.rs`, `plugin/page/room.js`, `room.css` | The box on the card, the list, the switch |

In the folder of the helper, `~/.claude-classroom/plugin/`, readable only for its owner:

| File | What |
|---|---|
| `way` | Is there while the switch is on |
| `way.json` | `rules` (at most 100), `offers` (20), `never` (100), `gone` (hashes, 500) |
| `way.json.damaged` | What could not be read, kept aside |
| `agenda.md`, `agenda.before.md` | The agenda, and how it was before it was last made shorter |

An uninstall removes all of them.

Acts of the page: `way`, `keep`, `drop`, `rule`, `forget`, `back`, `gather`, `notNow`. A question is sent with the normal `say`. While the switch is off, the state for the page has no trace of all this.

A rule of one project counts in its sub-folders and in all its Git worktrees.

## 5. The agenda: `agenda.md`

The wish of the user: "I want the program to have an internal md file of the user's agenda. Every once in a while, we add to the md file based on user suggestions and prompts. Then every couple hours we compact it."

It is internal. The page shows nothing of it. The user can open and change the file.

```
# Your agenda

## Character
- The card has to be right above all else. (2027-01-02)

## Goals
## Now
## Ideas
```

| Step | How |
|---|---|
| Hear | Each message of the user to any Claude waits in memory: at most the last 20, each cut after 600 letters, none that looks like it has a secret |
| Add | 10 minutes after the first waiting message, and at most every 30 minutes, a model names up to 6 lines. Each needs a quote from its message |
| Make shorter | Every 2 hours, if it has got longer and has at least 8 lines, a model puts lines together, at most 30. It has to say what became of each old line, and may leave out at most half |
| Use | Up to 2,000 letters of it go along with the questions of "Your way", to word them. It is never a rule |
| Changed by hand | The file is read again at each look. If it changed while a model was thinking, the answer is thrown away |
| Forgotten rules | Forgetting a rule takes out lines that say the same |

That is the plan. Section 7 says where the code does not keep to it yet.

## 6. What it costs

Measured in a simulated day of 10 hours with 5 busy Claudes, without a real model. Letters are those of the question only.

| | A message to each Claude every 25 minutes | every 10 minutes |
|---|---|---|
| Looks whether a question fits | 236 calls, 5,900 letters each | 596 calls, 6,000 letters each |
| Messages read for a rule | 60 calls, 3,700 letters each | 60 calls, 3,700 letters each |
| Agenda, adding | 20 calls, 4,900 letters each | 20 calls, 6,200 letters each |
| Agenda, making shorter | 4 calls, 4,300 letters each | 4 calls, 4,300 letters each |
| **In all** | **320 calls** | **680 calls** |

**This is far more than was first said.** "At most two for a task" is true only if each message after finished work counts as a task. Nearly all of it comes from the looks for a question, not from the agenda.
A limit for each hour, or one look for each real piece of work, would be the first thing to add if it costs too much. Messages every 5 minutes gave 1,278 calls.

## 7. Known bugs of the agenda

Four agents were looking for bugs when the work was stopped to write this. One had finished its report. The other three had written tests, which were run afterwards. **Nothing of this is fixed.** Each bug has a failing test, unless it says "read".

The tests are patches on commit `089d6a1`. They are kept apart because they fail:

```
git checkout -b agenda-fixes your-way
git apply docs/agenda-bugs/file.patch        # or intake, answers, life
cargo test -p claude-reporter agenda
```

Each patch stands alone: two of them together can collide at the end of `agenda.rs`.

### Forgotten rules can stay or come back
| | Bug | Test | Smallest fix |
|---|---|---|---|
| **first** | A line with the name of its project in front ("claude-classroom: Use tabs") is not seen as the forgotten "Use tabs", neither when it is added nor when the rule is forgotten | answers `a01`, `a02`, life `a_forgotten_rule_does_not_come_back...`, `forget_finds_a_line...` | Compare without the name in front |
| **first** | If the line is only left in `agenda.before.md`, forgetting does not touch it | file `t11`, answers `a03`, life `forgotten_is_forgotten_in_the_copy...` | Check the copy before the early return in `forget_like` |
| **first** | If the disk refuses at that moment, the line comes back with the next look, and the rule cannot be forgotten again | file `t13`, life `a_forgotten_line_does_not_return...` | At each look, leave out what is like something refused |
| **first** | "Only this time" does not clean the agenda | life `life_what_is_kept_only_this_time...` | Call `forget_like` in `RoomAct::Drop` too |
| | A rule that is forgotten while a model is thinking can come back with its answer, in other words or in the same | answers `a04`, life `life_an_answer_under_way...` | Throw the answer away if the list of refused ones has changed |
| | A line that says it in quite other words stays until something new makes the agenda longer | life `after_forget_a_model_looks...` | After forgetting, mark it as longer |

### Messages of the user get lost
| | Bug | Test | Smallest fix |
|---|---|---|---|
| **first** | A restart of the helper loses all waiting messages | intake `...survives_the_end_of_the_helper` | Keep them in a private file |
| **first** | The prompt that wakes the helper is never heard, because it comes with a heartbeat | intake `the_prompt_that_wakes...`, `the_same_through_the_watcher` | Take a prompt from a heartbeat too, once |
| **first** | After two failed calls **all** waiting messages are thrown away, also those that were never sent. With a used-up limit of 5 hours, 9 of 14 messages were lost | intake `what_no_model_has_seen...`, life `a_used_up_limit...`, `a_message_that_was_never_sent...` | Count tries for each message, and do not count a used-up limit |
| **first** | One word that looks like a secret drops the whole message: a commit hash, a screenshot with a date, "1000000 people", "no passwords, only a click" | intake `one_odd_word...`, answers `d05` | Hide the word, keep the message. Words such as "password" alone are no secret |
| | If a message comes while the model reads and 20 wait, the numbers move: the answer is checked against the wrong message, and the unread ones are thrown away | intake `...moves_no_number`, answers `d02`, life `what_comes_during_a_call...` | Take the messages out when they are sent, and put them back after a failure |
| | The end of a long message is cut off, and the wish often stands there | intake `end_of_a_long_message`, answers `d06` | Keep the start and the end |
| | A message that starts with `#` or `/plan` is not heard | intake `heading`, `command_with_words` | Only leave out real commands without words |
| | If the disk refuses once, the messages and the new line are gone | file `t12`, life `a_disk_that_refuses...` | Take them out only after the write |
| | At 80 lines, new lines are dropped without a word | file `t20`, answers `d01` | Make it shorter first |
| | An answer from before the switch went off and on takes the new messages with it | life `an_answer_from_before...` | Give each start of the switch a number |

### Words that are not the user's
| | Bug | Test | Smallest fix |
|---|---|---|---|
| **first** | From another computer, text that Claude wrote or a command that it ran can be heard as a message, if T3 Code no longer sends the prompt | intake `what_claude_wrote_there...` | Only hear real prompts there |
| **first** | Text of programs is heard: `<system-reminder>`, `<teammate-message>`, `<ide_opened_file>`, `<local-command-stdout>` | intake `what_a_program_wrote...` | Leave out what begins with such a tag |
| | After a restart, a clicked answer button counts as words of the user | intake `a_clicked_answer_after_a_restart...` | Know the answers again from the session |
| | The quote that a line needs can be as short as 5 letters, so it proves little | answers `g01` (passes, and shows it) | At least 3 words |

### New wishes do not get in, or the agenda never gets shorter
| | Bug | Test | Smallest fix |
|---|---|---|---|
| **first** | A newer wish that is worded like an old one is dropped: "Ship version 2 ... in March" after "... in January", "off the table" after "on the table", "500 users" after "10 users" | answers `b01` | Put the newer line in the place of the old one |
| **first** | One line that looks like a secret ("Log in without a password", "Reach 100000 users") stops the shortening for good | file `t18`, answers `c01` | Leave such a line out of the question and keep it |
| **first** | A helper that never lives for two hours at a time never makes it shorter. In 100 sittings of 110 minutes: not once | life `a_helper_that_never_lives...` | Save when it was last made shorter |
| | A small fault throws the whole shorter agenda away: a number as text, one number forgotten, no `gone`, one line of 170 letters, "Goal" for "Goals", a line break | answers `c03`, `c05` | Read it with more patience, and keep a line that nobody named |
| | The same for new lines: curly or straight quotes, a dot at the end, a capital letter, "goal", 165 letters | answers `d03` | Compare quotes without signs and capitals |
| | An answer in another shape (a bare list, one object) loses the messages | answers `d04` | Take those shapes, or count it as a failure |
| | The model may leave out at most half, but nobody tells it | answers `c04` | Say it in the question |
| | After the clock is set back, nothing happens until the old time has come again | life `a_clock_that_is_corrected...` | If the last time is in the future, count from now |
| | With more than 30 lines and a model that cannot make them fewer, it is asked every two hours for ever: 36 calls in 3 days without news | life `nothing_new_for_days...` | Only if something is new |
| | "Use the blue theme" said again does not become the newest wish | answers `b02` | Renew the date |
| | With long lines, "Now" gets no place in what the questions are told | life `what_they_do_now...` | Give each part its share |

### What the user writes into the file
| | Bug | Test | Smallest fix |
|---|---|---|---|
| **first** | Only an exact `## ` is a heading. Text below `# Private` or `### Private` is sent to a model | file `t03` | Each Markdown heading ends a part |
| **first** | A model can leave out lines that the user wrote by hand | file `t19` | No date means: written by the user, and never touched |
| | Lines over 1,000 letters are cut | file `t02` | Cut only in the question |
| | Nested points, wrapped lines, code and tables are taken apart | file `t06` | Keep such lines as they are |
| | Signs at the start of a line without a dash are eaten: "**Ship it**", "-5 percent" | file `t01` | Take off one sign with a space behind it |
| | `"` and `<` become other signs when a line goes through the model | answers `c06` | Take the old words if only the signs differ |
| | The user's own line of over 160 letters, or one with "#1" or "/compact", makes the shorter agenda fail each time | file `t17`, answers `c02` | A line with the same words as an old one is always fine |
| | Text before the first heading loses its empty lines, and a line that also stands in the introduction goes | file `t05` | Compare whole lines |
| | A file with a BOM, as some Windows editors write it, is read as notes | file `t04` | Take the BOM off |
| | A date in a line ("at the fair (2031-09-01)") is taken for the date of the line | file `t09`, answers `e02` | A date after today belongs to the words |
| | A line that the user changes keeps its old date, so it counts as old | answers `e03` | Date it anew |
| | Saved by an editor and by the program in the same moment, one version is lost: 37 of 200 when timed on purpose | file `t15` | Read again right before the write |
| | In New Zealand and east of it, dates move on by a day with each write | file `t08` (only shows it with such a time zone) | Read a date as noon there |
| | The user's own part moves to the end of the file | file `t07` | Write it where it was |

### It holds others up, or stops without a word
| | Bug | Test | Smallest fix |
|---|---|---|---|
| **first** | While the file cannot be read, a hook of Claude Code waits about 950 ms, and nobody is told why the agenda stands still | file `t14`, intake `a_file_that_is_held_open...`, life `a_file_that_cannot_be_read...` | Read without the lock, and write one line into the log |
| | It can write a file that is too large for it to read again | file `t10` | Do not write above the limit |
| | A link to a file that is away is replaced, and a read-only file is written over (Linux, macOS) | file `t16`, `t23` | Leave both alone |

### A way to fix most of it at once
Keep the lines of the user as raw text in their place, and manage only lines with a date in the four parts. Keep the waiting messages and the two times in a small private file. Read the answers of the model with patience, and compare words without the name of the project. That covers most of the tables above. What no test shows yet: how all this behaves on Windows and with a real model.

### Checked there and right
50,000 random files stay the same once they were written. A full disk leaves the old file whole. The files are private. The agenda reaches the questions in its newest form, and never the page, the saved sessions or a log. Each prompt from another computer counts once, also after a new start of its reader. The name of the project is right for sub-folders and worktrees, but empty for a path that ends with a slash.

## 8. What nobody has checked

- The real crates, clippy with them, and the WebAssembly build of the page.
- Windows and macOS. `crates/app` was not compiled at all.
- Real T3 Code. To try there: a message from another agent on another computer must not stand there as "You wrote"; a question of a background agent after a new message; "Allow" and "Deny".
- Every answer of a real model for "Your way" and the agenda.
- A screen reader and high contrast.

## 9. The tests

Last full run, with stand-ins: core 46 + 212, web 57, reporter 449 and 22 in `tests/`, all passed. The reporter has 12 more that are ignored: most of them ask a real model. `crates/scene` was last run at `a08236c` (134 passed), and nothing in it changed since.

| Test | What it is for |
|---|---|
| `card_scenarios.rs`, `scenarios.rs` | Real hook input, played up to the card |
| `steps_in_sync.rs` | Random tasks with known steps |
| `teacher_cases.txt`, `boost_cases.txt` | Labelled moments for the rules without a model |
| `watch_cases.txt`, `done_cases.txt`, `tip_cases.txt`, `way_cases.txt` | Labelled cases for a real model (ignored tests) |
| `docs/agenda-bugs/*.patch` | The open bugs of section 7 |

The page was drawn in Chromium with its real script and style and with made-up cards. Checked there: the text that is sent, a retry with the same mark, typed text and focus while news come, double clicks, hostile text, and 360 pixels of width.

## 10. What is left to decide

- Whether the looks for a question need a limit for each hour (section 6).
- Whether the Teacher should get rules for a force push, secrets in commits and deleted tests.
- An idea that was agreed and not built: guessing the user's answer when a Claude asks something. Never for a permission.

## 11. All commits

| Commit | What |
|---|---|
| `fa592ee` | An edit that Claude asks for shows what goes and what comes - On the card, each line of the old text has a "-" and each line of the new one a "+", also in a whole file that it writes. Colour alone said it before. - Every part still stands there whole and in its order, also unknown ones. An empty line after the last line break is seen as well. - Only for Edit, MultiEdit and Write of Claude Code. The parts of a server's tool have no colour or sign, and none can be hidden any more because   of its name: one called "about" was not there in the small chat. |
| `3fb52c1` | The list of finished work says what came of it, by day |
| `42fad0a` | The card says "Not all of it is known here" only when that is so |
| `098621d` | A button on the card lists the files that a Claude changed, if the person wants that |
| `89563c9` | The card does not repeat the first prompt: it stands in the chat |
| `1a8ba87` | What came of a task is what its last step found, and "Changed files" says what is not in it |
| `c3d772b` | "Changed files" looks like "More" |
| `ff14e6c` | The list of finished work has all of today, and "Copy" takes it as text |
| `666e1ad` | A card that can be old says how long ago the last news came, and a file shows how its reader is |
| `530aeb0` | A comment stands where it belongs |
| `cd8a842` | Whoever has no connection for 3 minutes is "Offline" and sits still, and the changed files are a list with signs |
| `d291b9b` | The guide fits again |
| `9ffe912` | The button for the changed files is under "More" |
| `71daddf` | The page may have 1,220,000 bytes |
| `8be9924` | A click on a changed file shows what is not committed yet in it |
| `7e7dbb5` | Only boosts that make sense right now are offered, and none again right after it was sent |
| `ebc5383` | The steps on the card stay with what the Claude really does |
| `6dc861b` | The Teacher sees progress, a wrong folder and no network, and what it reads is not cut off at the end |
| `c5863c6` | The card says the same in all its places after every event, and the watcher agrees |
| `0cd2a4b` | Only a new start of Claude Code keeps the question, and an interruption on another computer does not |
| `f30fe41` | The open card gets its news at once |
| `c3c9843` | What a review found in the checks of the card: nothing starts a program of the project, and no real problem is hidden |
| `97afe17` | Your way: the types for the rules of the person, offers and questions |
| `c3cb7d4` | Your way: questions of one rule can be taken from everybody |
| `1c5b75f` | Your way: the rules and offers are kept in one private file |
| `257360c` | Your way: a switch that is off at first, and what the person does with the rules |
| `5433b1f` | Your way: what the cards say about rules, offers and questions |
| `bfd1b07` | Your way on the page: the switch, the question, the offer and the list of rules |
| `413fa63` | Your way: strict points first, one list for all worktrees, and nothing left after an uninstall |
| `d8e78ea` | A question by a rule is a hint and no new task, and a report says if somebody else wrote the prompt |
| `e9a1d41` | The safety check of the tips can be used for other messages too |
| `d56a1b6` | Your way: one question by the rules of the person at a fitting moment, and it hears new rules |
| `3a9e30e` | Your way: the guide and the notes know it |
| `29da73b` | Your way: what an independent review found |
| `86a07e8` | Your way: nothing like a forgotten rule is offered again, also in other words |
| `f0595d7` | Your way: an agenda of the person that grows with what they write and gets shorter every two hours |
| `089d6a1` | Your way: the agenda is only an internal file |
