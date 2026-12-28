# Boosts

A boost is a short message that makes a Claude work better. The classroom shows the one that fits, and the person sends it with one click. Several can be
ticked, and then go out as one message with an empty line between them. A command such as `/compact` only goes out alone. Nothing is
sent by itself, and choosing one costs no tokens: `crates/core/src/boost.rs` works it out from the steps that were reported.
**Fan out agents** has its own colour.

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
| **Prove it works** | It is done and changed files, but ran no test after that | [Best practices][bp]: give Claude something it can run that says pass or fail. [CRITIC][critic]: feedback from tools helps, and most of it comes in 2 to 3 rounds. [Self-Debugging][debug]: running tests and explaining the code gives up to 12 % more |
| **Fresh eyes** | It is done, tested, and changed four files or more | [Harness design][harness]: agents praise their own work, a separate reviewer does not. [DeepSeekMath-V2][ds]: finding faults before handing in |
| **Stop and rethink** | The same thing goes wrong again and again | [Reflexion][reflexion]: writing down why it failed before the next try, 91 % instead of 80 % on HumanEval |
| **No shortcuts** | Tests fail again and again | [Prompting guide][prompt]: tests check a solution, they don't define it. [Qwen3-Coder-Next][qwen]: agents use shortcuts when they can |
| **Sum up, restart** | It stopped with a problem, and its memory is 60 % full | [LLMs Get Lost in Multi-Turn Conversation][lost]: 39 % worse in long chats on average. [Best practices][bp]: after two failed corrections, start anew with a better prompt |
| **Clear its head** | It is done and its memory is 85 % full | [Context engineering][context]. [GLM-5][glm]: much less accurate beyond 100,000 tokens. [Lost in the Middle][middle] |
| **Keep notes** | It works and its memory is 85 % full | [Long-running agents][long]: a file with the progress |
| **Step by step** | It stopped before its list was done | [Long-running agents][long]: one part at a time |
| **Ask me first** | It only reads and has changed nothing yet | [Ambig-SWE][ambig]: asking helps up to 74 % on unclear tasks, and models seldom ask by themselves |
| **Fan out agents** | Never first, but always in view | [Prompting guide][prompt]: steps that don't depend on each other can run at the same time. [Context engineering][context]: each subagent has a memory of its own |
| **Look, don't guess** | Never first | [Prompting guide][prompt]: never speak about code that was not opened |
| **Check my wishes** | Never first | [LLMs Get Lost in Multi-Turn Conversation][lost]: bringing all wishes together again at the end helps |
| **Use what's here** | It can't reach a server or misses a package | [Best practices][bp]: Claude learns a tool well from its own `--help`. The rest is our own: without the internet, the docs and the sources on the disk are what is left |
| **Think harder** | Never first | [Best practices][bp]. [Qwen3][qwen3]: more thinking for hard tasks, less for easy ones |

## What we leave out on purpose

- "Check your answer again" without anything to check it with. [It makes answers worse][selfcorrect].
- A check at the end of every task. Anthropic's guide says that its newer models then check too much. So it comes first only if no test has run.
- Examples in the prompt for reasoning. [DeepSeek-R1][r1] got worse with them.

Many of these numbers were measured with older or other models, so they show the direction and not what a Claude of today gains.

## Why the tip is asked for with each prompt

What was said once, early in a long chat, loses its weight. Saying it again in each turn wins back 15 to 20 % of what long chats lose
([LLMs Get Lost in Multi-Turn Conversation][lost]). So the hook gives its two short lines with each prompt, not only with the first one.

[bp]: https://code.claude.com/docs/en/best-practices
[prompt]: https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices
[context]: https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents
[long]: https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents
[harness]: https://www.anthropic.com/engineering/harness-design-long-running-apps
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
