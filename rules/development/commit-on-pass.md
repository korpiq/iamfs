# Rule: Commit Once Relevant Tests Pass

**When to apply:** After any code modification that has associated tests.

As soon as the tests relevant to the current change pass, create a commit. Do not accumulate multiple features or fixes in a single working tree before committing. This keeps history bisectable and each commit meaningful.

Pair with the test-first rule: write test → implement → tests pass → commit.
