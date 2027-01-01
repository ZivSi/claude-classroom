# Boosts

A boost is a short message that makes a Claude work better. The classroom shows the one that fits, and the person sends it with one click. Several can be
picked, and then go out as one message with an empty line between them. Nothing is
sent by itself, and choosing one costs no tokens: `crates/core/src/boost.rs` works it out from the steps that were reported.
**Fan out agents** has its own colour and is in view unless its agents already work. So have **Wrap up** and **Only needed tests**, but these two are only there at all while
they fit: at any other time they would be wrong.

Only a Claude that works gets boosts. Whoever has finished gets none: its card says why it thinks that its work is right. Nor does anyone who is offline, of whom
nothing was heard for long, or whose command may hang: nobody would read it.

What speaks of something that is not there is left out as well (`Session::boosts`), because it would be wrong:

- **Stop and rethink** before anything has failed, **No shortcuts** before tests or a build have, **Use what's here** before a server or a package was missing.
- **Prove it works** while its tests have passed with its last change in, or if it only wrote texts. **Check my wishes** before it has changed anything.
  **Ask me first** once it has, unless its words show a doubt. **Step by step** when it is time to wrap up.
- What the person does not want: no **Prove it works** after "don't write tests", no **Fan out agents** and **Fresh eyes** after "no agents". A short list of words in
  some languages decides, and in doubt the boost stays.
- What it has just got: for six steps nothing lights up, and the same one is not offered for 20 steps.

`crates/reporter/src/boost_cases.txt` has made-up moments with the boosts that fit and those that would be wrong. `boost_cases.rs` plays them as hooks, without a model.

If its last message says that it has not checked its own work ("I haven't run the setup"), the Teacher says so and what to ask: "It says itself that it did not
run this. Ask it to run it now." `crates/core/src/unchecked.rs` reads that sentence. Only after a changed file or a build, and not if a check of the Teacher knows more.

"Next step" also leads to a Claude who needs nothing but would work better with a boost. Those come last, and only once.

Boosts are a part of advanced monitoring. While that is off, nothing of them is shown, and "Next step" is not there either.
With it comes the switch **Suggestions**, which turns only the boosts off and on. It is on at first, and both programs remember it. The **?** beside it
explains it and shows two real cards (`ABOUT_SUGGESTIONS` and `SHOWN` in `boost.rs`, and the same words in `plugin/page/index.html`; a test compares them).

## Without the internet

No boost asks Claude to look at the internet or to download anything, and a test guards that. The program itself opens none of the links below. They
only say where an idea comes from, and the table says what matters from each source, so nobody has to open them.

## Where they come from

| Boost | Shown first when | From |
| --- | --- | --- |
| **Don't wait** | One command takes long, the same step comes again and again, or commands end because their time is up | [Claude Code docs][background]: Claude can run a command in the background and go on. The two minutes are our own |
| **Prove it works** | Never first | [Best practices][bp]: give Claude something it can run that says pass or fail. [CRITIC][critic]: feedback from tools helps, and most of it comes in 2 to 3 rounds. [Self-Debugging][debug]: running tests and explaining the code gives up to 12 % more |
| **Fresh eyes** | Never first | [Harness design][harness]: agents praise their own work, a separate reviewer does not. [DeepSeekMath-V2][ds]: finding faults before handing in |
| **Stop and rethink** | The same thing goes wrong again and again, its fixes don't work, or it writes that nothing helps | [Reflexion][reflexion]: writing down why it failed before the next try, 91 % instead of 80 % on HumanEval |
| **No shortcuts** | Tests fail again and again | [Prompting guide][prompt]: tests check a solution, they don't define it. [Qwen3-Coder-Next][qwen]: agents use shortcuts when they can |
| **Sum up, restart** | Never first, and only while its memory is 60 % full | [LLMs Get Lost in Multi-Turn Conversation][lost]: 39 % worse in long chats on average. [Best practices][bp]: after two failed corrections, start anew with a better prompt |
| **Keep notes** | It works and its memory is 85 % full | [Long-running agents][long]: a file with the progress |
| **Step by step** | One part of its list takes far longer than the others | [Long-running agents][long]: one part at a time |
| **Ask me first** | It writes that it is not sure what you want, or it only reads and has changed nothing yet | [Ambig-SWE][ambig]: asking helps up to 74 % on unclear tasks, and models seldom ask by themselves |
| **Fan out agents** | Never first, but in view unless its agents already work | [Prompting guide][prompt]: steps that don't depend on each other can run at the same time. [Context engineering][context]: each subagent has a memory of its own |
| **Wrap up** | Its tests passed, and since then it only looks around | [Termination Lag][lag]: agents solve a task early but stop late. More below |
| **Only needed tests** | It runs all tests after each change, and they are slow | [Best practices][bp] only say that Claude should know how to run a single test file. That this is quicker while it works is common sense |
| **Look, don't guess** | It writes that it assumes or guesses, it fixes without reading anything first, or it can't find or change a file | [Prompting guide][prompt]: never speak about code that was not opened |
| **Check my wishes** | Never first | [LLMs Get Lost in Multi-Turn Conversation][lost]: bringing all wishes together again at the end helps |
| **Use what's here** | It can't reach a server or misses a package. Not when a server refuses: then it only does not run | [Best practices][bp]: Claude learns a tool well from its own `--help`. The rest is our own: without the internet, the docs and the sources on the disk are what is left |
| **Think harder** | Never first | [Best practices][bp]. [Qwen3][qwen3]: more thinking for hard tasks, less for easy ones |

## How it sees what is wrong

`crates/core/src/insight.rs` decides, and `fitting_boosts` in `boost.rs` picks up to three boosts for each case, the best first. The page lights them up.

- **It guesses**, **Not sure what you want**, **Its tries don't help**: from its own words while it works, such as "I assume" or "still failing" (`doubt.rs`).
  One "probably" means nothing. It is over when it writes "found it", after four more messages without a doubt, or after 12 steps.
- **Its fixes don't work**: the tests or the build failed again after three changes. **Fixes without looking**: twice in a row it read nothing before that.
  With fewer failures or errors left than ever before (`left`), it gets on, and both count anew.
- **This part takes long**: ten minutes, and three times as long as its other parts usually took. With nothing to compare: 20 minutes. The time in which it
  waits for the person does not count.
- **No result for a while**: 15 steps in 20 minutes without a changed file, tests that pass, a commit or a finished part.
- **Several steps went wrong**: three of the last six, without tests, builds and missing programs or packages, which have rules of their own. A search that found nothing (exit code 1 of `grep`, `which` or `git diff`) and a tool that stands still
  because the person uses the screen do not count (`trouble.rs`).
- **One step takes long**: three minutes. After ten it may hang, and then no boost comes, because Claude reads nothing before that command is over.

All these numbers are our own and not from a paper.

## When the two about time come

`crates/core/src/checks.rs` decides, from the steps and their real times. `crates/reporter/src/checks.rs` reads each command: whether it ran all tests or some,
whether they passed, and whether it could have changed a file. In doubt, no card comes.

**Wrap up**: at least 10 steps in at least 5 minutes that only looked, after tests that passed with its changes in.

- Nobody here knows whether the work is right, only that tests passed. So the message first asks for a part or a check that is missing, and only then to finish.
- A careful last look is git status, git diff, a build, a lint and the changed files again: 5 to 8 quick steps. So 10, and "It reads first" begins at 8.
  Both numbers have to be reached: ten quick steps cost nothing, and one long build is not a lot of looking.
- It starts anew with each changed file, each step that could change one, each failure and each news of an agent. If all tests failed, a part of them that passes
  is not enough. Nothing comes while its own list has more steps after the present one.
- [Termination Lag][lag] (2026): in runs that solved the task, a median of 35 to 37 % (Qwen3-Coder) and 54 to 60 % (Laguna-XS.2) of the steps came after the
  first correct patch, mostly checking and exploring, and in 1 to 8 % of cases they undid it. Only its abstract was read. The 10 and the 5 are our own, not from it.

**Only needed tests**: two runs of all tests of a minute or more, each after a change, and then a file changes again.

- The run before the first change does not count: it shows how things were. One run after the work is right, and with one fix it is two. The next change says
  that a third one will come, so by then over three minutes go into waiting.
- A run of only some tests starts the count anew: then it picks them by itself. So does a quick one that passes. Time in which the person was asked does not count.
- There are studies about running only the tests that a change can break, but none could be opened, so nothing here rests on them.

What cannot be seen: how "npm test | tail" went on another computer, because T3 Code does not give the output, and what a script such as "python x.py" changed.
Then "Wrap up" does not come. "Only needed tests" does not need to know how they went.

## What we leave out on purpose

- "Check your answer again" without anything to check it with. [It makes answers worse][selfcorrect].
- A check at the end of every task. Anthropic's guide says that its newer models then check too much. So it never comes first.
- Examples in the prompt for reasoning. [DeepSeek-R1][r1] got worse with them.

Many of these numbers were measured with older or other models, so they show the direction and not what a Claude of today gains.

## Why the tip is asked for with each prompt

What was said once, early in a long chat, loses its weight. Saying it again in each turn wins back 15 to 20 % of what long chats lose
([LLMs Get Lost in Multi-Turn Conversation][lost]). So the hook gives its two short lines with each prompt, not only with the first one.

[background]: https://code.claude.com/docs/en/interactive-mode
[bp]: https://code.claude.com/docs/en/best-practices
[prompt]: https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices
[context]: https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents
[long]: https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents
[harness]: https://www.anthropic.com/engineering/harness-design-long-running-apps
[lag]: https://arxiv.org/abs/2611.14960
[lost]: https://huggingface.co/papers/2505.06120
[selfcorrect]: https://huggingface.co/papers/2310.01798
[critic]: https://huggingface.co/papers/2305.11738
[debug]: https://huggingface.co/papers/2304.05128
[reflexion]: https://huggingface.co/papers/2303.11366
[ambig]: https://huggingface.co/papers/2502.13069
[middle]: https://huggingface.co/papers/2307.03172
[ds]: https://huggingface.co/papers/2511.22570
[r1]: https://huggingface.co/papers/2501.12948
[glm]: https://huggingface.co/papers/2602.15763
[qwen]: https://huggingface.co/papers/2603.00729
[qwen3]: https://huggingface.co/papers/2505.09388
