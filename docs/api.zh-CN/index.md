# Python 模块的 API 文档（1.9.2 及更早版本）

2.0.0 版本的程序用 Rust 写成，Python 模块已经删除。这个目录原来为每个模块放一页，由模块的 docstring 生成。页面随代码一起删除；本页保留下来，是为了让旧链接继续有效。

现在请看：

- [`docs/mcp_tools.zh-CN.md`](../mcp_tools.zh-CN.md)：服务端元数据，以及工具 `interactive_feedback` 的输入与输出。
- [`docs/configuration.zh-CN.md`](../configuration.zh-CN.md)：`config.toml` 的每一项设置、默认值，以及改动何时生效。
- [`docs/architecture.zh-CN.md`](../architecture.zh-CN.md)：程序的组成、任务流程和运行期不变量。
- `cargo doc --workspace --no-deps --open`：由 Rust crate 的文档注释生成的参考。

1.9.2 的页面留在 git 历史里：`git show v1.9.2:docs/api.zh-CN/index.md`。

- English version: [`docs/api/index.md`](../api/index.md)
