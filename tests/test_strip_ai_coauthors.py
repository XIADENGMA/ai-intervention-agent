"""``scripts/strip_ai_coauthors.py``：``commit-msg`` 钩子与历史审计。

GitHub 按 ``Co-authored-by`` trailer 把 AI 编码代理列进 Contributors。测试锁住：

* 各家代理真实会写的署名都认得（样本来自仓库历史、GitHub 提交搜索与各工具的 issue / 文档）；
  真人、Dependabot 等机器人、缩进的示例文字不误删；
* 删行后的说明排版（空行、CRLF、无末尾换行、注释行）；
* 钩子写回文件、拒绝 AI 身份；``--scan`` 与 ``--amend-head`` 在真实 git 仓库里的行为；
* ``.pre-commit-config.yaml``、Makefile、文档把钩子接好了；
* CI 的 ``tools`` job 在服务器上查整条历史：``git push --no-verify`` 和网页上合并的提交只有它看得到。
"""

from __future__ import annotations

import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

from scripts import strip_ai_coauthors as mod

REPO = Path(__file__).resolve().parents[1]

# --------------------------------------------------------------------------- who counts as an AI agent

#: 真实样本。每行都是整行 trailer。
AI_TRAILERS = [
    # Cursor：本仓库历史里 815 次。
    "Co-authored-by: Cursor <cursoragent@cursor.com>",
    # Claude Code：大小写、型号后缀、带引号的名字。
    "Co-Authored-By: Claude <noreply@anthropic.com>",
    "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>",
    "Co-authored-by: Claude Sonnet 4 <noreply@anthropic.com>",
    'Co-authored-by: "Claude" <noreply@anthropic.com>',
    "co-authored-by: claude <noreply@anthropic.com>",
    # Codex：codex@ 与 noreply@ 两种邮箱，大小写不一。
    "Co-authored-by: Codex <codex@openai.com>",
    "Co-authored-by: codex <codex@openai.com>",
    "Co-Authored-By: Codex <noreply@openai.com>",
    "Co-Authored-By: OpenAI Codex <codex@openai.com>",
    # Copilot CLI / coding agent。
    "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>",
    "Co-authored-by: Copilot <175728472+Copilot@users.noreply.github.com>",
    "Co-authored-by: copilot-swe-agent[bot] <198982749+Copilot@users.noreply.github.com>",
    # aider：名字里带模型。
    "Co-authored-by: aider (gpt-4o) <noreply@aider.chat>",
    "Co-authored-by: aider (anthropic/claude-sonnet-4) <aider@aider.chat>",
    # Warp Oz、Qwen Code。
    "Co-Authored-By: Oz <oz-agent@warp.dev>",
    "Co-authored-by: Qwen-Coder <qwen-coder@alibabacloud.com>",
    # GitHub 机器人账号型的代理。
    "Co-authored-by: factory-droid[bot] <138933559+factory-droid[bot]@users.noreply.github.com>",
    "Co-authored-by: Devin AI <158243242+devin-ai-integration[bot]@users.noreply.github.com>",
    "Co-authored-by: google-labs-jules[bot] <161369871+google-labs-jules[bot]@users.noreply.github.com>",
    "Co-authored-by: gemini-code-assist[bot] <176961590+gemini-code-assist[bot]@users.noreply.github.com>",
    # 名字是代理、邮箱换成了厂商域名或 noreply：工具改邮箱也认得。
    "Co-authored-by: Gemini <noreply@google.com>",
    "Co-authored-by: Cursor Agent <noreply@cursor.com>",
    "Co-authored-by: Claude <noreply@example.com>",
    "Co-authored-by: Claude Code <claude@anthropic.com>",
    # 没有邮箱的署名：GitHub 不认，但仍是 AI 署名。
    "Co-authored-by: Claude",
    # 下面都是 GitHub 提交搜索里真实出现的写法（2026-12）。
    # Cursor 把它跑的模型当名字，邮箱不变。
    "Co-authored-by: Grok Build <cursoragent@cursor.com>",
    "Co-Authored-By: Grok 4.7 <cursoragent@cursor.com>",
    # Copilot 的几种名字与邮箱。
    "Co-authored-by: Copilot App <223556219+Copilot@users.noreply.github.com>",
    "Co-Authored-By: GitHub Copilot <noreply@github.com>",
    "Co-authored-by: Copilot Autofix powered by AI <175728472+Copilot@users.noreply.github.com>",
    "Co-authored-by: Gemini <gemini-code-assist@google.com>",
    "Co-Authored-By: Aider+Gemini2.5Flash <noreply@aider.chat>",
    "Co-Authored-By: SWE-2.1 <noreply@cognition.ai>",
    "Co-Authored-By: Devin <158243242+devin-ai-integration[bot]@users.noreply.github.com>",
    # OpenCode：厂商邮箱、没有邮箱、占位邮箱、名字里带第二对尖括号。
    "Co-Authored-By: OpenCode <noreply@opencode.ai>",
    "Co-authored-by: OpenCode",
    "Co-authored-by: OpenCode · GPT-6 Luna <agent+runner-opencode-c8875b71961333b73b9e@studio.noreply>",
    "Co-authored-by: opencode (glm-5.3) <ai@local>",
    "Co-Authored-By: opencode <deepseek-v4.1-flash> <noreply@opencode.ai>",
    "Co-authored-by: codex (gpt-6-astra) <ai@local>",
    "Co-authored-by: trae (glm-5.2) <ai@local>",
    # Warp、Crush（用 Anthropic 的邮箱写模型名）、Kiro、Trae。
    "Co-Authored-By: Warp <agent@warp.dev>",
    "Co-authored-by: warp-agent-staging[bot] <240773466+warp-agent-staging[bot]@users.noreply.github.com>",
    "Co-Authored-By: GPT-6.1 Sol <noreply@anthropic.com>",
    "Co-Authored-By: Kiro <kiro@amazon.com>",
    "Co-authored-by: Kiro <noreply@kiro.dev>",
    "Co-authored-by: TRAE CLI <traecli@bytedance.com>",
    "Co-authored-by: TRAE CLI <noreply@bytedance.com>",
    # VS Code 的 git.addAICoAuthor 写 Copilot <copilot@github.com>（microsoft/vscode#314311）；
    # 名字换了，专用邮箱仍然认得。
    "Co-authored-by: Copilot <copilot@github.com>",
    "Co-authored-by: Pair Helper <copilot@github.com>",
    # Antigravity CLI 的邮箱在 GitHub 上绑着一个无关的个人账号（antigravity-cli#230），
    # 所以不管名字写什么，这个邮箱都算 AI 署名。
    "Co-authored-by: Antigravity <antigravity@google.com>",
    "Co-authored-by: agy <antigravity@google.com>",
    # Codex 的新 git-attribution 扩展，名字里带模型（openai/codex 的 git-attribution 说明）。
    "Co-authored-by: Codex <noreply@openai.com>",
    "Co-authored-by: Codex o4-mini <noreply@openai.com>",
    # 下面是 2026-12 在 GitHub 提交搜索里看到的真实写法（每家少则几十条、多则几万条提交）。
    # Perplexity、Manus、Hermes Agent、Continue：用量最大的几个。
    "Co-authored-by: Perplexity <noreply@perplexity.ai>",
    "Co-authored-by: Manus <dev-agent@manus.ai>",
    "Co-Authored-By: Hermes Agent",
    "Co-authored-by: Hermes Agent <hermes@nikoraes.local>",
    "Co-Authored-By: Continue <noreply@continue.dev>",
    # 阿里、腾讯、字节、智谱、MiniMax、iFlow。
    "Co-authored-by: Qoder <noreply@qoder.com>",
    "Co-Authored-By: Lingma <lingma@alibaba-inc.com>",
    "Co-Authored-By: CodeBuddy Code <noreply@codebuddy.ai>",
    "Co-authored-by: CodeBuddy <codebuddy@tencent.com>",
    "Co-authored-by: codebuddy <codebuddy@users.noreply.github.com>",
    "Co-authored-by: WorkBuddy <noreply@workbuddy.ai>",
    "Co-authored-by: Doubao <noreply@doubao.com>",
    "Co-authored-by: Doubao <doubao@bytedance.com>",
    "Co-Authored-By: GLM 5.3 <noreply@z.ai>",
    "Co-Authored-By: MiniMax Code <noreply@minimax.io>",
    "Co-Authored-By: MiniMax-M4 <noreply@minimax.com>",
    "Co-authored-by: iFlow CLI <iflow@automation.com>",
    "Co-authored-by: iflow-bot <iflow-bot@users.noreply.github.com>",
    # 编辑器、云端 IDE 与别的代理：名字可以是它跑的模型，邮箱不变。
    "Co-Authored-By: Zed <noreply@zed.dev>",
    "Co-authored-by: Zed AI Agent <noreply@zed.dev>",
    "Co-Authored-By: Gemini 4 Hydrogen <noreply@zed.dev>",
    "Co-authored-by: Bolt <agent+8447686@bolt.new>",
    "Co-authored-by: Replit Agent <agent@replit.com>",
    "Co-authored-by: TabNine <ai@tabnine.com>",
    "Co-authored-by: Tabnine <agent@tabnine.com>",
    "Co-authored-by: amazon-q-developer[bot] <208079219+amazon-q-developer[bot]@users.noreply.github.com>",
    "Co-authored-by: Cody <cody@sourcegraph.com>",
    "Co-Authored-By: Meta AI Muse Spark <noreply@meta.com>",
    "Co-Authored-By: SWE-Agent.ai <noreply@swe-agent.ai>",
    "Co-Authored-By: Zencoder <noreply@zencoder.ai>",
    "Co-Authored-By: Zencoder <zencoder@anthropic.com>",
    "Co-authored-by: BlackBox.ai <AI@users.noreply.github.com>",
    "Co-authored-by: Blackbox AI <blackbox@ai>",
    "Co-authored-by: Codebuff <noreply@codebuff.com>",
    "Co-authored-by: CommandCodeBot <noreply@commandcode.ai>",
    "Co-authored-by: Amplifier <1+microsoft-amplifier@users.noreply.github.com>",
    "Co-authored-by: AI Assistant <assistant@local>",
    "Co-authored-by: AI Assistant <assistant@augment.com>",
    # Gemini CLI 的 GitHub 账号与厂商邮箱；Roo Code 与 Kilo Code 的专用邮箱。
    "Co-authored-by: gemini-cli <218195315+gemini-cli@users.noreply.github.com>",
    "Co-authored-by: gemini-cli <gemini-cli@users.noreply.github.com>",
    "Co-authored-by: Gemini CLI <gemini-cli@google.com>",
    "Co-authored-by: Roo Code <noreply@roocode.com>",
    "Co-Authored-By: Kilo <noreply@kilocode.ai>",
    # 名字是表里没有的模型名：只有厂商的专用邮箱认得出来。
    "Co-authored-by: Nova 7 <noreply@z.ai>",
    "Co-authored-by: Orion <noreply@minimax.io>",
    "Co-authored-by: Helios <noreply@swe-agent.ai>",
    "Co-authored-by: Atlas 2 <noreply@perplexity.ai>",
    "Co-authored-by: Sol <noreply@continue.dev>",
    # Antigravity CLI 的命令叫 agy：名字写 agy，邮箱各种各样。
    "Co-authored-by: Agy CLI <noreply@google.com>",
    "Co-authored-by: agy (Gemini) <noreply@google.com>",
    "Co-authored-by: agy (Gemini) <agy@users.noreply.local>",
    "Co-authored-by: agy (Gemini) <noreply@example.com>",
    # 以 -agent 结尾的账号名：邮箱可以是任何域名。
    "Co-authored-by: multica-agent <github@multica.ai>",
    "Co-authored-by: arena-agent <180000001+arena-agent@users.noreply.github.com>",
    "Co-authored-by: docs-agent[bot] <docs-agent[bot]@users.noreply.github.com>",
    "Co-authored-by: aflow-pr-agent[bot] <180000002+aflow-pr-agent[bot]@users.noreply.github.com>",
    # 老厂商的新写法：邮箱域名换成了 claude.ai、chatgpt.com。
    "Co-authored-by: Claude <noreply@claude.ai>",
    "Co-authored-by: ChatGPT <noreply@chatgpt.com>",
    "Co-authored-by: ChatGPT (Codex) <codex@openai.com>",
    "Co-authored-by: Junie <junie@jetbrains.com>",
    "Co-Authored-By: Mistral Vibe <vibe@mistral.ai>",
    # 2026-12-19 的第二轮提交搜索（括号里是当时的条数）：云端代理、网页端建站代理、评审机器人。
    "Co-authored-by: Ona <no-reply@ona.com>",  # 5 万
    "Co-authored-by: Ona <ona@gitpod.io>",
    "Co-Authored-By: Letta Code <noreply@letta.com>",  # 1.6 万
    "Co-Authored-By: Pochi <noreply@getpochi.com>",  # 2600
    "Co-authored-by: roomote[bot] <219738659+roomote[bot]@users.noreply.github.com>",  # 3600
    "Co-authored-by: v0[bot] <v0[bot]@users.noreply.github.com>",  # 2000
    "Co-authored-by: v0agent <it+v0agent@vercel.com>",
    "Co-authored-by: tembo[bot] <208362400+tembo-io[bot]@users.noreply.github.com>",  # 400
    "Co-authored-by: Auggie <noreply@augmentcode.com>",  # 245
    "Co-authored-by: lovable-dev[bot] <159125892+lovable-dev[bot]@users.noreply.github.com>",
    "Co-authored-by: gpt-engineer-app[bot] <159125892+gpt-engineer-app[bot]@users.noreply.github.com>",
    "Co-authored-by: Rovo Dev <rovo-dev@atlassian.com>",
    # OpenRouter 网关：名字是转发的模型，表里没有的名字也认得，因为邮箱一样。
    "Co-Authored-By: Qwen3-Coder-Next <noreply@openrouter.ai>",  # 4200
    "Co-Authored-By: DeepSeek V4.1 Flash via OpenCode <noreply@openrouter.ai>",
    "Co-authored-by: sourcery-ai[bot] <58596630+sourcery-ai[bot]@users.noreply.github.com>",  # 1.7 万
    "Co-authored-by: cubic-dev-ai[bot] <191113872+cubic-dev-ai[bot]@users.noreply.github.com>",  # 7 万
    "Co-authored-by: greptile-apps[bot] <165735046+greptile-apps[bot]@users.noreply.github.com>",  # 11 万
    "Co-authored-by: ellipsis-dev[bot] <65095814+ellipsis-dev[bot]@users.noreply.github.com>",  # 3.3 万
    "Co-authored-by: qodo-code-review[bot] <151058649+qodo-code-review[bot]@users.noreply.github.com>",  # 5500
]

#: 不能删的行：真人、自动化机器人、别的 trailer、缩进或夹在句子里的示例。
KEPT_LINES = [
    "Co-authored-by: Jane Doe <jane@example.com>",
    "Co-authored-by: Claude Martin <claude@gmail.com>",
    "Co-authored-by: Oz Ben-Ami <oz@example.com>",
    "Co-authored-by: Jules Dupont <12345+jules@users.noreply.github.com>",
    "Co-authored-by: Cody <cody@github.com>",
    "Co-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
    "Co-authored-by: github-actions[bot] <41898282+github-actions[bot]@users.noreply.github.com>",
    "Co-authored-by: renovate[bot] <29139614+renovate[bot]@users.noreply.github.com>",
    # 名字像模型的自建 Renovate 实例（名字以 llama 开头），照样是依赖更新机器人。
    "Co-authored-by: llama-renovate[bot] <180000005+llama-renovate[bot]@users.noreply.github.com>",
    "Co-authored-by: switchboard-automation <switchboard-automation@users.noreply.github.com>",
    # 同一家公司的真人：邮箱不是代理专用的。
    "Co-authored-by: Hong Yi Chen <hongyi@warp.dev>",
    "Co-authored-by: Christie Ellks <calinc@google.com>",
    "Co-authored-by: Shawn M. Jones <jones.shawn.m@gmail.com>",
    "Co-authored-by: Trae Young <trae@example.com>",
    "Co-authored-by: Opus Jones <opus@example.com>",
    # 名字像某个代理的真人（邮箱是自己的），以及这些厂商里的真人（名字不是代理名）。
    "Co-authored-by: Zed Shaw <zed@zedshaw.com>",
    "Co-authored-by: Manus Kuijper <manus@gmail.com>",
    "Co-authored-by: Bolt Hansen <bolt@example.org>",
    "Co-authored-by: Hermes Conrad <hermes@example.org>",
    "Co-authored-by: Cody Smith <cody.smith@sourcegraph.com>",
    "Co-authored-by: Meta Aileen <aileen@meta.com>",
    "Co-authored-by: Perplexity Fan <fan@example.org>",
    "Co-authored-by: Jane Roe <jane@perplexity.ai>",
    "Co-authored-by: Max Mustermann <max@zed.dev>",
    "Co-authored-by: Wei Zhang <wei.zhang@tencent.com>",
    "Co-authored-by: Dev Person <dev@continue.dev>",
    "Co-authored-by: agent-smith <180000003+agent-smith@users.noreply.github.com>",
    "Co-authored-by: Secret Agent <bond@example.org>",
    "Co-authored-by: Agyemang Boateng <agyemang@example.org>",
    "Co-authored-by: Pamela Ansell <180000004+pansell@users.noreply.github.com>",
    "Co-authored-by: Atomist Bot <bot@atomist.com>",
    # 名字与新加的几个代理相同（或同一家公司）的真人。
    "Co-authored-by: Ona Kalnina <ona@example.org>",
    "Co-authored-by: Letta Moore <letta@example.org>",
    "Co-authored-by: Tembo Mwangi <tembo@example.org>",
    "Co-authored-by: Jane Roe <jane@atlassian.com>",
    "Co-authored-by: Max Mustermann <max@vercel.com>",
    "Co-authored-by: Jane Doe <jane@openrouter.ai>",
    "Signed-off-by: Claude <noreply@anthropic.com>",
    "Made-with: Cursor",
    "Assisted-by: Claude:claude-opus-5",
    "    Co-authored-by: Claude <noreply@anthropic.com>",
    "> Co-authored-by: Claude <noreply@anthropic.com>",
    "A line that says Co-authored-by: Claude <noreply@anthropic.com> inline.",
]


@pytest.mark.parametrize("line", AI_TRAILERS)
def test_an_ai_agent_trailer_is_removed(line: str) -> None:
    text = f"subject\n\nbody\n\n{line}\n"
    cleaned, removed = mod.strip_ai_coauthors(text)
    assert removed == [line.strip()]
    assert cleaned == "subject\n\nbody\n"


@pytest.mark.parametrize("line", KEPT_LINES)
def test_a_person_a_bot_or_another_trailer_stays(line: str) -> None:
    text = f"subject\n\nbody\n\n{line}\n"
    assert mod.strip_ai_coauthors(text) == (text, [])


@pytest.mark.parametrize(
    ("name", "email", "expected"),
    [
        ("aider (gpt-4o)", "noreply@aider.chat", True),
        ("Jane Doe (aider)", "jane@example.com", True),  # aider 给作者名加的后缀
        ("Jane Doe", "jane@example.com", False),
        ("xiadengma", "xiadengma@users.noreply.github.com", False),
        ("GitHub", "noreply@github.com", False),
        ("Claude", "claude@gmail.com", False),
        ("Claude", "noreply@anthropic.com", True),
        ("Copilot", "223556219+Copilot@users.noreply.github.com", True),
        ("multica-agent", "github@multica.ai", True),  # 账号名以 -agent 结尾：不看邮箱
        ("Docs-Agent[bot]", "bot@example.org", True),
        (
            "llama-renovate[bot]",
            "123+llama-renovate[bot]@users.noreply.github.com",
            False,
        ),
        ("Renovate", "123+gpt-renovate[bot]@users.noreply.github.com", False),
        ("agent-smith", "smith@example.org", False),
        ("Secret Agent", "bond@example.org", False),
        ("Agy CLI", "noreply@google.com", True),
        ("Agyemang", "agyemang@google.com", False),  # 名字里的 agy 只是前缀，不是整个词
    ],
)
def test_the_identity_rule(name: str, email: str, expected: bool) -> None:
    assert mod.is_ai_agent(name, email) is expected


def test_every_agent_row_can_fire() -> None:
    """表里的每一行：它的名字配它的厂商域名，或配 noreply 邮箱，或没有邮箱，都要判成 AI。"""
    assert mod.AGENTS
    for agent in mod.AGENTS:
        assert agent.tool and agent.names
        # 名字正则里只有单词的备选项才能直接当样本；带正则符号的（``swe-\\d``）由上面的真实样本覆盖。
        for name in (n for n in agent.names.split("|") if re.fullmatch(r"[a-z ]+", n)):
            assert mod.is_ai_agent(name, None), (agent.tool, name)
            assert mod.is_ai_agent(name.title(), "noreply@example.org"), (
                agent.tool,
                name,
            )
            for domain in agent.domains:
                assert mod.is_ai_agent(name, f"agent@{domain}"), (
                    agent.tool,
                    name,
                    domain,
                )
        for mailbox in agent.mailboxes:
            re.compile(mailbox)  # 写错的正则在这里抛 re.error


# --------------------------------------------------------------------------- the layout after a removal


@pytest.mark.parametrize(
    ("before", "after"),
    [
        # 常见：正文 + 空行 + 署名。
        (
            "subject\n\nbody\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n",
            "subject\n\nbody\n",
        ),
        # 署名后面还有别的 trailer：只删这一行，空行留着。
        (
            "subject\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\nSigned-off-by: Me <me@example.org>\n",
            "subject\n\nSigned-off-by: Me <me@example.org>\n",
        ),
        # 署名在 trailer 段落的最后，且文件没有结尾换行。
        (
            "subject\n\nSigned-off-by: Me <me@example.org>\nCo-authored-by: Cursor <cursoragent@cursor.com>",
            "subject\n\nSigned-off-by: Me <me@example.org>\n",
        ),
        # 两个 AI 署名连着。
        (
            "subject\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n"
            "Co-authored-by: Claude <noreply@anthropic.com>\n",
            "subject\n",
        ),
        # CRLF 原样保留。
        (
            "subject\r\n\r\nbody\r\n\r\nCo-Authored-By: Claude <noreply@anthropic.com>\r\n",
            "subject\r\n\r\nbody\r\n",
        ),
        # 编辑器模板留下的注释行不动，也不留两个空行。
        (
            "subject\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n\n# Please enter the message\n# more\n",
            "subject\n\n# Please enter the message\n# more\n",
        ),
        # 署名夹在正文中间。
        (
            "subject\n\nfirst\nCo-authored-by: Cursor <cursoragent@cursor.com>\nsecond\n",
            "subject\n\nfirst\nsecond\n",
        ),
        # 没有 AI 署名：一个字节都不变。
        ("subject\n\nbody\n", "subject\n\nbody\n"),
        ("", ""),
    ],
)
def test_the_message_layout_after_removal(before: str, after: str) -> None:
    assert mod.strip_ai_coauthors(before)[0] == after


def test_form_feed_and_line_separator_do_not_split_a_line() -> None:
    # str.splitlines 会在这些字符处断行；说明里出现它们时，其余内容不能被动。
    text = "subject\n\nbody\x0cmore\u2028text\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n"
    assert mod.strip_ai_coauthors(text)[0] == "subject\n\nbody\x0cmore\u2028text\n"


# --------------------------------------------------------------------------- the hook


HUMAN = [
    ("author", "Jane Doe", "jane@example.org"),
    ("committer", "Jane Doe", "jane@example.org"),
]


def test_the_hook_rewrites_the_message_file_and_says_what_it_removed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(mod, "current_identities", lambda: HUMAN)
    message = tmp_path / "COMMIT_EDITMSG"
    message.write_bytes(
        b"subject\n\nbody\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n"
    )
    assert mod.main([str(message)]) == 0
    assert message.read_bytes() == b"subject\n\nbody\n"
    err = capsys.readouterr().err
    assert "removed 'Co-authored-by: Cursor <cursoragent@cursor.com>'" in err


def test_the_hook_leaves_a_clean_message_byte_for_byte(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(mod, "current_identities", lambda: HUMAN)
    message = tmp_path / "COMMIT_EDITMSG"
    raw = "subject é\r\n\r\nbody \xff\r\n".encode(
        "latin-1"
    )  # 非 UTF-8 字节也要原样回写
    message.write_bytes(raw)
    assert mod.main([str(message)]) == 0
    assert message.read_bytes() == raw
    assert capsys.readouterr().err == ""


def test_the_hook_keeps_non_utf8_bytes_when_it_removes_a_line(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(mod, "current_identities", lambda: HUMAN)
    message = tmp_path / "COMMIT_EDITMSG"
    message.write_bytes(
        b"subject \xff\n\nbody\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n"
    )
    assert mod.main([str(message)]) == 0
    assert message.read_bytes() == b"subject \xff\n\nbody\n"


@pytest.mark.parametrize(
    "identities",
    [
        [("author", "Cursor Agent", "cursoragent@cursor.com"), HUMAN[1]],
        [HUMAN[0], ("committer", "Jane Doe (aider)", "jane@example.org")],
        [HUMAN[0], ("committer", "Claude", "noreply@anthropic.com")],
    ],
)
def test_the_hook_refuses_an_ai_author_or_committer(
    identities: list[tuple[str, str, str]],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.setattr(mod, "current_identities", lambda: identities)
    message = tmp_path / "COMMIT_EDITMSG"
    message.write_text("subject\n", encoding="utf-8")
    assert mod.main([str(message)]) == 1
    assert "written by an AI agent" in capsys.readouterr().err


def test_the_hook_needs_a_target_or_a_mode(capsys: pytest.CaptureFixture[str]) -> None:
    with pytest.raises(SystemExit) as stop:
        mod.main([])
    assert stop.value.code == 2
    assert "--scan" in capsys.readouterr().err


# --------------------------------------------------------------------------- a real repository


class Repo:
    """一个临时 git 仓库；不读用户的 git 配置，身份只来自环境变量。"""

    def __init__(self, path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
        self.path = path
        for key, value in {
            "GIT_CONFIG_GLOBAL": "/dev/null",
            "GIT_CONFIG_SYSTEM": "/dev/null",
            "GIT_AUTHOR_NAME": "Jane Doe",
            "GIT_AUTHOR_EMAIL": "jane@example.org",
            "GIT_COMMITTER_NAME": "Jane Doe",
            "GIT_COMMITTER_EMAIL": "jane@example.org",
            "GIT_SEQUENCE_EDITOR": ":",
            "GIT_EDITOR": ":",
        }.items():
            monkeypatch.setenv(key, value)
        monkeypatch.delenv("PRE_COMMIT_TO_REF", raising=False)
        monkeypatch.chdir(path)
        self.git("init", "-q", "-b", "main")

    def git(self, *args: str, stdin: str | None = None) -> str:
        done = subprocess.run(
            ["git", *args],
            cwd=self.path,
            input=stdin,
            capture_output=True,
            text=True,
            check=True,
        )
        return done.stdout

    def commit(self, message: str, name: str = "file") -> str:
        (self.path / name).write_text(message, encoding="utf-8")
        self.git("add", name)
        # --no-verify：测试要造出「绕过了 commit-msg」的提交。
        self.git("commit", "-q", "--no-verify", "-F", "-", stdin=message)
        return self.git("rev-parse", "HEAD").strip()


@pytest.fixture
def repo(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Repo:
    path = tmp_path / "work"
    path.mkdir()
    return Repo(path, monkeypatch)


def test_scan_all_lists_the_commits_with_ai_attribution(
    repo: Repo, capsys: pytest.CaptureFixture[str]
) -> None:
    repo.commit("clean one\n", "a")
    dirty = repo.commit(
        "agent made this\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n", "b"
    )
    repo.commit("clean two\n\nCo-authored-by: Jane Roe <roe@example.org>\n", "c")
    assert mod.main(["--scan", "--all"]) == 1
    out = capsys.readouterr()
    assert f"{dirty[:12]} agent made this" in out.out
    assert "trailer: Co-authored-by: Cursor <cursoragent@cursor.com>" in out.out
    assert "clean one" not in out.out
    assert "clean two" not in out.out
    assert "--amend-head" in out.err


def test_scan_reports_an_ai_author_and_an_ai_committer(
    repo: Repo, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setenv("GIT_AUTHOR_NAME", "Claude")
    monkeypatch.setenv("GIT_AUTHOR_EMAIL", "noreply@anthropic.com")
    monkeypatch.setenv("GIT_COMMITTER_NAME", "Jane Doe (aider)")
    repo.commit("written by an agent\n")
    assert mod.main(["--scan", "--all"]) == 1
    out = capsys.readouterr().out
    assert "author: Claude <noreply@anthropic.com>" in out
    assert "committer: Jane Doe (aider) <jane@example.org>" in out


def test_scan_of_a_clean_history_is_silent(
    repo: Repo, capsys: pytest.CaptureFixture[str]
) -> None:
    repo.commit("one\n", "a")
    repo.commit("two\n\nCo-authored-by: Jane Roe <roe@example.org>\n", "b")
    assert mod.main(["--scan", "--all"]) == 0
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == ""


def test_scan_without_an_argument_checks_only_what_no_remote_has(
    repo: Repo, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    repo.commit(
        "old, already published\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n",
        "a",
    )
    remote = tmp_path / "remote.git"
    subprocess.run(["git", "init", "-q", "--bare", str(remote)], check=True)
    repo.git("remote", "add", "origin", str(remote))
    repo.git("push", "-q", "origin", "main")
    # 已经推出去的提交不查；新提交查。
    assert mod.main(["--scan"]) == 0
    fresh = repo.commit("new\n\nCo-authored-by: Claude <noreply@anthropic.com>\n", "b")
    assert mod.main(["--scan"]) == 1
    out = capsys.readouterr().out
    assert fresh[:12] in out
    assert "old, already published" not in out


def test_scan_takes_a_revision_range(
    repo: Repo, capsys: pytest.CaptureFixture[str]
) -> None:
    repo.commit("base\n\nCo-authored-by: Claude <noreply@anthropic.com>\n", "a")
    repo.commit("clean\n", "b")
    assert mod.main(["--scan", "HEAD~1..HEAD"]) == 0
    assert mod.main(["--scan", "HEAD"]) == 1
    capsys.readouterr()


def test_scan_reports_a_git_failure_with_exit_2(
    repo: Repo, capsys: pytest.CaptureFixture[str]
) -> None:
    repo.commit("one\n")
    assert mod.main(["--scan", "no-such-ref..HEAD"]) == 2
    assert "strip-ai-coauthors: git log" in capsys.readouterr().err


def test_amend_head_cleans_the_message_and_keeps_author_and_tree(
    repo: Repo, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("GIT_AUTHOR_NAME", "Original Author")
    monkeypatch.setenv("GIT_AUTHOR_DATE", "2026-01-02T03:04:05+0800")
    repo.commit("keep\n", "a")
    repo.commit(
        "subject\n\nbody\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n", "b"
    )
    tree = repo.git("rev-parse", "HEAD^{tree}")
    before = repo.git("rev-list", "--count", "HEAD").strip()
    # 修的时候环境里是另一个作者：--amend 要保留原作者和原日期。
    monkeypatch.setenv("GIT_AUTHOR_NAME", "Someone Else")
    monkeypatch.delenv("GIT_AUTHOR_DATE")
    assert mod.main(["--amend-head"]) == 0
    assert (
        repo.git("log", "-1", "--format=%B") == "subject\n\nbody\n\n"
    )  # %B 末尾多一个换行
    assert repo.git("rev-parse", "HEAD^{tree}") == tree
    assert (
        repo.git("log", "-1", "--format=%an|%aI")
        == "Original Author|2026-01-02T03:04:05+08:00\n"
    )
    assert repo.git("rev-list", "--count", "HEAD").strip() == before


def test_amend_head_does_nothing_when_the_message_is_clean(repo: Repo) -> None:
    head = repo.commit("clean\n")
    assert mod.main(["--amend-head"]) == 0
    assert repo.git("rev-parse", "HEAD").strip() == head


def test_amend_head_fixes_a_range_through_rebase_exec(repo: Repo) -> None:
    root = repo.commit("root\n", "a")
    repo.commit("one\n\nCo-authored-by: Cursor <cursoragent@cursor.com>\n", "b")
    repo.commit("two\n\nCo-authored-by: Claude <noreply@anthropic.com>\n", "c")
    assert mod.main(["--scan", "--all"]) == 1
    script = REPO / "scripts" / "strip_ai_coauthors.py"
    repo.git("rebase", root, "--exec", f"python3 {script} --amend-head")
    assert mod.main(["--scan", "--all"]) == 0
    assert repo.git("log", "--format=%s", "--reverse").split() == ["root", "one", "two"]


def test_the_identity_check_follows_git_var(
    repo: Repo, monkeypatch: pytest.MonkeyPatch
) -> None:
    assert mod.ai_identities() == []
    monkeypatch.setenv("GIT_COMMITTER_NAME", "Cursor Agent")
    monkeypatch.setenv("GIT_COMMITTER_EMAIL", "cursoragent@cursor.com")
    assert mod.ai_identities() == ["committer Cursor Agent <cursoragent@cursor.com>"]


# --------------------------------------------------------------------------- the wiring


def _hooks() -> dict[str, dict]:
    config = yaml.safe_load(
        (REPO / ".pre-commit-config.yaml").read_text(encoding="utf-8")
    )
    return {hook["id"]: hook for repo in config["repos"] for hook in repo["hooks"]}


def test_pre_commit_runs_the_script_on_commit_msg_and_on_pre_push() -> None:
    hooks = _hooks()
    msg = hooks["strip-ai-coauthors"]
    assert msg["stages"] == ["commit-msg"]
    assert msg["entry"].endswith("scripts/strip_ai_coauthors.py")
    assert msg["language"] == "system"
    push = hooks["check-no-ai-coauthors"]
    assert push["stages"] == ["pre-push"]
    assert push["entry"].endswith("scripts/strip_ai_coauthors.py --scan")
    assert push["pass_filenames"] is False
    assert push["always_run"] is True


def test_the_other_hooks_do_not_run_on_the_commit_message() -> None:
    config = yaml.safe_load(
        (REPO / ".pre-commit-config.yaml").read_text(encoding="utf-8")
    )
    assert "commit-msg" not in config["default_stages"], (
        "没写 stages 的 hook 会在 commit-msg 阶段对提交说明文件跑一遍"
    )
    assert {"pre-commit", "pre-push"} <= set(config["default_stages"])


def test_make_install_hooks_installs_the_commit_msg_hook() -> None:
    makefile = (REPO / "Makefile").read_text(encoding="utf-8")
    recipe = makefile.split("install-hooks:\n", 1)[1].splitlines()[0]
    for hook_type in ("pre-commit", "pre-push", "commit-msg"):
        assert f"--hook-type {hook_type}" in recipe


@pytest.mark.parametrize(
    "path",
    [
        "docs/workflow.md",
        "docs/workflow.zh-CN.md",
        "docs/release-recovery.md",
        "docs/release-recovery.zh-CN.md",
    ],
)
def test_the_docs_state_the_same_install_command(path: str) -> None:
    text = (REPO / path).read_text(encoding="utf-8")
    assert (
        "pre-commit install --hook-type pre-commit --hook-type pre-push --hook-type commit-msg"
        in text
    )


@pytest.mark.parametrize(
    ("path", "heading"),
    [
        (".github/CONTRIBUTING.md", "### Commit attribution"),
        (".github/CONTRIBUTING.zh-CN.md", "### 提交署名"),
    ],
)
def test_contributing_explains_the_hook(path: str, heading: str) -> None:
    text = (REPO / path).read_text(encoding="utf-8")
    assert heading in text
    section = text.split(heading, 1)[1].split("\n## ", 1)[0]
    assert "scripts/strip_ai_coauthors.py" in section
    assert "--scan --all" in section
    assert "--amend-head" in section
    assert "--scan HEAD" in section, "the section must say what the server-side scan is"


# --------------------------------------------------------------------------- the scan on the server

#: 本机钩子看不到 ``git push --no-verify``，也看不到 github.com 网页上生成的提交。
#: CI 的 tools job 把整条历史再查一遍；下面锁住这一步真的接好、真的查得到。


def _tools_job_runs() -> list[str]:
    workflow = yaml.safe_load(
        (REPO / ".github" / "workflows" / "test.yml").read_text(encoding="utf-8")
    )
    return [str(step.get("run", "")) for step in workflow["jobs"]["tools"]["steps"]]


def _ci_scan_step() -> str:
    """tools job 里跑 ``strip_ai_coauthors.py`` 的那一步的 ``run`` 文本。"""
    steps = [run for run in _tools_job_runs() if "strip_ai_coauthors.py" in run]
    assert len(steps) == 1, (
        "the tools job must have exactly one step that runs the scan"
    )
    return steps[0]


def test_the_tools_job_scans_the_whole_history_of_head() -> None:
    step = _ci_scan_step()
    assert "scripts/strip_ai_coauthors.py --scan HEAD" in step
    # 检出只有一个提交：先补全历史；不拉 tag，免得按 tag 判断的检查在这个 job 里换了环境。
    assert "--unshallow" in step
    assert "--no-tags" in step


def test_make_ci_runs_the_same_scan() -> None:
    makefile = (REPO / "Makefile").read_text(encoding="utf-8")
    recipe = makefile.split("\nci:\n", 1)[1].split("\n\n", 1)[0]
    assert "uv run --frozen python scripts/strip_ai_coauthors.py --scan HEAD" in recipe


@pytest.mark.skipif(shutil.which("bash") is None, reason="the CI step is a bash script")
@pytest.mark.parametrize(
    ("deep_line", "exit_code"),
    [
        ("Co-authored-by: Cursor <cursoragent@cursor.com>", 1),
        ("Co-authored-by: Jane Roe <roe@example.org>", 0),
    ],
)
def test_the_ci_step_reads_the_history_a_one_commit_checkout_leaves_out(
    repo: Repo, tmp_path: Path, deep_line: str, exit_code: int
) -> None:
    # actions/checkout 只取一个提交。带署名的是最老的那个：浅克隆里看不到它。
    repo.commit(f"first\n\n{deep_line}\n", "a")
    repo.commit("second\n", "b")
    repo.commit("third\n", "c")
    clone = tmp_path / "ci"
    subprocess.run(
        ["git", "clone", "-q", "--depth=1", "--no-tags", f"file://{repo.path}", clone],
        check=True,
    )

    def is_shallow() -> str:
        done = subprocess.run(
            ["git", "rev-parse", "--is-shallow-repository"],
            cwd=clone,
            capture_output=True,
            text=True,
            check=True,
        )
        return done.stdout.strip()

    assert is_shallow() == "true"
    script = REPO / "scripts" / "strip_ai_coauthors.py"
    # 照 workflow 里写的原样跑，只把 `uv run python` 换成当前解释器。
    command = _ci_scan_step().replace(
        "uv run python scripts/strip_ai_coauthors.py",
        f"{shlex.quote(sys.executable)} {shlex.quote(str(script))}",
    )
    assert str(script) in command, (
        "the step no longer runs the script as the test expects"
    )
    done = subprocess.run(
        ["bash", "--noprofile", "--norc", "-e", "-c", command],
        cwd=clone,
        capture_output=True,
        text=True,
    )
    assert done.returncode == exit_code, done.stdout + done.stderr
    assert is_shallow() == "false"
    if exit_code:
        assert "first" in done.stdout
        assert "trailer: Co-authored-by: Cursor <cursoragent@cursor.com>" in done.stdout
    else:
        assert done.stdout == ""
