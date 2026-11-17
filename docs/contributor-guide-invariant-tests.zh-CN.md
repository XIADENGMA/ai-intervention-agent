# 贡献者指南：不变量测试

> **本文是什么。** 仓库里 `tests/test_*_invariant_*.py` 及相关护栏测试的
> 写法说明。添加容易静默腐烂的功能前、删除护栏测试前、或在 CI 报了一个
> 看起来不像运行时检查的测试时，请先读本文。

> **本文不是什么。** 通用测试入门。日常 pytest 习惯见 [`docs/workflow.md`](workflow.md)
> 与 `tests/` 下已有模块。

> **English version**: [`contributor-guide-invariant-tests.md`](contributor-guide-invariant-tests.md).

## 1. 什么是不变量测试

**不变量测试**断言代码库或其产物在重构后仍须满足的结构性属性。它不是行为
测试，不会拉起产品核对输出，而是对形态、连线或文档的契约。

当前树里锁定的三个例子：

- `docs/observability/grafana-dashboard*.json` 引用的每个 `aiia_*` 指标名都
  必须出现在 `src/ai_intervention_agent/web_ui_routes/system.py` 中；否则在
  Python 里改名会让 Grafana 面板悄悄失效。
- `src/ai_intervention_agent/static/js/state.js` 与
  `packages/vscode/webview-state.js` 必须字节一致。VS Code webview 不能导入
  `packages/vscode` 之外的文件，两份拷贝必须一起改。
- `scripts/smoke_test_r50.py` 的 `needed` 必须列出 `web_ui_routes/task.py` 里
  `SSEBusStatsSnapshot` TypedDict 的每个标量字段，生产烟雾测试才不会漏新 SSE 字段。

多数护栏测试毫秒级结束，每次重构和新同事上手都能省时间。

## 2. 何时该写

加功能前先问：

1. **正确性是否依赖多个文件同步？** 是则考虑护栏；若单一模块为真源，行为
   测试可能够用。
2. **评审能否可靠抓住这条规则？** 仪表盘 JSON 与 Python 的指标名对齐常漏；
   配置里「正整数」这类约束多半能抓住。
3. **功能会不会比你活得更久？** 写护栏，避免下一位贡献者无意拆掉规则。
4. **失败是否静默？** Grafana 空白、陈旧 minify 资源多属静默；启动即崩较
   喧嚣，普通 CI 已能覆盖。
5. **失败代价是否高于写测试？** 半小时护栏常能省下数小时排障与用户可见故障。

## 3. 五种常见模式

`tests/` 里的护栏大致落在五类。选最接近的一类，写新文件前先看同类用例。

### 模式 A（静态字符串或源锚点）

**场景：** 禁止或要求某子串，或把文件锚到固定片段。

**例子：** `tests/test_notification_manager_console_noise_invariant_r216.py`
要求 `notification-manager.js` 里不出现 `console.log(`（生产环境用
`console.debug(`）。

```python
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TARGET = REPO_ROOT / "src" / "..." / "your_file.js"


def test_no_console_log_calls() -> None:
    source = TARGET.read_text(encoding="utf-8")
    count = source.count("console.log(")
    assert count == 0, (
        f"{TARGET.name} 含 {count} 次 console.log(...); "
        "生产环境应改用 console.debug(...)。"
    )
```

若注释或字符串字面量造成误报、需要精确计数调用点、或要成对调用（每次 X
必有 Y），改用模式 B。

### 模式 B（AST 调用点枚举）

**场景：** 在结构层面计数或约束调用。

**例子：** `tests/test_sse_event_schemas_r198.py` 遍历 `src/ai_intervention_agent/**/*.py`，
`ast.parse` 后收集 `_sse_bus.emit("<literal>", ...)`，要求每个 literal 都在
`sse_event_schemas.py` 的 `EVENT_SCHEMAS` 中。

```python
import ast
from pathlib import Path

def _emit_event_types(path: Path) -> set[str]:
    tree = ast.parse(path.read_text(encoding="utf-8"))
    found: set[str] = set()
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and node.func.attr == "emit"
            and node.args
            and isinstance(node.args[0], ast.Constant)
            and isinstance(node.args[0].value, str)
        ):
            found.add(node.args[0].value)
    return found
```

AST 会忽略注释里的 `"emit"` 和无关标识符；正则做不到这一点。

### 模式 C（JSON 或 YAML 结构）

**场景：** 锁定随仓库发布的配置或数据文件。

**例子：** `tests/test_grafana_dashboard_invariant_r220.py` 读取
`docs/observability/grafana-dashboard.json`，检查 schema 版本、稳定 `uid`、
面板数量、标题唯一，以及 `system.py` 中是否存在各 `aiia_*` 指标。

```python
import json
from pathlib import Path

DASHBOARD = Path(__file__).resolve().parent.parent / "docs" / "..."


def test_dashboard_structure() -> None:
    data = json.loads(DASHBOARD.read_text(encoding="utf-8"))
    panels = data.get("panels") or []
    assert len(panels) == 7, (
        f"面板数漂移: 期望 7, 实际 {len(panels)}。"
        "若有意调整面板，请同步更新期望值。"
    )
    titles = [p.get("title") for p in panels]
    assert len(titles) == len(set(titles)), "重复的面板标题"
```

锁定数量时，在断言信息里说明如何更新期望值。

### 模式 D（locale 平价）

**场景：** `en.json`、`zh-CN.json` 及其他 locale 须对齐。

**例子：** `tests/test_i18n_locale_key_parity.py` 比较 Web UI 各 locale 和 VS Code 镜像的
key 集合、叶子类型与 `{{placeholder}}` 名称。
`tests/test_feat_i18n_untranslated_keys_audit_r350.py` 查的是另一件事：在比例
上限内标记仍与英文相同的 zh-CN 字符串。

```python
import json
from pathlib import Path

LOCALES = Path(__file__).resolve().parent.parent / "src" / "..." / "static" / "locales"


def test_bilingual_key_parity() -> None:
    en = json.loads((LOCALES / "en.json").read_text())
    zh = json.loads((LOCALES / "zh-CN.json").read_text())

    def flatten(prefix: str, obj: dict) -> dict[str, str]:
        result: dict[str, str] = {}
        for k, v in obj.items():
            full_key = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                result.update(flatten(full_key, v))
            elif isinstance(v, str):
                result[full_key] = v
        return result

    en_keys = flatten("", en)
    zh_keys = flatten("", zh)
    missing_in_zh = set(en_keys) - set(zh_keys)
    assert not missing_in_zh, f"zh-CN 缺少 key: {sorted(missing_in_zh)}"
```

新增 key 后若动到文案，按需运行 `uv run python scripts/gen_pseudo_locale.py`
更新伪 locale。

### 模式 E（跨文件字节平价）

**场景：** 两条路径必须字节相同（Web UI 与 VS Code webview）。

**例子：** `tests/test_state_machine.py` 中
`TestJsSync.test_two_js_files_are_byte_identical` 对比 `state.js` 与
`webview-state.js`。

```python
import hashlib
from pathlib import Path

TWIN_A = Path(__file__).resolve().parent.parent / "src" / "..."
TWIN_B = Path(__file__).resolve().parent.parent / "packages" / "..."


def test_twins_are_byte_identical() -> None:
    a_hash = hashlib.sha256(TWIN_A.read_bytes()).hexdigest()
    b_hash = hashlib.sha256(TWIN_B.read_bytes()).hexdigest()
    assert a_hash == b_hash, (
        f"{TWIN_A.name} 与 {TWIN_B.name} 已分叉。"
        "请在两份拷贝同步修改；webview 无法导入 packages/vscode 之外文件。"
    )
```

## 4. 应该回避的反模式

- 不要重复行为测试。运行时测试已能在 handler 损坏时失败，就不必再写
  `test_handler_function_exists`。
- 不要锁定必然增长的计数（例如工具数量）。集合允许扩展时用 `>=` 或合理区间。
- 不要在三十个测试里各解析同一棵树；用模块级缓存或 `setUpModule`。
- 不要留下没有模块 docstring 的护栏；应写清防什么漂移、如何修复常见失败。
- 不要把生产专属数据拉进不变量测试；那些放在 `scripts/smoke_test_*.py` 或
  独立集成任务里。

## 5. 工作流

1. 用 §2 判断是否需要护栏。
2. 在 §3 选最接近的模式，以同类文件为模板。
3. 在相关测试旁新增 `tests/test_<feature>_….py`，与同目录命名风格一致。
4. 模块 docstring 写清阻断的漂移、涉及的文件、典型修复步骤。
5. 优先使用 `unittest.TestCase`，与邻近模块一致。
6. 在干净树上运行 `uv run pytest path/to/your/test_file.py`。
7. 故意破坏规则一次，确认报错能指导修改；信息含糊就先改文案再合并。
8. 与所保护的功能一同合并；若对用户可见，在 `CHANGELOG.md` 中简述。

## 6. 不变量测试地图

下表按家族抽样 `tests/` 下的护栏。树里还有更多用例，可按主题名搜索。只有
新家族或新模式才需要往表中加一行。

### 源文件与字符串检查

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_notification_manager_console_noise_invariant_r216.py` | `notification-manager.js` 不含 `console.log(`，并保留至少 20 处 `console.debug(`。 |
| `tests/test_static_js_console_log_demotion_invariant_r217.py` | 所列项目 JS 文件保持 `console.log(` 为零。 |

### AST 调用点检查

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_sse_event_schemas_r198.py` | 每个 `_sse_bus.emit` 的字面量都登记在 `EVENT_SCHEMAS` 中。 |

### JSON 与 YAML 结构

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_grafana_dashboard_invariant_r220.py` | 概览 Grafana JSON 与 `system.py` 指标名及布局规则一致。 |

### Locale 平价

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_feat_i18n_untranslated_keys_audit_r350.py` | 未翻译的 zh-CN 字符串控制在配置的比例上限内。 |
| `tests/test_i18n_locale_key_parity.py` | 各 Web UI locale 与 VS Code 镜像的 key、叶子类型和 `{{placeholder}}` 名称都与 `en.json` 一致。 |

### 跨文件平价

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_smoke_test_r50_field_drift_invariant_r215.py` | `smoke_test_r50.py` 的 `needed` 与 `SSEBusStatsSnapshot` 的标量字段一致。 |
| `tests/test_state_machine.py` | Web UI `state.js` 与 VS Code `webview-state.js` 字节一致。 |

### 文档事实

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_documented_commands_and_endpoints_exist_r872.py` | 文档里写到的 `npm run` 脚本、HTTP 路由、环境变量和 `localStorage` 键，在仓库中都存在。 |
| `tests/test_links_into_the_repo_resolve_r1091.py` | 代码、模板和线上 API 文档里指向本仓库的 `github.com/.../blob/main/...` 绝对链接，都指向真实存在的文件和标题。 |
| `tests/test_markdown_anchor_links_resolve_r910.py` | 文内 `#fragment` 链接能解析到标题 slug。 |
| `tests/test_references_into_the_code_resolve_r1088.py` | 文档反引号中的仓库路径在树中存在，页面和注释里也没有源码行号引用。 |
| `tests/test_docs_say_what_the_code_does.py` | 文档中写明的默认值、路由、步骤与命令和代码一致。 |
| `tests/test_outward_text_uses_american_spelling.py` | 文档、模板、脚本与 Python 源码统一使用美式拼写。 |
| `tests/test_the_screens_use_one_vocabulary.py` | locale 文本里没有停用的词，`docs/product.md` 和 `docs/product.zh-CN.md` 里的设置界面名称和界面一致。 |

### 构建产物

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_static_precompress_production_invariant_r213.py` | 发布的静态文件配有匹配的 `.gz` 与 `.br` 副本。 |
| `tests/test_build_artifact_freshness_matrix_invariant_r246.py` | 生成物新鲜度 hook 仍注册在 pre-commit 配置中。 |
| `tests/test_i18n_pseudo_locale.py` | 生成的伪 locale 输出满足检查器期望。 |

### 安全与隐私

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_tool_definition_is_for_the_model_r873.py` | MCP 工具描述面向模型可读，而非仅面向运维。 |
| `tests/test_log_lines_carry_lengths_not_text_r832.py` | 日志记录载荷长度而非原始用户文本。 |

### 无障碍与对比度

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_decorative_svgs_aria_hidden_invariant_r230.py` | `web_ui.html` 中装饰性 SVG 同时带 `aria-hidden="true"` 和 `focusable="false"`。 |
| `tests/test_white_text_contrast_everywhere_r983.py` | 不透明背景上的白字在两套主题下都满足 WCAG AA（4.5:1）。 |

### 运行时与 HTTP 契约

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_stale_precompressed_fallback_r710.py` | 源文件较新时不提供陈旧的 `.br` 或 `.gz` 副本。 |
| `tests/test_forced_colors_r1103.py` | `forced-colors` 媒体查询下核心 UI 仍可使用。 |
| `tests/test_i18n_dynamic_content_guard_r709.py` | `translateDOM` 不会覆盖 JS 写入的文字（任务提示、占位符、状态行）。 |

### 元（本文）

| 测试文件 | 锁定内容 |
| --- | --- |
| `tests/test_invariant_test_guide_catalogue_r227.py` | 本文目录中的测试路径存在且中英一致。 |
| `tests/test_feat_contributor_guide_bilingual_parity_r400.py` | 中英文指南章节结构保持对齐。 |

## 7. 进一步阅读

- [`docs/architecture.md`](architecture.md)：组件、队列与扩展边界。
- [`docs/workflow.md`](workflow.md)：本地开发、pytest 布局与评审习惯。
- [`docs/release-recovery.md`](release-recovery.md) 与
  [`docs/release-checklist.md`](release-checklist.md)：发布步骤及众多护栏所自动化的环节。
- [`docs/configuration.md`](configuration.md)：配置文件与环境变量。
- [`docs/i18n.md`](i18n.md)：locale 文件、ICU 消息与伪 locale 生成。
- [`docs/mcp_tools.md`](mcp_tools.md)：向客户端暴露的 MCP 能力。
- [`docs/performance.md`](performance.md)：静态资源、缓存与测量说明。
- [`docs/security/dependency-audit.md`](security/dependency-audit.md)：第三方依赖审计流程。
- [`docs/troubleshooting.md`](troubleshooting.md)：常见故障与处理办法。
