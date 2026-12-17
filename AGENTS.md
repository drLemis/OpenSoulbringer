## Subagents

Use subagents for independent research, exploration, and verification tasks.
Give each subagent a clear scope and the context it needs.
Run independent subagents in parallel when their work does not overlap.
Keep edits to shared files in the main agent, or give each subagent a separate file set.
The main agent checks all subagent output before it integrates, commits, or reports results.

## Agent skills

### Issue tracker

Issues and specs live in GitHub Issues for `drLemis/OpenSoulbringer`. See `docs/agents/issue-tracker.md`.

### Domain docs

Single-context layout. See `docs/agents/domain.md`.
