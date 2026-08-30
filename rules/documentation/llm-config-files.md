# Rule: Keep Project Notes in Common Files, Not LLM Config Files

**When to apply:** When deciding where to record any project information — architecture, conventions, commands, rules, decisions.

Notes about this project that are not specific to a particular LLM's behavior belong in common files (`rules/`, `docs/`, `README.md`) where humans and all kinds of agents can benefit from them.

LLM-specific config files (e.g. `CLAUDE.md`) should contain only behavioral instructions targeted at that specific tool — for example, how it should prioritize or interpret project conventions. General project knowledge does not belong there.

When in doubt, ask: would a human developer or a different AI agent benefit from this information? If yes, put it in a common file.
