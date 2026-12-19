"""提交说明里的 AI 署名清理：``commit-msg`` 钩子，外加历史审计。

背景
----

Claude Code、Cursor、Codex、Copilot CLI、aider 等编码代理会在提交说明末尾追加
``Co-authored-by: <代理名> <邮箱>``。GitHub 按这些 trailer 把代理列进仓库的
Contributors。本仓库不要 AI 代理出现在 Contributors 里，所以在提交这一步就把它们去掉。

三种用法（只用标准库，Python 3.8 以上；pre-commit 把 ``commit-msg`` 文件路径当参数传入）：

1. ``strip_ai_coauthors.py MSGFILE``：``commit-msg`` 钩子。删掉说明里 AI 代理的
   ``Co-authored-by`` 行（在 stderr 说明删了哪几行），并拒绝作者或提交者本身就是
   AI 代理的提交（这种提交改不了说明，只能改 ``user.name`` / ``user.email``）。
2. ``strip_ai_coauthors.py --scan [RANGE | --all]``：审计，列出带 AI 署名的提交，有则退出 1。
   不带参数时只查「还没推到任何远端」的提交，所以也挂在 ``pre-push``：
   用 ``--no-verify``、libgit2 之类绕过 ``commit-msg`` 的提交在推出去之前还会被拦一次。
   CI 的 ``tools`` job 与 ``make ci`` 跑 ``--scan HEAD``，在服务器上查整条历史。
3. ``strip_ai_coauthors.py --amend-head``：只清理 HEAD 的说明。
   修一串未推送的提交：``git rebase <base> --exec 'python3 scripts/strip_ai_coauthors.py --amend-head'``。

范围
----

* 只认 ``Co-authored-by``：只有它会让 GitHub 记 Contributor。``Made-with:``、``Assisted-by:``、
  ``Generated-by:`` 这类 trailer 不动。
* 只认 AI 代理。Dependabot、GitHub Actions 等自动化机器人不是 AI，真人（哪怕叫 Claude）也不动。
* 只删「顶格」的行；缩进或引用的示例文字不动。
* 本机钩子是第一层：``git push --no-verify`` 与 GitHub 网页上「应用建议」「Squash and merge」
  生成的提交不经过它们。CI 的 ``tools`` job 用 ``--scan HEAD`` 在服务器上把整条历史再查一遍，
  这样的提交会让它变红。

判定
----

一条署名 ``Name <email>`` 在下面任一条件成立时算 AI 代理（表在 ``AGENTS``）：

1. 邮箱是某个代理的专用邮箱，如 ``noreply@anthropic.com``、``cursoragent@cursor.com``、
   GitHub 机器人的 ``<id>+<login>[bot]@users.noreply.github.com``；
2. 名字以某个代理的名字开头，并且邮箱缺失、属于该厂商的域名，或本地部分是 ``noreply`` 一类。
   工具换了邮箱也能认出来；同名的真人用自己的邮箱，不会被误伤。
3. 名字本身是以 ``-agent`` 结尾的账号名（``multica-agent``、``docs-agent[bot]``），或带 aider 的
   ``(aider)`` 后缀：不看邮箱。

依据（2026-12）：仓库历史里的 ``Cursor``，GitHub 提交搜索里各家代理的真实署名（Claude、Cursor、
Perplexity、Manus、Hermes Agent、Continue、Qoder、CodeBuddy、Zed、Amazon Q、Ona、Letta Code、v0、Greptile 等），
Copilot CLI 与 VS Code Copilot（vscode#314311）、aider、Warp Oz、Qwen Code、Codex 的 git-attribution
扩展、Antigravity CLI（antigravity-cli#230）的公开 issue / PR / 文档。GitHub 按邮箱认人：
trailer 里的邮箱是某个账号的已验证邮箱，这个账号就进 Contributors（本仓库的实例：
``cursoragent@cursor.com`` 让 ``github.com/cursoragent`` 进了 Contributors；``github.com/claude``、
``github.com/codex`` 同样是 AI 厂商自己的账号）。邮箱绑着别人账号的（``antigravity@google.com``）更糟：
它把一个无关的个人账号列成共同作者。
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from collections.abc import Sequence
from typing import NamedTuple


class Agent(NamedTuple):
    """一个 AI 编码代理：名字（正则，匹配开头）、厂商域名、专用邮箱（正则，匹配整个邮箱）。"""

    tool: str
    names: str
    domains: tuple[str, ...] = ()
    mailboxes: tuple[str, ...] = ()


#: GitHub 机器人邮箱：``<数字 id>+<登录名>[bot]@users.noreply.github.com``，前缀和 ``[bot]`` 都可有可无。
_BOT = r"(?:\d+\+)?{}(?:\[bot\])?@users\.noreply\.github\.com"

#: 已确认的样本在注释里写了出处；其余是按厂商域名与已知登录名列的，宁可漏判也不误判真人。
AGENTS: tuple[Agent, ...] = (
    # Claude Code：``Co-Authored-By: Claude <noreply@anthropic.com>``，名字后常带型号。
    Agent(
        "Claude Code",
        r"claude|anthropic",
        ("anthropic.com",),
        (r"noreply@anthropic\.com", _BOT.format("claude")),
    ),
    # Cursor：``Co-authored-by: Cursor <cursoragent@cursor.com>``（本仓库历史里 815 次）。
    # 名字也可能是它跑的模型（``Grok 4.7``、``Grok Build``），所以认邮箱。
    Agent(
        "Cursor",
        r"cursor",
        ("cursor.com", "cursor.sh"),
        (r"cursoragent@cursor\.com", _BOT.format("cursor(?:agent)?")),
    ),
    # Codex：``Codex <codex@openai.com>`` 与 ``Codex <noreply@openai.com>`` 两种都有人用。
    Agent(
        "Codex",
        r"codex|openai|chatgpt",
        ("openai.com",),
        (r"(?:codex|noreply)@openai\.com", _BOT.format("codex")),
    ),
    # Copilot CLI：``Copilot <223556219+Copilot@users.noreply.github.com>``，也有 ``Copilot App``、
    # ``Copilot Autofix powered by AI``、``GitHub Copilot <noreply@github.com>``；
    # VS Code 的 ``git.addAICoAuthor`` 写 ``Copilot <copilot@github.com>``（microsoft/vscode#314311）；
    # coding agent 的作者是 ``copilot-swe-agent[bot]``。
    Agent(
        "GitHub Copilot",
        r"github copilot|copilot",
        ("github.com",),
        (
            r"copilot@github\.com",
            _BOT.format("copilot(?:-swe-agent|-pull-request-reviewer)?"),
        ),
    ),
    # Gemini CLI 有自己的 GitHub 账号：``gemini-cli <218195315+gemini-cli@users.noreply.github.com>``。
    Agent(
        "Gemini",
        r"gemini",
        ("google.com",),
        (_BOT.format("gemini-code-assist"), _BOT.format("gemini-cli")),
    ),
    Agent("Jules", r"jules", ("google.com",), (_BOT.format("google-labs-jules"),)),
    # aider：``aider (<模型>) <noreply@aider.chat>``，文档与 issue 里还出现过 aider@ 与 aider.dev。
    Agent(
        "aider",
        r"aider",
        ("aider.chat", "aider.dev"),
        (r"(?:aider|noreply)@aider\.(?:chat|dev)",),
    ),
    # Devin：``Devin AI <158243242+devin-ai-integration[bot]@users.noreply.github.com>``；
    # Cognition 的模型署名是 ``SWE-2.1 <noreply@cognition.ai>``。
    Agent(
        "Devin",
        r"devin|swe-\d",
        ("devin.ai", "cognition.ai"),
        (_BOT.format("devin-ai-integration"), r"noreply@cognition\.ai"),
    ),
    # Warp：``Co-Authored-By: Oz <oz-agent@warp.dev>``（warpdotdev/warp#9323），
    # 提交搜索里还有 ``Warp <agent@warp.dev>``、``warp-agent-staging[bot]``。
    Agent(
        "Warp Oz",
        r"oz|warp",
        ("warp.dev",),
        (r"(?:oz-)?agent@warp\.dev", _BOT.format("warp-agent(?:-staging)?")),
    ),
    Agent("Amp", r"amp", ("ampcode.com",), (r"amp@ampcode\.com",)),
    Agent("Crush", r"crush", ("charm.land",), (r"crush@charm\.land",)),
    # OpenCode：``OpenCode <noreply@opencode.ai>``，也有 ``opencode (glm-5.3) <ai@local>``。
    Agent(
        "OpenCode",
        r"opencode",
        ("opencode.ai", "sst.dev"),
        (r"noreply@opencode\.ai", _BOT.format("opencode-agent")),
    ),
    Agent("Goose", r"goose", ("block.xyz",)),
    # Kiro：``Kiro <noreply@kiro.dev>``、``Kiro <kiro@amazon.com>``。
    Agent("Kiro", r"kiro", ("kiro.dev", "amazon.com"), (r"noreply@kiro\.dev",)),
    Agent("Windsurf", r"windsurf|cascade|codeium", ("windsurf.com", "codeium.com")),
    Agent("Junie", r"junie", ("jetbrains.com",)),
    # Qwen Code：``Co-authored-by: Qwen-Coder <qwen-coder@alibabacloud.com>``（QwenLM/qwen-code#2899）。
    Agent(
        "Qwen Code",
        r"qwen",
        ("alibabacloud.com", "qwen.ai"),
        (r"qwen-coder@alibabacloud\.com",),
    ),
    # Trae：``TRAE CLI <traecli@bytedance.com>``、``TRAE CLI <noreply@bytedance.com>``。
    Agent("Trae", r"trae", ("trae.ai",), (r"(?:traecli|noreply)@bytedance\.com",)),
    # Roo Code：``Roo Code <noreply@roocode.com>``，云端代理是 ``roomote[bot]``（3600 条提交）；
    # Kilo Code：``Kilo <noreply@kilocode.ai>``。
    Agent(
        "Cline",
        r"cline|roo|kilo",
        ("cline.bot", "roocode.com", "kilocode.ai"),
        (r"noreply@(?:roocode\.com|kilocode\.ai)", _BOT.format("roomote")),
    ),
    # Augment 的命令行叫 Auggie：``Auggie <noreply@augmentcode.com>``（245 条提交）。
    Agent(
        "Augment",
        r"augment|auggie",
        ("augmentcode.com",),
        (r"noreply@augmentcode\.com",),
    ),
    Agent(
        "Factory Droid",
        r"droid|factory",
        ("factory.ai",),
        (_BOT.format("factory-droid"),),
    ),
    Agent(
        "OpenHands",
        r"openhands",
        ("all-hands.dev",),
        (_BOT.format("openhands-agent"),),
    ),
    Agent("Grok", r"grok", ("x.ai",)),
    Agent("DeepSeek", r"deepseek", ("deepseek.com",)),
    Agent("Kimi", r"kimi", ("moonshot.cn", "moonshot.ai")),
    Agent("Mistral Vibe", r"mistral|vibe", ("mistral.ai",)),
    # 下面是 2026-12 在 GitHub 提交搜索里看到的真实写法，每家少则几十条，多则几万条提交。
    # Perplexity：``Perplexity <noreply@perplexity.ai>``。
    Agent(
        "Perplexity", r"perplexity", ("perplexity.ai",), (r"noreply@perplexity\.ai",)
    ),
    # Manus：``Manus <dev-agent@manus.ai>``。
    Agent(
        "Manus", r"manus", ("manus.ai", "manus.im"), (r"[\w-]*agent@manus\.(?:ai|im)",)
    ),
    # Hermes Agent：多数连邮箱都没有，也有 ``Hermes Agent <hermes@<主机>.local>``。
    Agent("Hermes Agent", r"hermes agent", ("nousresearch.com",)),
    # Continue：``Co-Authored-By: Continue <noreply@continue.dev>``。
    Agent("Continue", r"continue", ("continue.dev",), (r"noreply@continue\.dev",)),
    # Zed：``Zed <noreply@zed.dev>``、``Zed AI Agent <noreply@zed.dev>``，名字也可以是它跑的模型。
    Agent("Zed", r"zed", ("zed.dev",), (r"noreply@zed\.dev",)),
    # Bolt：``Bolt <agent+8447686@bolt.new>``；Replit：``Replit Agent <agent@replit.com>``。
    Agent("Bolt", r"bolt", ("bolt.new",), (r"agent\+\d+@bolt\.new",)),
    Agent("Replit", r"replit", ("replit.com",), (r"agent@replit\.com",)),
    # Tabnine：``TabNine <ai@tabnine.com>``、``Tabnine <agent@tabnine.com>``。
    Agent("Tabnine", r"tabnine", ("tabnine.com",), (r"(?:ai|agent)@tabnine\.com",)),
    # Amazon Q Developer 的 GitHub 机器人。
    Agent(
        "Amazon Q",
        r"amazon[ -]q",
        ("amazon.com",),
        (_BOT.format("amazon-q-developer"),),
    ),
    # Sourcegraph Cody：``Cody <cody@sourcegraph.com>``。只认这个邮箱，不认名字 Cody，免得误伤同名的真人。
    Agent("Cody", r"sourcegraph|cody ai", (), (r"cody@sourcegraph\.com",)),
    Agent("Meta AI", r"meta ai", ("meta.com",), (r"noreply@meta\.com",)),
    Agent("SWE-agent", r"swe-agent", ("swe-agent.ai",), (r"noreply@swe-agent\.ai",)),
    # Zencoder：``Zencoder <noreply@zencoder.ai>``，也有人见过 ``<zencoder@anthropic.com>``。
    Agent(
        "Zencoder",
        r"zencoder",
        ("zencoder.ai", "anthropic.com"),
        (r"noreply@zencoder\.ai",),
    ),
    # Blackbox AI：``BlackBox.ai <AI@users.noreply.github.com>``、``Blackbox AI <blackbox@ai>``。
    Agent(
        "Blackbox", r"blackbox", ("blackbox.ai",), (r"ai@users\.noreply\.github\.com",)
    ),
    Agent("Codebuff", r"codebuff", ("codebuff.com",), (r"noreply@codebuff\.com",)),
    Agent(
        "Command Code",
        r"command ?code",
        ("commandcode.ai",),
        (r"noreply@commandcode\.ai",),
    ),
    # Microsoft Amplifier：``Amplifier <…+microsoft-amplifier@users.noreply.github.com>``。
    Agent("Amplifier", r"amplifier", (), (_BOT.format("microsoft-amplifier"),)),
    # 阿里、腾讯、字节、智谱、MiniMax、iFlow 的编码代理。
    Agent("Qoder", r"qoder", ("qoder.com",), (r"noreply@qoder\.com",)),
    Agent("Lingma", r"lingma", ("alibaba-inc.com",), (r"lingma@alibaba-inc\.com",)),
    # CodeBuddy：``CodeBuddy Code <noreply@codebuddy.ai>``、``CodeBuddy <codebuddy@tencent.com>``；
    # 同一家的 WorkBuddy：``WorkBuddy <noreply@workbuddy.ai>``。
    Agent(
        "CodeBuddy",
        r"codebuddy|workbuddy",
        ("codebuddy.ai", "workbuddy.ai", "tencent.com"),
        (
            r"(?:noreply@(?:codebuddy|workbuddy)\.ai|codebuddy@tencent\.com)",
            _BOT.format("codebuddy"),
        ),
    ),
    Agent(
        "Doubao",
        r"doubao",
        ("doubao.com", "bytedance.com"),
        (r"(?:noreply|doubao)@(?:doubao|bytedance)\.com",),
    ),
    # GLM：``GLM 5.3 <noreply@z.ai>``；MiniMax：``MiniMax Code <noreply@minimax.io>``。
    Agent("GLM", r"glm|zhipu", ("z.ai", "zhipuai.cn"), (r"noreply@z\.ai",)),
    Agent(
        "MiniMax",
        r"minimax",
        ("minimax.io", "minimax.com"),
        (r"noreply@minimax\.(?:io|com)",),
    ),
    # iFlow：``iFlow CLI <iflow@automation.com>``、``iflow-bot <iflow-bot@users.noreply.github.com>``。
    Agent(
        "iFlow",
        r"iflow",
        ("iflow.cn",),
        (r"iflow(?:-ai|-bot)?@(?:automation\.com|(?:users\.noreply\.)?github\.com)",),
    ),
    # 名字就叫「AI 助手」的署名：``AI Assistant <assistant@local>``、``AI Assistant <assistant@augment.com>``。
    Agent(
        "generic AI names",
        r"ai assistant|ai agent|ai bot",
        (),
        (r"assistant@(?:local|augment\.com)",),
    ),
    # 2026-12-19 在 GitHub 提交搜索里又找到一批（括号里是当时的条数），都是真实写法。
    # Ona（Gitpod 改名后的云端代理，5 万条）：``Ona <no-reply@ona.com>``、``Ona <ona@gitpod.io>``。
    Agent(
        "Ona",
        r"ona",
        ("ona.com", "gitpod.io"),
        (r"(?:no-reply@ona\.com|ona@gitpod\.io)",),
    ),
    # Letta Code（1.6 万条）：``Letta Code <noreply@letta.com>``。
    Agent("Letta Code", r"letta", ("letta.com",), (r"noreply@letta\.com",)),
    # Pochi（2600 条）：``Pochi <noreply@getpochi.com>``。
    Agent("Pochi", r"pochi", ("getpochi.com",), (r"noreply@getpochi\.com",)),
    # Vercel v0（2000 条）：``v0[bot] <v0[bot]@users.noreply.github.com>``、``v0agent <it+v0agent@vercel.com>``。
    Agent(
        "v0",
        r"v0(?:agent)?",
        ("vercel.com",),
        (_BOT.format("v0"), r"it\+v0agent@vercel\.com"),
    ),
    # Tembo（400 条）：``tembo[bot] <208362400+tembo-io[bot]@users.noreply.github.com>``，名字与登录名不同。
    Agent("Tembo", r"tembo", ("tembo.io",), (_BOT.format("tembo-io"),)),
    # Lovable（80 条）与它的前身 GPT Engineer（660 条）：``lovable-dev[bot]``、``gpt-engineer-app[bot]``。
    Agent(
        "Lovable",
        r"lovable|gpt-engineer",
        (),
        (_BOT.format(r"(?:lovable-dev|gpt-engineer-app)"),),
    ),
    # Atlassian Rovo Dev：``Rovo Dev <rovo-dev@atlassian.com>``。
    Agent("Rovo Dev", r"rovo", ("atlassian.com",), (r"rovo-dev@atlassian\.com",)),
    # OpenRouter 网关（4200 条）：名字是转发的模型（``Qwen3-Coder-Next``、``DeepSeek V4.1 Flash via OpenCode``），
    # 邮箱一律是 ``noreply@openrouter.ai``，所以认邮箱，不管名字写什么。
    Agent(
        "OpenRouter", r"openrouter", ("openrouter.ai",), (r"noreply@openrouter\.ai",)
    ),
    # 以 ``-agent`` 结尾的 GitHub 账号（``arena-agent``、``docs-agent[bot]``、``aflow-pr-agent[bot]``）。
    Agent("agent accounts", r"[\w.]+-agent", (), (_BOT.format(r"[\w.-]*-agent"),)),
    # Antigravity CLI 的署名邮箱是 ``antigravity@google.com``，GitHub 把它认成一个与 Google 无关的
    # 个人账号（google-antigravity/antigravity-cli#230）：这条署名会把陌生人列进 Contributors，
    # 所以认邮箱，不管名字写什么。命令叫 ``agy``，署名里也常是 ``Agy CLI <noreply@google.com>``、
    # ``agy (Gemini) <agy@users.noreply.local>``。
    Agent(
        "Antigravity",
        r"antigravity|agy",
        ("google.com",),
        (r"antigravity@google\.com",),
    ),
    # 包装脚本用的占位邮箱，如 ``opencode (glm-5.3) <ai@local>``、``codex (gpt-6-astra) <ai@local>``；
    # 名字是模型名（``GPT-6.1 Sol``、``GLM``）时，只在邮箱也是占位邮箱时才算（见 ``_synthetic``）。
    Agent(
        "wrappers and models",
        r"gpt|glm|llama|minimax|sonnet|opus|haiku|o[34](?:-mini)?",
        (),
        (r"ai@local(?:host)?",),
    ),
    # 只在 PR / 评审里露面、但「应用建议」会把它们记成共同作者的机器人。
    # 提交搜索里的条数：greptile-apps 11 万，cubic-dev-ai 7 万，ellipsis-dev 3.3 万，sourcery-ai 1.7 万，
    # qodo-code-review（原 qodo-merge-pro）5500。
    Agent(
        "review bots",
        r"coderabbit|qodo|sweep|codegen|sourcery|cubic|greptile|ellipsis",
        (),
        (
            _BOT.format(
                r"(?:coderabbitai|qodo-merge-pro|qodo-code-review|sweep-ai|codegen-sh"
                r"|sourcery-ai|cubic-dev-ai|greptile-apps|ellipsis-dev)"
            ),
        ),
    ),
)

_MAILBOX = re.compile("|".join(f"(?:{m})" for a in AGENTS for m in a.mailboxes))
_NAME_TO_DOMAINS = tuple(
    (re.compile(rf"(?:{a.names})(?!\w)", re.IGNORECASE), frozenset(a.domains))
    for a in AGENTS
)
#: 这些本地部分表示「不是某个真人的邮箱」。
_GENERIC_LOCALS = frozenset({"noreply", "no-reply", "donotreply", "do-not-reply"})
#: 占位邮箱的域名后缀（``ai@local``、``x@studio.noreply``、``x@localhost.invalid``）。
_SYNTHETIC_SUFFIXES = (".invalid", ".local", ".localhost", ".noreply", ".test")
#: aider 默认给作者 / 提交者名字加 ``(aider)`` 后缀。
_AIDER_SUFFIX = re.compile(r"\(aider\)\s*$", re.IGNORECASE)
#: 名字本身就是以 ``-agent`` 结尾的账号名（``multica-agent``、``docs-agent[bot]``）：不看邮箱。
_AGENT_ACCOUNT = re.compile(r"[\w.]+-agent(?:\[bot\])?", re.IGNORECASE)
#: Dependabot / Renovate 的机器人账号，包括各家自建的实例（``llama-renovate[bot]``）：不是 AI。
_DEPENDENCY_BOT = re.compile(
    r"(?:\d+\+)?[\w.-]*(?:dependabot|renovate)[\w.-]*\[bot\]@users\.noreply\.github\.com"
)

#: 顶格的 ``Co-authored-by:`` 行，不分大小写；缩进的行是引用或示例，不算 trailer。
_TRAILER = re.compile(
    r"co-authored-by[ \t]*:[ \t]*(?P<value>.*?)[ \t]*$", re.IGNORECASE
)
_EMAIL = re.compile(r"<([^<>]*)>")
_IDENT = re.compile(r"^(?P<name>.*) <(?P<email>[^<>]*)> \d+ [+-]\d{4}$")
#: 带行尾的行；只认 ``\n``（``str.splitlines`` 还会在 ``\x0c``、``\u2028`` 等处断行）。
_LINE = re.compile(r"[^\n]*\n|[^\n]+")


def parse_person(value: str) -> tuple[str, str | None]:
    """``Name <email>`` 拆成 (名字, 邮箱)；没有尖括号时邮箱为 None。名字两端的引号去掉。

    名字里也可能有尖括号（``opencode <deepseek-v4> <noreply@opencode.ai>``），取最后一对当邮箱。
    """
    matches = list(_EMAIL.finditer(value))
    if not matches:
        return " ".join(value.split()).strip('"').strip(), None
    found = matches[-1]
    name = " ".join(value[: found.start()].split()).strip('"').strip()
    return name, found.group(1).strip()


def _synthetic(address: str, domains: frozenset[str]) -> bool:
    """邮箱不是某个真人的：缺失、noreply 一类、占位域名、该厂商的域名、GitHub 机器人。"""
    local, _, domain = address.partition("@")
    return (
        not address
        or local in _GENERIC_LOCALS
        or "." not in domain
        or domain.endswith(_SYNTHETIC_SUFFIXES)
        or domain in domains
        or address.endswith("[bot]@users.noreply.github.com")
    )


def is_ai_agent(name: str, email: str | None) -> bool:
    """这个人（署名或 git 身份）是不是 AI 代理。判定规则见模块说明。"""
    address = (email or "").strip().lower()
    if address and _MAILBOX.fullmatch(address):
        return True
    if _AIDER_SUFFIX.search(name) or _AGENT_ACCOUNT.fullmatch(name):
        return True
    if _DEPENDENCY_BOT.fullmatch(address):
        return (
            False  # 名字像某个模型（``llama-renovate``）也一样：依赖更新机器人不是 AI
        )
    return any(
        pattern.match(name) and _synthetic(address, domains)
        for pattern, domains in _NAME_TO_DOMAINS
    )


def _ai_trailer(line: str) -> bool:
    found = _TRAILER.match(line.rstrip("\r\n"))
    return bool(found) and is_ai_agent(*parse_person(found.group("value")))


def strip_ai_coauthors(text: str) -> tuple[str, list[str]]:
    """删掉说明里 AI 代理的 ``Co-authored-by`` 行，返回 (新说明, 被删的行)。

    行尾（LF / CRLF）原样保留。删完后 trailer 段落空了的话，段落前的空行一起去掉，
    免得说明末尾多出两个空行。
    """
    lines = _LINE.findall(text)
    kept: list[str] = []
    removed: list[str] = []
    for index, line in enumerate(lines):
        if not _ai_trailer(line):
            kept.append(line)
            continue
        removed.append(line.strip())
        following = lines[index + 1] if index + 1 < len(lines) else ""
        ends_block = not following.strip() or following.startswith("#")
        if kept and not kept[-1].strip() and ends_block:
            kept.pop()
    return "".join(kept), removed


# --------------------------------------------------------------------------- git


class GitError(RuntimeError):
    """git 没法运行，或命令失败。"""


def _git(*args: str, stdin: bytes | None = None) -> bytes:
    try:
        done = subprocess.run(
            ["git", *args], input=stdin, capture_output=True, check=False
        )
    except OSError as error:  # git 不在 PATH 里
        raise GitError(f"cannot run git: {error}") from error
    if done.returncode != 0:
        detail = done.stderr.decode("utf-8", "replace").strip()
        raise GitError(f"git {' '.join(args)} failed: {detail}")
    return done.stdout


def _decode(raw: bytes) -> str:
    # surrogateescape：说明里有非 UTF-8 字节时，写回去仍是原来的字节。
    return raw.decode("utf-8", "surrogateescape")


def _encode(text: str) -> bytes:
    return text.encode("utf-8", "surrogateescape")


def current_identities() -> list[tuple[str, str, str]]:
    """本次提交的 (角色, 名字, 邮箱)：作者与提交者，按 git 的优先级（环境变量 > 配置）。"""
    found: list[tuple[str, str, str]] = []
    for role in ("AUTHOR", "COMMITTER"):
        try:
            ident = _decode(_git("var", f"GIT_{role}_IDENT")).strip()
        except GitError:
            continue  # 没配 user.name 之类：交给 git 自己报错
        parsed = _IDENT.match(ident)
        if parsed:
            found.append((role.lower(), parsed.group("name"), parsed.group("email")))
    return found


def ai_identities() -> list[str]:
    return [
        f"{role} {name} <{email}>"
        for role, name, email in current_identities()
        if is_ai_agent(name, email)
    ]


class Finding(NamedTuple):
    commit: str
    subject: str
    problems: list[str]


def scan(rev_args: Sequence[str]) -> list[Finding]:
    """逐个检查 ``git log <rev_args>`` 里的提交：说明里的 AI trailer、作者 / 提交者身份。"""
    fmt = "--format=%H%x1f%an%x1f%ae%x1f%cn%x1f%ce%x1f%s%x1f%B"
    raw = _git("log", "-z", fmt, *rev_args)
    findings: list[Finding] = []
    for record in _decode(raw).split("\0"):
        if not record.strip():
            continue
        commit, an, ae, cn, ce, subject, body = record.lstrip("\n").split("\x1f", 6)
        problems = [f"trailer: {line}" for line in strip_ai_coauthors(body)[1]]
        for role, name, email in (("author", an, ae), ("committer", cn, ce)):
            if is_ai_agent(name, email):
                problems.append(f"{role}: {name} <{email}>")
        if problems:
            findings.append(Finding(commit[:12], subject, problems))
    return findings


def _unpushed_range() -> list[str]:
    """还没出现在任何远端跟踪分支里的提交。pre-commit 在 pre-push 阶段会设 PRE_COMMIT_TO_REF。"""
    return [os.environ.get("PRE_COMMIT_TO_REF") or "HEAD", "--not", "--remotes"]


# --------------------------------------------------------------------------- modes


def run_hook(message_file: str) -> int:
    with open(message_file, "rb") as handle:
        original = _decode(handle.read())
    cleaned, removed = strip_ai_coauthors(original)
    if removed:
        with open(message_file, "wb") as handle:
            handle.write(_encode(cleaned))
        for line in removed:
            print(f"strip-ai-coauthors: removed '{line}'", file=sys.stderr)
    bad = ai_identities()
    if bad:
        listing = "\n  ".join(bad)
        print(
            f"strip-ai-coauthors: this commit would be written by an AI agent:\n  {listing}\n"
            "Set a human identity first: git config user.name / user.email, or "
            "GIT_AUTHOR_NAME / GIT_COMMITTER_NAME and the matching *_EMAIL variables "
            "(aider: --no-attribute-author --no-attribute-committer).",
            file=sys.stderr,
        )
        return 1
    return 0


def run_scan(rev_args: Sequence[str]) -> int:
    findings = scan(rev_args)
    for finding in findings:
        print(f"{finding.commit} {finding.subject}")
        for problem in finding.problems:
            print(f"    {problem}")
    if findings:
        print(
            f"\n{len(findings)} commit(s) carry AI attribution. Unpushed commits can be fixed with:\n"
            "  git rebase <base> --exec 'python3 scripts/strip_ai_coauthors.py --amend-head'\n"
            "(an AI author or committer needs a rewrite: git commit --amend --reset-author, "
            "or git filter-repo)",
            file=sys.stderr,
        )
        return 1
    return 0


def run_amend_head() -> int:
    commit = _decode(_git("cat-file", "commit", "HEAD"))
    _, _, message = commit.partition("\n\n")
    cleaned, removed = strip_ai_coauthors(message)
    if not removed:
        return 0
    # --no-verify：不再触发 commit-msg；verbatim：说明一字不改地写回。
    _git(
        "commit",
        "--amend",
        "--no-verify",
        "--allow-empty",
        "--cleanup=verbatim",
        "-F",
        "-",
        stdin=_encode(cleaned),
    )
    for line in removed:
        print(f"strip-ai-coauthors: removed '{line}'", file=sys.stderr)
    return 0


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="删掉提交说明里 AI 代理的 Co-authored-by 行（commit-msg 钩子），或审计提交。",
    )
    parser.add_argument(
        "target", nargs="?", help="commit-msg 文件；--scan 时是 git 的提交范围"
    )
    parser.add_argument(
        "--scan", action="store_true", help="审计提交，有 AI 署名则退出 1"
    )
    parser.add_argument(
        "--all", action="store_true", help="与 --scan 合用：查所有引用上的全部提交"
    )
    parser.add_argument("--amend-head", action="store_true", help="只清理 HEAD 的说明")
    args = parser.parse_args(argv)
    # 提交标题里有非 UTF-8 字节时，stdout 也不能抛异常。
    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure is not None:
            try:
                reconfigure(errors="replace")
            except (
                OSError,
                ValueError,
            ):  # 流已被替换成不支持的对象（如测试里的捕获流）
                pass
    try:
        if args.amend_head:
            return run_amend_head()
        if args.scan:
            if args.all:
                return run_scan(["--all"])
            return run_scan([args.target] if args.target else _unpushed_range())
        if args.target is None:
            parser.error("pass the commit-msg file, or use --scan / --amend-head")
        return run_hook(args.target)
    except GitError as error:
        print(f"strip-ai-coauthors: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
