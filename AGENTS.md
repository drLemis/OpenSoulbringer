## Branching

- Do all development work on the `dev` branch.
- Do not merge changes into `main` until the user explicitly commands a release merge.

## Subagents

Use subagents for independent research, exploration, and verification tasks.
Give each subagent a clear scope and the context it needs.
Run independent subagents in parallel when their work does not overlap.
Keep edits to shared files in the main agent, or give each subagent a separate file set.
The main agent checks all subagent output before it integrates, commits, or reports results.

## Original game runs

When you start the original game, run it in a window and with sound disabled.
Record the launcher or configuration settings that enforce these conditions.
Do not use fullscreen exclusive mode for agent-driven runs.

## Agent skills

### Issue tracker

Issues and specs live in GitHub Issues for `drLemis/OpenSoulbringer`. See `docs/agents/issue-tracker.md`.

### Domain docs

Single-context layout. See `docs/agents/domain.md`.
