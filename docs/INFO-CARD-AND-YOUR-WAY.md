# The info card and "Your way": everything that was done

Work of 31 December 2026 to 2 January 2027, on the branch `your-way`. It starts from `unseen-messages` (`04f36d5`). This file is the full record: what was
built, why, how it works, what was taken out again, what is known to be broken and what nobody has checked yet.

- For how to use it: [GUIDE.md](GUIDE.md). For the design of the whole program: [ARCHITECTURE.md](ARCHITECTURE.md). For rules and decisions: [CLAUDE.md](../CLAUDE.md).

## 1. Where it stands

| Part | State |
|---|---|
| The info card: edits, results, changed files, offline, state, steps, speed | Done and reviewed |
| The Teacher and the boosts: fewer misses, fewer false alarms | Done and reviewed |
| "Your way": rules, questions, offers | Done and reviewed. **No real model has worded a question yet** |
| "Nothing like a forgotten rule comes back" | Done, tested, not reviewed by anybody else |
| `agenda.md`, the internal agenda | Written anew after 48 bugs were found, 47 of them fixed: see section 7. Not reviewed by anybody else, and no real model has written one yet |

"Your way" and the agenda share one switch in Settings, which is off at first. While it is off, no model is asked and nothing is collected.

### Before a merge

1. `cargo test --workspace` and `cargo clippy --workspace --all-targets`. Here, the real crates could not be downloaded: all tests ran with stand-ins that were written by hand.
2. `scripts/page.sh`. The page may have 1,220,000 bytes (1,210,000 before). "Your way" adds about 5,700 bytes of script and style, and the growth of the WebAssembly part could not be measured.
3. `cargo test -p claude-reporter how_well_it_asks -- --ignored --nocapture` with a real model (50 cases, costs tokens). If more than 3 of 10 questions are ones that you would not ask, leave the switch off.
4. `cargo test -p claude-reporter how_the_agenda_reads -- --ignored --nocapture` with a real model (12 messages, costs tokens).
5. Try it in real T3 Code: section 8 says what.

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

At most one question at each moment. **For the program, a message that comes after the work is done begins a new task**, so a chat can have many more than two looks in a day. 12 an hour are the limit for all Claudes together. See "What it costs".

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
| `crates/reporter/src/plugin/agenda.rs`, `agenda_tests.rs` | The agenda |
| `crates/reporter/src/plugin/room.rs` | Joins all that: `look_at_way`, `ask_by_way`, `look_at_agenda`, `ask_for_agenda` |
| `crates/web/src/card.rs`, `page.rs`, `plugin/page/room.js`, `room.css` | The box on the card, the list, the switch |

In the folder of the helper, `~/.claude-classroom/plugin/`, readable only for its owner:

| File | What |
|---|---|
| `way` | Is there while the switch is on |
| `way.json` | `rules` (at most 100), `offers` (20), `never` (100), `gone` (hashes, 500) |
| `way.json.damaged` | What could not be read, kept aside |
| `agenda.md`, `agenda.before.md` | The agenda, and how it was before it was last made shorter |
| `agenda.json` | The messages that wait to be read, and when the agenda was last read and made shorter |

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
| Hear | Each message of the user to any Claude waits in `agenda.json`: at most the last 40, of a long one the start and the end, with `[hidden]` for each word that looks like a secret |
| Add | 10 minutes after the first waiting message, and at most every 30 minutes, a model names up to 6 lines. Each needs a quote from its message |
| Make shorter | Every 2 hours, if it has got longer and has at least 8 lines, a model puts lines together. It names the lines that a new one takes the place of, and may leave out at most half. What it does not name stays |
| Use | Up to 2,000 letters of it go along with the questions of "Your way", to word them. It is never a rule |
| Changed by hand | The file is read again at each look. If it changed while a model was thinking, the answer is thrown away |
| Forgotten rules | Forgetting a rule takes out lines that say the same |

Lines without a date are the user's. No model changes them.

## 6. What it costs

Measured in a simulated day of 10 hours with 5 busy Claudes, without a real model. Letters are those of the question only.

| | A message to each Claude every 25 minutes | every 10 minutes |
|---|---|---|
| Looks whether a question fits | 111 calls, 5,400 letters each | 120 calls, 5,600 letters each |
| Messages read for a rule | 60 calls, 3,700 letters each | 60 calls, 3,700 letters each |
| Agenda, adding | 20 calls, 4,900 letters each | 20 calls, 6,100 letters each |
| Agenda, making shorter | 4 calls, 4,400 letters each | 4 calls, 4,400 letters each |
| **In all** | **195 calls** | **204 calls** |

Without a limit, it was 320 and 680 calls, and 1,278 with a message every 5 minutes, because each message after finished work is a new task for the program. Now a model is asked at most 12 times an hour whether a question fits
(`LOOKS_PER_HOUR`), for all Claudes together, so a busy day stays at about 200 calls. What is over by then is not looked at later. The test is `a_working_day_has_a_limit`.

## 7. The bugs of the agenda

Agents found 48 bugs in the first version of the agenda. It was then written anew, and **47 of them are fixed**. The tests that showed them are now in `agenda_tests.rs`, and a few in `room.rs`, `remote.rs` and `way_asks.rs`.
Nobody else has reviewed the new version yet.

| What was wrong | How it is now |
|---|---|
| A forgotten rule could stay or come back: with the name of its project in front, in the copy, after a disk that refused, after "Only this time", with an answer that was under way | Each look compares the whole file and the copy with what is refused, and repeats it until the disk has taken it. An answer that was asked before is thrown away. Right after "Forget", a model looks once more for other words |
| A restart lost the waiting messages and began the two hours anew | Both are in `agenda.json`, readable only for its owner. It goes when the switch goes off |
| The prompt that wakes the helper was never heard | It is taken from the heartbeat of the watcher, once, and not from before the switch was on |
| Two failed calls threw all messages away | They wait for up to 3 days, and the pause grows from 30 minutes to 4 hours. Only an answer that nobody can read counts as a try, and after 3 the message goes |
| One odd word, such as a commit hash or "no passwords", dropped the whole message | Only the word is replaced, by `[hidden]` |
| The end of a long message was cut off | Its first 400 and last 300 letters are kept |
| A message during a call moved the numbers, and unread ones went | What a model reads is set apart |
| Text that Claude or a program wrote could count as the user's, also from another computer, and a clicked answer after a restart | None of these counts any more |
| "Ship it in March" was dropped because of "Ship it in January" | It is written beside the old one, and the next time it gets shorter, the newer one counts |
| One odd line, or a small fault in an answer, stopped the shortening | What an answer does not name, or words badly, stays as it was. Never does more than half go |
| A model could drop or change what the user wrote, and other parts of the file were taken apart | Only "- words (date)" in the four parts is the program's. All else stays letter by letter where it is, also with Windows line ends. Text below any other heading goes to no model |
| A file that could not be read held up hooks of Claude Code | No hook waits for that file, and the log says once what is wrong |
| Saved by an editor in the same moment, one version was lost | Compared once more right before the file is replaced. In the test, 0 of 100 were lost |
| A full agenda threw new lines away | It is made shorter first |

**Still open:** if the user changes the words of a line that has a date, the date stays, so the line counts as old. To avoid it, take the date away: then the line is theirs for good.

## 8. What nobody has checked

- The real crates, clippy with them, and the WebAssembly build of the page.
- Windows and macOS. `crates/app` was not compiled at all.
- Real T3 Code. To try there: a message from another agent on another computer must not stand there as "You wrote"; a question of a background agent after a new message; "Allow" and "Deny".
- Every answer of a real model for "Your way" and the agenda.
- A screen reader and high contrast.

## 9. The tests

Last full run, with stand-ins: core 46 + 212, web 57, reporter 482 and 22 in `tests/`, all passed. The reporter has 12 more that are ignored: most of them ask a real model. `crates/scene` was last run at `a08236c` (134 passed), and nothing in it changed since.

| Test | What it is for |
|---|---|
| `card_scenarios.rs`, `scenarios.rs` | Real hook input, played up to the card |
| `steps_in_sync.rs` | Random tasks with known steps |
| `teacher_cases.txt`, `boost_cases.txt` | Labelled moments for the rules without a model |
| `watch_cases.txt`, `done_cases.txt`, `tip_cases.txt`, `way_cases.txt` | Labelled cases for a real model (ignored tests) |
| `agenda_tests.rs` | The agenda, and nearly every bug that its first version had |

The page was drawn in Chromium with its real script and style and with made-up cards. Checked there: the text that is sent, a retry with the same mark, typed text and focus while news come, double clicks, hostile text, and 360 pixels of width.

## 10. What is left to decide

- Whether the Teacher should get rules for a force push, secrets in commits and deleted tests.
- An idea that was agreed and not built: guessing the user's answer when a Claude asks something. Never for a permission.

## 11. The commits, up to `089d6a1`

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
