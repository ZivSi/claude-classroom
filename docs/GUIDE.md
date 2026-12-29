# Guide to Claude Classroom

Claude Classroom shows your Claude Code sessions as small characters in a classroom, inside of T3 Code. You see at a glance who works, who needs you and who is done.
"A Claude" here is one Claude Code session, which is one chat in T3 Code.

## The room

- Each Claude has a seat and a tiny computer at a big table. Each account has its own table. With several tables, the name above each is the part of the email address before the @.
- A new session takes a seat by itself. A session that was open before the installation appears after its next prompt.
- A session keeps the same character for ever, also after a restart.
- Under each character is its name, and its status in words and colour.
- The speech bubble shows what it really does right now: a command, a file, or three dots while it thinks.
- The line below the title counts: working, waiting for you, stopped, finished today.
- The furthest corner has a sofa with beanbags, for those whose work is done and seen.

## What the states mean

| State | Look | Meaning |
| --- | --- | --- |
| Working | blue | Claude thinks or uses a tool |
| Needs you | orange label, big orange bubble that beats | It asks something, wants a permission, or has a plan to read. Answer on its card or in its chat |
| Stopped | red label, lightning in the eyes, a red warning sign that spins above | An error or a usage limit stopped it. Point at it to read the error |
| Finished | green tick, it waves now and then | Its task is done, and you have not sent it to the sofa yet |
| Settled | on the sofa | You have seen it. Its chat is settled |
| Idle | gray | Open, but nothing runs, or you interrupted it |
| No signal | gray | It was working, but was silent for 15 minutes. It may hang |
| Gone | a ghost | It closed or died before its work was done |

After you allow something in the chat, "Needs you" can stay until that tool is finished.

**Ghosts** leave after 10 minutes, or when you press their ×. If the computer only slept, they come back as they were. Whoever is stopped, waits for an answer or has finished is no ghost, even if its Claude Code is closed.

**Stopped:** click it, then **Open in T3 Code**, and write "continue" there. If the chat is full, write "/compact". If a limit is used up, wait until it resets. If it is signed out, sign in first.

## The sofa

"**Send to sofa**" means: I have seen this, it is done. Press it on the card of a finished Claude, or the × on its label.

- The character stands up, walks to the sofa and rests there.
- Its chat is also **settled** in T3 Code, which puts it away in T3 Code's list. Nothing is deleted.
- You can take it back: un-settle the chat in T3 Code, or write in it again. Then the same character goes back to its table.
- If T3 Code cannot settle the chat, the page says so. Settle it there yourself.
- The newest sits nearest to the tables. At most 20 rest there, for up to 7 days.
- Click the sofa to see the list of all who rest there. **Clear the sofa** there sends all away. **Remove from sofa** on a card sends one away. Their chats stay.
- If you settle or archive a chat in T3 Code itself, its character just leaves the room. When the chat goes on, the character is back.
- Click somebody who is walking to the sofa, and they stop and wait until you close the card.
- The game controllers around the sofa are only for fun.

## Mouse and keys

| Do this | What happens |
| --- | --- |
| Click a character | The view goes close to it and its card opens |
| Click the floor, or **Whole room** | The whole room again |
| Mouse wheel | Zoom |
| Drag | Move the room |
| Drag with the right button, or Ctrl and drag | Turn the room |
| Right click on a character | Give it a name |
| Hold the mouse over a character | Its name if it has one from you, or its task in two words |
| Arrow right or down | The next Claude at the tables, then those on the sofa, then from the start |
| Arrow left or up | The one before |
| Escape | Closes the card |

The arrow keys work once you have clicked into the room, and not while you type.

## The buttons at the top

- **Timeline**: who worked how long in the last 1, 4 or 12 hours. Blue is work, orange is time it waited for you. Click a row to go there.
- **Settings**: the look of the characters, and more. See below.
- **Advanced monitoring** (short: Monitor): a switch. See below.
- **Suggestions**: a switch, only there while advanced monitoring is on. The small "?" beside it explains it.
- **Next step**: only there while advanced monitoring is on.
- **Whole room**: shows the whole room again.
- The violet **?**: ask questions about this program. A new Claude reads this guide and answers.
- **How can I improve?** (behind the violet ?): the Teacher comes to the front and says what could go better in how you lead your Claudes: what it saw in your last day, what to try, and sometimes a better prompt. **Next tip** goes on. No tip comes twice. The first are measured, the others come from a Claude.

## The card of a Claude

Click a character to see its card. From top to bottom:

- **Open in T3 Code**: opens its chat. Orange, and red when it needs you. It is missing for a session that was not started in T3 Code: look for its own window.
- Its name, status and what it does now.
- **Task**: a short name in Claude's own words, or your prompt. **More** shows both.
- What it needs from you. Answer right there.
- With advanced monitoring: how it goes, tip, boosts.
- **Claude wrote**: its latest words while it works.
- With advanced monitoring: its steps.
- **Why Claude thinks he is done**: only when it has finished. What it did, what is left, its checks.
- **Error**: why it stopped.
- **More**: the .md files it has read (click one to read it), its agents, computer, folder, model, tokens, and how full its conversation is. **Less** hides that.
- **By the way**: ask it something while it goes on working. A side chat answers on the card. This uses tokens.
- **Send to sofa** or **Remove from sofa**.

**Allow** and **Deny** count for this one time, and you see the whole command or change first. For plans, and file changes on another computer, use **Open in T3 Code**. To a question, pick an answer or write your own, then press **Send to Claude**.

### Names

Right-click a character, write a name (up to 40 letters) and press **Save name**. It stays for good. **Use its own name** takes it away. Without a name from you, it has the title of its chat in T3 Code, or else the name of its folder.

### New tokens

Under **More**: what Claude wrote and newly read in that chat. The line below is the old chat, which goes along again at every step and costs much less.

## Agents

When a Claude starts agents (subagents), they sit with it as a team at one big screen. Click one to see its card. An agent that is done is pulled into its Claude.

## Advanced monitoring

Switch it on, and:

- The room gets a bit darker, and the Claude who needs you most stands in a **spotlight**. The one in the light waves.
- The **Teacher** at the top left, with round glasses and a stick, says in a few words what is wrong and what to do.
- The card says how it goes: green tick for good, blue dots for calm, orange exclamation mark for trouble. The row of small marks is its last steps, and a cross is one that went wrong.
- The card lists its **steps**, in at most three words each: green is done, blue is now, empty is still to come, dashed is only a guess. "?" says why, and how long it took. "Claude's plan" is its own list. "What Claude did" is what was seen, when it wrote no list. At most 8 are in view. Click "earlier steps" or "later steps" for the others.

Fixed rules work all that out, without a model.

### Next step

It takes you to the next Claude who needs you. **Green and beating**: it is time to go on, so click it. **Gray**: it is off, because nobody else needs you, or the one in view still needs something. When it is green, a click on the Teacher does the same. **Send to sofa** also takes you to the next one.

### Tip from Claude

Claude itself says what it needs from you, such as a file or a decision. If it asks for something, answer in the line below: that goes into its chat at once.

### Boosts (Suggestions)

Short messages that help a Claude work better, such as "Fan out agents". "Wrap up" comes when tests passed and it only looks on, "Only needed tests" when slow tests repeat. The card shows the one that fits best, and more behind "more ways". Pick some, then press **Send to Claude**. Nothing is sent until you click. Only a Claude that works gets them. Turn **Suggestions** off to hide them.

### Motivation boost

When nobody needs you, the Teacher offers one. Click it, and it says how much more got done in the last day because your Claudes worked side by side. It is measured, never made up.

## Settings

- The characters: Robots, Smirks, Goofs, Ninjas, Pips or Claude. This changes only the look.
- **Start T3 Code in the classroom**: T3 Code shows the classroom each time you open it. Switch it off to start with a new chat.
- **Keep a reminder on my screen while a Claude needs me** (Windows only): a small note stays on the screen until you answer. Click it to go to that Claude in the classroom. Its × puts it away until the next question.
- **Other computers**: see below.

## Other computers

Claudes that T3 Code runs on another computer, such as a Linux server, sit here too, at a table of their own with the name of that computer. The classroom reads them from T3 Code there, so nothing has to be installed on it.

1. Connect to that computer in T3 Code first, as always (Settings, Environments).
2. In T3 Code, open Settings, then **Sharing & access**. Click **Create link**, pick that computer, click **Create link** again, then copy the link or the code.
3. In the classroom, open **Settings**. Paste it under **Other computers** and press **Connect**.

- A code works once and for about five minutes. If it is refused, make a new one.
- If only a code is not found, write the address before it, as T3 Code shows it: `192.168.1.7:3773 ABCD1234`. With SSH in T3 Code, the code alone is enough.
- The connection lasts 30 days, then paste a new link. **Remove** ends it here. In T3 Code, "Sharing & access" can take it away too.
- "Does not answer" beside its name: connect to that computer in T3 Code again. The Claudes stay as they were last seen, and it comes back by itself.
- Links with https and T3 Connect do not work here, only SSH or an address in your own network.
- These Claudes do nearly all that others do: open the chat, answer, "By the way", boosts, sofa. Missing are the tip from Claude, the text of .md files and the tokens so far. Chats that were done more than a day before you connected do not come.

## What is only for fun, and what has a meaning

- **Laboratory** (new): while a Claude runs tests, its computer is replaced by test tubes. It wears a white coat and square glasses, and "testing..." stands above it. It lasts a little longer than the test.
- **Notebook** (new): a Claude in plan mode writes with a pencil in a paper notebook, and scratches its head.
- **Phone calls** (new): now and then two Claudes call each other. Only for fun: they do not really talk.
- **Whiteboard** (new): now and then a Claude goes to the board and writes what it does now, and after the arrow its next step. Its work goes on meanwhile.
- High five: a neighbour greets somebody who has just finished. Things tossed across the table are only for fun.
- Mug: its conversation is less than 25 % full. The black can with the green claw: it has been there longest with a fuller conversation. One can per table.
- Dust, then cobwebs: nothing happened there for more than a day.
- The room gets dark from six in the evening, with lamps on, and light again in the morning.

## Classroom in T3 Code's list

- It is always the first entry. Its name says how many need you or have finished.
- Soft blue: nothing for you. Warm yellow and beating: somebody needs you or was stopped. Green: somebody has finished and is not on the sofa yet. These colours need the look "T3 Code + Classroom", which the setup asks about.
- If you settle, archive, snooze, unpin or delete it, it comes back. Only removing the program takes it away.
- If you rename the entry, it keeps your name and shows no numbers.

## What costs tokens

- Looking at the room, the cards, the Teacher, the steps and the timeline cost nothing.
- While **Advanced monitoring** is on, a short text goes along with each prompt that asks Claude for its tip and its steps. That is the only thing that uses tokens by itself. 
- What you send yourself: an answer to a tip, a boost, "By the way", and a question behind the violet **?**, which a small model answers. **How can I improve?** uses a bigger one.

## Privacy

- The page and its helper talk only to this computer (127.0.0.1), and to the other computers that you added yourself. No website, no telemetry, no update check.
- The program itself never asks a model. Only when you press **Ask** or **How can I improve?** behind the **?**, it starts your own Claude Code. That Claude has no tools, sees no files, and is not saved. For **How can I improve?** it reads the names, prompts, times and problems of your last day. If the Claude Code of this computer is missing, signed out, too old or at its limit, a Claude on a computer that you connected answers. That one starts in one of your projects there, may change nothing without permission, and its chat is deleted right away. Claude Code sends it to Claude, as with any chat.
- Your sign-in is never read.

## Install, update, remove

- **Windows:** run `ClaudeClassroom-for-T3Code-Setup.exe`. Then open T3 Code, click **Classroom** at the top of the list, and once **Open the classroom**. The setup asks whether the classroom may fill the window. Say No if you chose a theme of your own in T3 Code. Windows may warn: the program is not signed.
- **Mac and Linux:** run `claude-reporter plugin install`, then `claude-reporter plugin look on` for the full window.
- **Update:** run the new setup, or the install command, again. Names, sofa and settings stay. An open page loads itself again.
- **Remove:** in Windows, the list of installed apps. Else `claude-reporter plugin uninstall`. T3 Code has to be open. Your chats stay.

## When something does not work

- **Somebody does not appear:** send that session a prompt or start it again. Look at the line below the title: it says what is wrong. Sessions in WSL, in the claude.ai cloud and of other agents such as Codex are not shown.
- **"Not connected":** wait, it comes back by itself. If not, start T3 Code or a Claude Code session, or restart the computer.
- **Nobody new appears at all:** run the setup again. If Claude Code's hooks are switched off, remove "disableAllHooks" from its settings.
- **"Open in T3 Code" shows no chat:** click the chat in T3 Code's list. If this page stands in front of it, make it smaller with the arrows at the top right.
- **An answer or boost was not sent:** the page says why. Try again, or write in the chat.
- **The page is small or beside a chat:** open the panel at the top right of T3 Code and click Maximize, or run `claude-reporter plugin look on`.
- **The "?" gives no answer:** it needs Claude Code on this computer, up to date and signed in, or another computer connected in Settings. A Claude Code whose settings name a server of its own is not asked.
- **More help:** click "Copy failure log" in Settings and give it to a Claude. It is `failures.txt` in `.claude-classroom/bin` in your home folder, beside the program. `claude-reporter plugin status` also helps.

## Limits

- Only Claude Code sessions are shown, up to 20 on the sofa.
- The timeline knows only the time in which the classroom ran.
- .md files can be read only from this computer.
- Up to 8 other computers.
- Questions behind the **?** can have up to 2,000 letters, one at a time. It does not know what your Claudes do right now.
