# API reference of the Python modules (versions up to 1.9.2)

Version 2.0.0 is a Rust program, and the Python modules are gone. This folder held one page for each module, generated from the docstrings of that code. The pages are removed with the code. This page stays so that old links keep working.

Where to look now:

- [`docs/mcp_tools.md`](../mcp_tools.md): the server metadata and the input and output of the `interactive_feedback` tool.
- [`docs/configuration.md`](../configuration.md): every `config.toml` setting, with its default and when a change takes effect.
- [`docs/architecture.md`](../architecture.md): the parts of the program, the task flow and the runtime invariants.
- `cargo doc --workspace --no-deps --open`: the reference of the Rust crates, built from their doc comments.

The pages of version 1.9.2 are in the git history: `git show v1.9.2:docs/api/index.md`.

- Chinese version: [`docs/api.zh-CN/index.md`](../api.zh-CN/index.md)
