# wayfinder-tui

Visualization tools for local [Wayfinder](https://github.com/mattpocock/skills/blob/main/skills/engineering/wayfinder/SKILL.md) maps.

> ⚠️ **Warning: experimental.** This workspace is built heavily with LLMs
> (much of the code and docs are AI-generated). Expect rough edges, churn, and
> breaking changes, and review before relying on it.

## Binaries

- [**`wayfinder`**](crates/wayfinder-tui/): a live, animated terminal UI that browses the
  maps, tickets, and their blocking graph, auto-refreshing on file changes.
- [**`wayfinder-ls`**](crates/wayfinder-ls/): a one-shot text overview of each map.
- [**`wayfinder-html`**](crates/wayfinder-html/): a static-site generator that writes an
  `index.html` grid plus a per-map `tree.html` decision-tree board, with live-reload.

## Supporting crates

- [**`wayfinder-core`**](crates/wayfinder-core/): the shared domain model (maps, tickets,
  state, blocking graph); std-only, zero dependencies.
- [**`wayfinder-watch`**](crates/wayfinder-watch/): the shared filesystem-watch primitive
  used by both the TUI and the generator.
