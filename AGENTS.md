# Feature workflow

- Work each feature in its own git worktree and branch.
- Follow [CONTRIBUTING.md](CONTRIBUTING.md) and add or update unit tests for the feature.
- Keep docs free of duplication: state each fact in one place and link to it from the others.
- The quality gates in [CONTRIBUTING.md](CONTRIBUTING.md#development-setup) must pass.
- Run the feature against the synthetic fixture to confirm it works; the user runs any command that contacts Snowflake.
- If a feature cannot be verified, say so in the PR and do not claim it works.
- Rebase on `main`, then commit, push and open a GitHub PR listing the commands run and their results.
