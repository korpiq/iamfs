# Rule: Refactor After, Not During

**When to apply:** After a test passes and is committed.

Once a feature is working and committed, look at the code for duplication, poor naming, or unnecessary complexity and clean it up in a separate commit. Do not refactor in the same commit as a feature — it conflates two changes and makes the history harder to read.

The goal is code that is minimal and readable. If adding a feature leaves the code clean already, no refactoring commit is needed.
