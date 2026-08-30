# Rule: Test-First Development

**When to apply:** When implementing any feature or behaviour.

Write the test before the implementation. Preferably, each commit contains exactly one new test and the implementation that makes it pass — no more, no less. This keeps history bisectable and each change purposeful.

For this project, the acceptance tests in `tests/acceptance/` drive implementation of the FUSE layer. Add or enable one test at a time, implement until it passes, then commit.
