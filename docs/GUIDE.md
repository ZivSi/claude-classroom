# Guide to Claude Classroom

Claude Classroom shows your Claude Code sessions as small characters in a classroom, inside T3 Code. You see at a glance who works, needs you or is done.
"A Claude" here is one Claude Code session: one chat in T3 Code.

## The room

- Each Claude has a seat at a big table. Each account has its own table, with the part of its email address before the @.
- A new session sits down by itself. One from before the installation appears after its next prompt.
- It keeps its character. Its label shows its name and what it does now.
- Below the title: how many work, wait for you, stopped or finished today.
- The furthest corner has a sofa with beanbags, for those whose work is done and seen.

## What the states mean

| State | Look | Meaning |
| --- | --- | --- |
| Working | blue | Claude thinks or uses a tool |
| Waiting | green-blue, looks at its watch | Its turn is over, but a command such as a download still runs. It goes on by itself. Its card lists the **Running commands** |
| Needs you | rosy pill, big red bubble | It wants a permission, or has a plan to read. Answer on its card or in its chat |
| Needs acknowledgement | the same | It asks you something at the end of its turn |
| Stopped | red label, a red warning sign above | An error or a usage limit stopped it. Point at it to read the error |
| Finished | green tick, it waves or glows now and then | Its task is done, and it is not on the sofa yet |
| PR for you | shining gold pill | It has finished and opened a pull request, or pushed to it. Its card opens it |
| Settled | on the sofa | You have seen it. Its chat is settled |
| Idle | gray | Open, but nothing runs, or you interrupted it |
| No signal | gray | It was silent for 15 minutes. It may hang |
| Offline | gray | It worked. No connection to it for 3 minutes |
| Gone | a ghost | It closed or died before its work was done |

**Ghosts** leave after 10 minutes, or with a click on their ×. Whoever is stopped, waits for an answer or has finished is no ghost, even if its Claude Code is closed.

**Stopped:** click it. After an error, its card offers a message to go on: **Send to Claude**. After a used-up limit, that comes once it has reset, if the time is known. The same after an hour of silence. If the chat is full, write "/compact" in T3 Code. If it is signed out, sign in first.

## The sofa

"**Send to sofa**" means: I have seen this. Press it on the card of a finished Claude, or the × on its label.

- The character walks there and rests. Its chat is **settled** in T3 Code: put away, not deleted.
- To take it back: **Return to Desk** on its card, or un-settle it in T3 Code or write in it.
- The newest sits nearest to the tables. Up to 20 rest there, for 7 days.
- Click the sofa to see finished work by day, and what came of it. Today also has those still at their table: **Copy** takes it as text.
- **Clear the sofa** sends those on it away, **Delete from Classroom** on a card only one. Their chats stay.
- If you settle or archive a chat in T3 Code itself, its character leaves the room until it goes on.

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

The arrow keys work after a click into the room.

## The buttons at the top

- **Timeline**: who worked how long in the last hours. Blue is work, orange is waiting for you. Click a row to go there.
- **Settings** (the gear): see below.
- **Advanced monitoring** (short: Monitor): a switch. See below.
- **Suggestions**: a switch, only there while advanced monitoring is on. The "?" beside it explains it.
- **Next step**: only with advanced monitoring. Its number: so many wait for you.
- The violet **?**: ask about this program.
- **How can I improve?** (behind the violet ?): the Teacher says what could go better in how you lead your Claudes: what it saw in your last day, what to try, sometimes a better prompt. **Next tip** goes on. No tip comes twice.

## The card of a Claude

Click a character for its card. From top to bottom:

- **Open in T3 Code**: opens its chat. Red when it needs you. Only if started in T3 Code.
- Its name and status. If news stopped: how long ago.
- **Task**: a short name from Claude, or your prompt. **More** shows both. **Current sub task**: what it does now.
- What it needs from you.
- With advanced monitoring: how it goes, tip, boosts (closed until one fits).
- **Claude wrote**: its latest words while it works.
- With advanced monitoring: its steps.
- **Was DoD met?** (definition of done), at the end: Yes, No or Not proven, and each point you asked for. "Not checked" without **Teacher checks**.
- **Why Claude thinks he is done**: at the end. What it did, what is left, its checks.
- **Error**: why.
- **More**: the .md files it read (click one), its agents, computer, folder, model, tokens, how full its conversation is. **Less** hides that.
- **Speech bubble** beside the card: a small chat. Messages are short, a click shows all. Yours say "Claude did not see it yet..." until it does. **By the way** asks something on the side while it works. Both use tokens.
- **Send to sofa**, or on the sofa **Return to Desk** and **Delete from Classroom**.

**Allow** and **Deny** count once. In files, - lines go, + lines come. **Auto mode**: Claude now decides routine steps itself (not every model can). **Yes, do it** starts a plan. File changes on another computer: **Open in T3 Code**. For a question, read **What this is about**, pick or write an answer and press **Send to Claude**. Two answers above the line: a click sends one.

### Names

Right-click a character, write a name (up to 40 letters), press **Save name**. **Use its own name** removes it. Without one, it has the title of its chat in T3 Code, or else its folder's name.

### New tokens

Under **More**: what Claude wrote and newly read in that chat. The line below is the old chat: sent again at every step, it costs much less.

## Agents

When a Claude starts agents (subagents), they sit with it as a team at one big screen. Click one: its card shows its task, what it does now, steps and DoD (what must be true at the end). An agent that is done is pulled into its Claude.

## Advanced monitoring

Switch it on, and:

- The room gets a bit darker, and the Claude who needs you most stands in a **spotlight**. The one in the light waves.
- The **Teacher** at the top left says what is wrong and what to do, also if Claude says itself that it checked nothing.
- The card says how it goes: green is good, blue is calm, red is trouble. The row of small marks is its last steps, a red X is a failed step. Point at it: why, and which step.
- The card lists its **steps**, in at most three words each: green is done, blue is now, a turning ring still runs in the background, dashed is to come (at the end: never begun), "maybe" is a guess. "?" says why, and how long it took. Under a done step stands what came out of it, in Claude's words. "Claude's plan" is its own list, "What Claude did" is what was seen. At most 8 are in view. Click "earlier steps" or "later steps" for the others.

Fixed rules work out most of that, without a model.

### Next step

It leads to the next Claude who needs you. **Green, a light runs around it**: you are done here, click it. **Gray**: nobody else needs you, or the one in view waits for your answer, help or review. Closed is done. **Send to sofa** also takes you to the next one.

### Tip from Claude

What Claude says it needs from you, such as a file or a decision. Answer in the line below: it goes into its chat at once. **Blocked by**: what holds it up, in its own words.

### Boosts (Suggestions)

Short messages that help a Claude work better, such as "Fan out agents". The card shows those that make sense now, the best one first. Pick some, then press **Send to Claude**. Only a click sends them. Only a Claude at work gets them.

### Motivation boost

When nobody needs you, the Teacher offers one. It says how much more got done in the last day by working side by side.

## Settings

- The characters: Cubes (at first), Orbs, Slabs, Robots, Smirks, Goofs, Ninjas, Pips or Claude.
- **Start T3 Code in the classroom**: T3 Code opens with the classroom each time.
- **Keep a reminder on my screen while a Claude needs me** (Windows only): a small note stays until you answer. A click goes to that Claude. Its × puts it away.
- **Boosts**: the same as **Suggestions** at the top.
- **Teacher checks** (off at first): every 3 minutes, a Claude reads what each working Claude and its agents did. If one is stuck or off track, it lights up with a message: **Send to Claude**, **Stop it and send** if a command hangs, or **No need**. With **Suggestions** on, it can also give a tip for that work. Nothing is sent by itself. Without tokens, a tip also says if a program is missing for two Claudes on one computer: install it once.
- **Serious mode**: no sofa, high fives or waving, and a normal walk. **Remove Claude** replaces **Send to sofa** and does the same with the chat: un-settle it in T3 Code, and the Claude is back.
- **Sofa**: off, only the sofa goes.
- **Changed files** (off at first): **More** lists files it edited since your last message, not its agents or commands. Click one to see its change.
- **Other computers**: see below.

## Other computers

Chats that T3 Code runs on another computer, such as a Linux server, sit here too, with any AI, at a table of their own with its name. Nothing is installed there.

1. Connect to that computer in T3 Code first, as always (Settings, Environments).
2. In the classroom, open **Settings**. Under **Other computers**, type its name or IP address, such as `gpu-box` or `me@192.168.1.7`, and press **Connect**. If it is there already, press its **Connect**.
3. If it asks, type your user name and password there. The password is not saved.

- The classroom logs in with SSH, as T3 Code does, and has T3 Code there make a key for 30 days. Without a password it renews that itself. Otherwise connect again. **Remove** ends it here, and "Sharing & access" in T3 Code there.
- Without SSH: in T3 Code, open Settings, **Sharing & access**, click **Create link** for that computer, and paste the link instead of the name.
- "Does not answer": connect to it in T3 Code again.
- Only computers in your own network work. If an address looks strange to it, press **Connect** once more, but never for one on the internet.
- They do nearly all that others do. Missing are the text of .md files and the tokens so far. Tip and steps need T3 Code 0.1 or newer there. Chats done more than a day before you connected stay away.

## What is for fun, and what has a meaning

- **Laboratory**: a Claude runs tests. Its label says "testing".
- **Notebook**: a Claude in plan mode writes in a paper notebook.
- **Whiteboard**: now and then a Claude goes to the board and writes what it does now, and after the arrow its next step. Its work goes on.
- Phone calls, high fives, tossed things, game controllers and sunglasses: only for fun.
- Mug: conversation under 25 % full. The black can with the green claw: it has been there longest with a fuller conversation.
- Dust, cobwebs: nothing happened there for over a day.
- From six in the evening, lamps are on.

## Classroom in T3 Code's list

- It is always the first entry. Its name says how many need you or have finished.
- Soft blue: nothing for you. Warm yellow and beating: somebody needs you or was stopped. Green: somebody has finished and is not on the sofa yet. These colours need the look "T3 Code + Classroom", which the setup asks about.
- If you settle, archive, snooze, unpin or delete it, it comes back. Only removing the program takes it away.
- Rename it, and it shows no numbers.

## What costs tokens

- Looking at anything costs nothing.
- While **Advanced monitoring** is on, a short text with each prompt asks Claude and its agents for their tip, steps, what came out of each, and a last line that says if it waits for you. Each working Claude is also asked how it goes, in a hidden side chat: every minute, or every 20 seconds while its card is open. **Teacher checks** use a bigger model, each time a few thousand tokens. Nothing else does.
- What you send yourself: an answer, a boost, "By the way", and a question behind the violet **?** (a small model). **How can I improve?** uses a bigger one.

## Privacy

- The page and its helper talk only to this computer (127.0.0.1), and to other computers that you added. No website, no telemetry, no update check.
- For **Ask**, **How can I improve?** and **Teacher checks**, your own Claude Code asks a model. That Claude has no tools, sees no files, and is not saved. It reads your question, or the names, prompts, times and problems of your last day, or the prompts, steps and commands of a Claude. If this computer has no Claude Code that can answer, an AI on a connected computer does. That one starts in one of your projects there, may change nothing without permission, and its chat is deleted at once.
- Your sign-in is never read.

## Install, update, remove

- **Windows:** run `ClaudeClassroom-for-T3Code-Setup.exe`. Then in T3 Code, click **Classroom** at the top, and once **Open the classroom**. If the setup asks to fill the window: say No if you have your own theme in T3 Code. Windows 10 (1809 or newer) and 11. Windows may warn: it is not signed.
- **Mac and Linux:** run `claude-reporter plugin install`, then `claude-reporter plugin look on` for the full window.
- **Update:** run the new setup, or the install command, again. Names, sofa and settings stay.
- **Remove:** in Windows, the list of installed apps. Else `claude-reporter plugin uninstall`. T3 Code must be open.

## When something does not work

- **Somebody does not appear:** send that session a prompt or start it again. The line below the title says what is wrong. Sessions in WSL, in the claude.ai cloud and of other AIs on this computer are not shown.
- **"Not connected":** wait a moment. If it stays, start T3 Code or Claude Code, or restart the computer.
- **No Classroom in T3 Code's list:** open T3 Code, wait a minute. Let its list show all projects, and switch **Local environment** on in its Settings. Else see `failures.txt` below.
- **Older T3 Code:** works from 0.0.28 on. Before 0.1.12, open Classroom's right panel once and maximize it. In 0.0.45, "Open in T3 Code" only brings T3 Code to the front.
- **Nobody new appears at all:** run the setup again. If Claude Code's hooks are off, remove "disableAllHooks" from its settings.
- **"Open in T3 Code" shows no chat:** click the chat in T3 Code's list.
- **An answer or boost was not sent:** the page says why. Try again, or write in the chat.
- **The page is small or beside a chat:** open the panel at the top right of T3 Code and click Maximize, or run `claude-reporter plugin look on`.
- **The "?" gives no answer:** it needs Claude Code on this computer, up to date and signed in, or another computer connected in Settings. A Claude Code whose settings name a server of its own is not asked.
- **More help:** run the setup again, it says why. Or "Copy failure log" in Settings, for a Claude: it is `failures.txt` in `.claude-classroom/bin` in your home folder.

## Limits

- On this computer, only Claude Code is shown.
- The timeline knows only the time in which the classroom ran.
- Up to 8 other computers.
- Questions behind the **?** can have up to 2,000 letters, one at a time. It does not know what your Claudes do right now.
