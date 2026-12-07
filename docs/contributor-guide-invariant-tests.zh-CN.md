# 贡献者指南：不变量测试

> **本文是什么。** 说明本仓库的各类测试，以及那些在行为测试发现不了破坏时仍守住某条属性的
> 护栏测试。添加容易静默腐烂的功能前、删除护栏测试前、或在 CI 报了一个看起来不像运行时检查的
> 测试时，请先读本文。

> **本文不是什么。** 通用测试入门。日常要跑的命令见 [`docs/workflow.md`](workflow.md)。

> **English version**: [`contributor-guide-invariant-tests.md`](contributor-guide-invariant-tests.md).

## 1. 什么是不变量测试

**不变量测试**断言代码或其产物在重构后仍须满足的属性。它不只是拉起产品核对输出，而是对形态、
连线、录制好的应答或文档的契约。

当前树里锁定的三个例子：

- `xtask/src/e2e.rs` 在 `TARGETS` 里列出端到端测试文件。那里有一个单元测试：列表与
  `crates/ai-intervention-agent/tests/` 下的 `e2e_*.rs` 不一致就失败，新增的故事不会被
  `cargo xtask e2e` 漏掉。
- `contract/golden/` 保存 Python oracle 对每个录制请求给出的应答。Rust 二进制的状态码、头或正文
  与之不同时，`cargo xtask contract verify` 失败。
- `tests/test_i18n_locale_key_parity.py`：某个 locale 缺了 `en.json` 里的 key、叶子类型不同或
  `{{placeholder}}` 名不同就失败。缺 key 在用户切到那种语言之前不会有任何报错。

本仓库有五类测试，第 3 节每类对应一个模式。

| 类别 | 运行方式 | 所在位置 |
| --- | --- | --- |
| A. Rust 测试 | `cargo test --workspace` | `crates/*/src/` 与 `xtask/src/` 里的 `#[cfg(test)]` 模块，以及 `crates/ai-intervention-agent/tests/` |
| B. 契约场景 | `cargo xtask contract verify`、`cargo xtask contract mcp-verify` | `contract/scenarios/`、`contract/mcp/`、`contract/golden/` |
| C. 端到端故事 | `cargo xtask e2e` | `crates/ai-intervention-agent/tests/e2e_*.rs` |
| D. 浏览器脚本 | `tools/browser/run-all.sh` | `tools/browser/` |
| E. Pytest 护栏 | `uv run pytest -q` | `tests/` |

## 2. 何时该写

加功能前先问：

1. **正确性是否依赖多个文件同步？** 是则考虑护栏；若单一模块为真源，行为测试可能够用。
2. **评审能否可靠抓住这条规则？** locale 文件之间的 key 对齐常漏；配置里「正整数」这类约束多半
   能抓住。
3. **功能会不会比你活得更久？** 写护栏，避免下一位贡献者无意拆掉规则。
4. **失败是否静默？** 某种语言缺 key、样式表的 `.min.css` 副本过期都属静默；启动即崩较喧嚣，
   普通测试已能覆盖。
5. **失败代价是否高于写测试？** 半小时护栏常能省下数小时排障与用户可见故障。

## 3. 五种常见模式

本仓库的测试大致落在五类。选最接近的一类，写新文件前先看同类用例。

### 模式 A（Rust 测试）

**场景：** Rust 代码的行为或结构。

**放在哪里：**

- 改动文件末尾的 `#[cfg(test)] mod tests` 覆盖一个函数或一个模块。
- 文件 `crates/ai-intervention-agent/tests/<family>_<topic>.rs` 覆盖经过路由、进程或磁盘文件的
  应答。Cargo 把每个这样的文件编成独立的测试二进制。几个文件共用的辅助代码放在它们旁边的目录里，
  例如 `tests/common/`，文件用 `mod common;` 引入。
- 文件 `vectors_<name>.rs` 重放 `contract/vectors/` 里录下的某个 Python 函数的输入与输出。
  `tools/golden/vectors/` 里的录制脚本会导入 Python 产品，Python 产品移除后无法运行。已有的
  录制文件保留。

**例子：** `xtask/src/e2e.rs` 里的 `the_list_of_targets_is_the_set_of_e2e_test_files` 把一个列表
锁在一个目录上。

```rust
#[test]
fn the_list_of_targets_is_the_set_of_e2e_test_files() -> Result<()> {
    let layout = Layout::discover()?;
    let dir = layout.root.join("crates/ai-intervention-agent/tests");
    let mut on_disk: Vec<String> = fs::read_dir(&dir)
        .with_context(|| dir.display().to_string())?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .filter(|stem| stem.starts_with("e2e_"))
        .collect();
    on_disk.sort();
    assert_eq!(on_disk, TARGETS);
    Ok(())
}
```

跑单个测试用 `cargo test -p xtask the_list_of_targets`，跑单个测试文件用
`cargo test -p ai-intervention-agent --test static_routes`。

### 模式 B（契约场景）

**场景：** 一个 HTTP 路由或一次 MCP 工具调用的应答就是契约，细到状态码、头和正文。

**例子：** `contract/scenarios/health.json` 发一个请求。

```json
{
  "name": "health",
  "about": "GET /api/health answers 200 with the status and the version.",
  "steps": [
    { "op": "request", "id": "health", "path": "/api/health" }
  ]
}
```

- `cargo xtask contract record health` 对 Python oracle 运行该场景，并把应答写入
  `contract/golden/health.json`。
- `cargo xtask contract verify health` 启动 Rust 二进制，发出同样的请求，把每个应答与 golden
  对比。`verify` 后面的词用来挑场景：名字含其中任一个词的场景才会运行。`--verbose` 会连 pending
  场景的差异一起显示。
- MCP 场景放在 `contract/mcp/`，对应 `mcp-record` 与 `mcp-verify`。
- `contract/pending.txt` 列出 Rust 服务端仍可能失败的场景。场景一旦通过，就必须从中删掉。

`record` 与 `mcp-record` 需要 Python oracle，Python 产品移除后无法运行。已录制的文件保留，作为
契约。之后的新行为要写 Rust 测试（模式 A）或端到端故事（模式 C）。

### 模式 C（端到端故事）

**场景：** 两侧都是真实二进制。一个客户端启动它，测试扮演用户，结果要对整套系统成立。

**放在哪里：** `crates/ai-intervention-agent/tests/` 里的 `e2e_session.rs`、`e2e_state.rs` 与
`e2e_stories.rs`，辅助装置在 `e2e_support/`。

- `e2e_session.rs` 用 MCP 客户端驱动二进制，经 HTTP 回答任务，并把每个结果与对应 `mcp_call_*`
  场景的 golden 对比。
- `e2e_state.rs` 覆盖重启、强杀和编辑配置文件之后留下什么。
- `e2e_stories.rs` 覆盖启动锁、租约、较旧的 Web UI，以及中途退出的 Web UI。
- 每个故事往报告里写一行。`cargo xtask e2e` 把这些行打印成表，列出各故事的结果（`pass`、
  `FAIL` 或 `skip`）。机器跑不了的故事会跳过，备注写明原因。
- 这些文件带 `#![cfg(unix)]`，只在 Unix 上运行。
- 新增的 `e2e_<topic>.rs` 文件必须加进 `xtask/src/e2e.rs` 的 `TARGETS`。忘了加，模式 A 的那个
  测试就会失败。

`cargo test --workspace` 也会跑这些测试。`cargo xtask e2e` 先构建二进制，构建错误就不会被
误当成故事失败。

```sh
cargo xtask e2e session --jobs 2
```

`e2e` 后面的词用来挑测试：名字含其中任一个词的测试才会运行。`--jobs` 设定同一文件里同时跑几个
测试（默认 4）。

### 模式 D（浏览器脚本）

**场景：** 真实浏览器里的页面：文字、焦点、主题、语言、service worker。

**放在哪里：** `tools/browser/`，页面的每个切片一个 `.mjs` 脚本。脚本为每项检查打印一行
`[engine] row pass|FAIL  name (detail)`，最后一行是 `N of M checks pass`。

```sh
tools/browser/run-all.sh --engines chromium --only s11_story
```

`run-all.sh` 在每个引擎里依次运行全部脚本，先 Chromium，后 WebKit，并为每个脚本打印一行。
`--only` 与 `--skip` 按名字挑脚本。脚本需要 Playwright 和已构建的页面，前置条件见
[`tools/ui-dev/README.md`](../tools/ui-dev/README.md)。

除 `s11_story.mjs` 外，每个脚本都会启动 Python oracle 作为参照页面，所以 Python 产品移除后这些
脚本无法运行。改成启动 Rust 服务端的重写推迟。

### 模式 E（pytest 护栏）

**场景：** Rust 构建不读的文件所具备的属性：样式表、页面模板、service worker、locale 文件、
Markdown 页面、脚本和 VS Code 扩展。`tests/` 里放的是保留下来的文件的护栏。

**例子：** `tests/test_i18n_locale_key_parity.py` 比较各 locale 的 key 集合、叶子类型和
`{{placeholder}}` 名。`tests/test_countdown_ring_has_no_dashoffset_transition_r889.py` 读两份
样式表。`tests/test_docs_links_no_rot.py` 顺着 Markdown 页面里的链接走。

```python
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"


def test_no_rule_transitions_the_ring_offset() -> None:
    css = MAIN_CSS.read_text(encoding="utf-8")
    assert "transition: stroke-dashoffset" not in css, (
        "The page writes stroke-dashoffset once a second. A transition on it makes the "
        "browser restyle the page many times a second. Transition the stroke color only."
    )
```

子串检查是最简单的护栏。注释或字符串字面量造成误报、或需要精确计数时，改用解析器：JSON 用
`json`，Python 用 `ast`，CSS 用一个小的规则解析器，环形倒计时的测试就是这么做的。

新增或修改 locale key 之后，重新生成 pseudo locale：
`uv run python scripts/gen_pseudo_locale.py`。

## 4. 应该回避的反模式

- 不要重复行为测试。运行时测试已能在 handler 损坏时失败，就不必再写「handler 存在」的护栏。
- 不要锁定必然增长的计数，例如场景或工具的数量。集合允许扩展时用 `>=` 或合理区间。
- 不要为让失败消失而改 golden 文件。只有契约有意改变时 golden 才变，提交说明里写清原因。
- 不要在三十个测试里各扫描一遍同样的内容。只扫一次并共享结果：Rust 用 `OnceLock`，pytest 用
  模块级常量或 fixture。
- 不要留下没有模块注释或 docstring 的护栏；应写清防什么漂移、如何修复常见失败。
- 不要把生产专属数据拉进护栏；那些放在脚本或独立任务里。

## 5. 工作流

1. 用 §2 判断是否需要护栏。
2. 在 §3 选最接近的模式，以同类文件为模板。
3. 放好测试。Rust 测试放进你改动的文件，或放进
   `crates/ai-intervention-agent/tests/<family>_<topic>.rs`。pytest 护栏放进
   `tests/test_<feature>_….py`，挨着相关测试，并与该目录的命名风格一致。
4. 开头写模块注释（Rust 用 `//!`，Python 用 docstring）：阻断什么漂移、涉及哪些文件、典型失败怎么修。
5. 先单独跑新测试：`cargo test -p ai-intervention-agent --test <name>` 或
   `uv run pytest path/to/test_file.py`。再在干净的树上跑整套：`cargo test --workspace` 或
   `uv run pytest -q`。
6. 故意破坏规则一次，确认报错能指导修改；信息含糊就先改文案再合并。
7. 改了 Rust 代码，还要跑 `cargo fmt --all --check` 与
   `cargo clippy --workspace --all-targets -- -D warnings`。CI 两个都跑。CI 还会为 wasm32 检查
   页面 crate，并以“警告即失败”构建本机目标和 wasm32 目标的文档。`make ci` 也跑这三条命令，命令
   列在 [`workflow.zh-CN.md`](workflow.zh-CN.md)。
8. 与所保护的功能一同合并；若对用户可见，在 `CHANGELOG.md` 中简述。

## 6. 不变量测试地图

下表按家族抽样列出护栏。树里还有更多用例，可按主题名搜索。只有新家族或新模式才需要往表中加一行。

### Rust 与端到端检查

| 位置 | 锁定内容 |
| --- | --- |
| `xtask/src/e2e.rs` | 端到端目标列表等于 `e2e_*.rs` 文件的集合。 |
| `crates/ai-intervention-agent/tests/vectors_*.rs` | 每个 Rust 函数对录制的输入给出录制的输出。 |
| `crates/ai-intervention-agent/tests/e2e_*.rs` | 二进制作为 MCP 服务端和 Web UI 时，会话、状态与租约保持不变。 |

### 契约重放

| 位置 | 锁定内容 |
| --- | --- |
| `contract/scenarios/` 与 `contract/golden/` | Rust 二进制对每个 HTTP 场景给出录制的应答。 |
| `contract/mcp/` | Rust 二进制对每个 MCP 场景给出录制的应答，工具列表与录制的一致。 |

### 源文件与标记检查

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_countdown_ring_has_no_dashoffset_transition_r889.py` | 样式表里的倒计时圈只对描边颜色做过渡，不对虚线偏移做过渡。 |
| `tests/test_decorative_svgs_aria_hidden_invariant_r230.py` | `web_ui.html` 里的装饰性 SVG 带 `aria-hidden="true"` 与 `focusable="false"`。 |
| `tests/test_dialog_aria_compliance_invariant_r237.py` | 每个 `role="dialog"` 的模态框都带对话框该有的 ARIA 属性。 |

### Locale 对齐

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_feat_i18n_untranslated_keys_audit_r350.py` | 未翻译的 zh-CN 字符串占比不超过配置的上限。 |
| `tests/test_i18n_locale_key_parity.py` | 每个 Web UI locale 和 VS Code 镜像在 key、叶子类型与 `{{placeholder}}` 名上都与 `en.json` 一致。 |
| `tests/test_i18n_pseudo_locale.py` | pseudo locale 是最新的，形状与 `en.json` 一致，每个字符串都被包住，`{{placeholder}}` 名不变。 |

### 文档事实

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_documented_commands_and_endpoints_exist_r872.py` | 文档里写的 `npm run` 脚本、HTTP 路由、环境变量与 `localStorage` key 在仓库里都存在。 |
| `tests/test_links_into_the_repo_resolve_r1091.py` | 绝对的 `github.com/.../blob/main/...` 链接指向真实的文件与标题。 |
| `tests/test_markdown_anchor_links_resolve_r910.py` | 文内 `#fragment` 链接都能解析到标题 slug。 |
| `tests/test_references_into_the_code_resolve_r1088.py` | 文档里反引号包住的仓库路径在树里存在，页面与注释都不引用源码行号。 |
| `tests/test_docs_say_what_the_code_does.py` | 文档里写的默认值、路由、步骤与命令与代码一致。 |
| `tests/test_the_screens_use_one_vocabulary.py` | 没有 locale 文本使用已弃用的词，`docs/product.md` 与 `docs/product.zh-CN.md` 按界面上的写法称呼各设置屏。 |

### 构建产物

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_static_precompress_production_invariant_r213.py` | 随包发布的静态文件都有对应的 `.gz` 与 `.br` 副本。 |
| `tests/test_build_artifact_freshness_matrix_invariant_r246.py` | 生成器的新鲜度钩子一直登记在 pre-commit 配置里。 |
| `tests/test_grafana_dashboard_invariant_r220.py` | 概览 Grafana JSON 只用服务端暴露的指标名，并保持布局规则。 |

### 无障碍与对比度

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_white_text_contrast_everywhere_r983.py` | 任何不透明背景上的白色文字，在两种主题下都满足 WCAG AA（4.5:1）。 |
| `tests/test_forced_colors_r1103.py` | 核心界面在 `forced-colors` 媒体查询下仍然可用。 |

### 元测试（本指南）

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_invariant_test_guide_catalogue_r227.py` | 本指南目录里的路径都存在，且两种语言一致。 |
| `tests/test_feat_contributor_guide_bilingual_parity_r400.py` | 中英文指南保持章节对齐。 |

## 7. 进一步阅读

- [`docs/architecture.md`](architecture.md)：组件、队列与扩展边界。
- [`docs/workflow.md`](workflow.md)：本地检查、页面构建与发布步骤。
- [`docs/release-recovery.md`](release-recovery.md) 与
  [`docs/release-checklist.md`](release-checklist.md)：许多护栏所自动化的发布步骤。
- [`docs/configuration.md`](configuration.md)：配置文件与环境变量。
- [`docs/i18n.md`](i18n.md)：locale 文件、ICU 消息与 pseudo-locale 生成。
- [`docs/mcp_tools.md`](mcp_tools.md)：对客户端暴露的 MCP 接口。
- [`docs/performance.md`](performance.md)：启动时间、内存、路由耗时与页面体积。
- [`docs/security/dependency-audit.md`](security/dependency-audit.md)：第三方依赖审计流程。
- [`docs/troubleshooting.md`](troubleshooting.md)：常见故障与处理办法。
