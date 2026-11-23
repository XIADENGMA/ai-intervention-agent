# Product overview

> 中文版：[`product.zh-CN.md`](product.zh-CN.md)

This page says what AI Intervention Agent does, which features form its core, and how one question travels from your AI to you and back. Product owners and new contributors can start here.

## What the product does

An AI agent sometimes needs a person: a decision, an approval, or a check before it goes on. Without a way to ask, the agent guesses or stops.

AI Intervention Agent gives the agent a way to ask. The agent calls one tool, `interactive_feedback`. You see the question in a web page or in the VS Code sidebar. You reply with text, options, and images, and the agent continues with your reply. When you are away, an auto-reply keeps the agent going.

- **Users:** developers who run AI agents in Cursor, VS Code, Claude Code, and other MCP clients.
- **Job:** answer your AI in seconds, from wherever you are, so the agent neither guesses nor waits for long.
- **Limits:** the AI starts every exchange. The product is not a chat client or a task manager. It runs on your own computer, and the web page listens on this computer only until you change `network_security.bind_interface`.

## Core features

One loop is the product: ask, notify, reply, return. Every other feature keeps the loop running, tunes it, or runs it.

```mermaid
flowchart TB
    subgraph where["Where you answer"]
        page["Web page<br/>desktop or phone"]
        panel["VS Code sidebar panel"]
    end
    subgraph loop["The core loop"]
        direction LR
        ask["1 Ask<br/>the AI sends a question"] --> notify["2 Notify<br/>you hear about it"] --> reply["3 Reply<br/>you answer"] --> back["4 Return<br/>the AI gets your reply"]
    end
    subgraph keep["Keep the agent moving"]
        wait["Countdown and auto-reply"]
        hold["Typing hold and extra time"]
        tabs["One tab for each question"]
        badge["Connection badge"]
    end
    subgraph tune["Tune it"]
        added["Text added to every reply"]
        later["Wording from the 2nd auto-reply"]
        rules["Different text for some questions"]
        bark["Bark options"]
        slash["Skill and command picker"]
    end
    subgraph base["Run it"]
        server["One local server"]
        config["config.toml and environment variables"]
        net["Network rules and ai.local"]
        health["Health check and metrics"]
        look["Languages, themes, installable page"]
    end
    where --> loop
    loop --- keep
    loop --- tune
    loop --- base
```

### The loop

| Step   | What happens                                                                                                              | Where you meet it                                                           |
| ------ | ------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| Ask    | The AI sends a question in Markdown. It can add options and a tab name, and it can show image files from the agent's computer. | The AI sets these in the tool call. See [`mcp_tools.md`](mcp_tools.md). |
| Notify | A new question reaches you on the web page, by sound, through the system, in VS Code, and as a Bark push to your iPhone.  | Settings, **Notifications**                                                 |
| Reply  | You type text, tick options, and attach images. Each question has its own tab.                                            | The web page and the VS Code panel                                          |
| Return | The AI gets your text, the options you ticked, and your images. The first reply to a question wins.                       | The result of the tool call                                                 |

### Keep the agent moving

| Feature                    | What it does                                                                                                                                                                                  | Where you set it |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- |
| Countdown and auto-reply   | When the countdown ends, a reply goes out for you. It holds your typed text, your images, and the options you changed. With none of these, it holds the auto-reply text. The default is 240 seconds. | **Replies**      |
| Typing hold and extra time | While you type, the countdown adds a minute at a time, up to 30 times for each question. A script can also add time with `POST /api/tasks/{id}/extend`, 3 times for each question.            | No setting       |
| One tab for each question  | Each question has its own countdown and its own saved draft.                                                                                                                                  | No setting       |
| Connection badge           | A small badge says Live, Reconnecting, or Offline, so you know whether the page is in sync with the server. The page reconnects by itself.                                                    | No setting       |

### Tune it

| Feature                           | What it does                                                                                                      | Where you set it                    |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| Text added to every reply         | A sentence at the end of each reply. The default asks the AI to keep calling the tool.                            | **Replies**                         |
| Wording from the 2nd auto-reply   | From the 2nd auto-reply in a row, the AI reads the next sentence of a list you write.                             | **Replies**, fold                   |
| Different text for some questions | A rule replaces the added text for questions with a given task phase or tab name.                                 | **Replies**, fold                   |
| Bark options                      | Alert level, ringtone, group, icon, and what a tap does.                                                          | **Notifications**, **More options** |
| Skill and command picker          | Type `/` in the reply box to insert a skill or a command.                                                         | `feedback.skill_dirs`               |
| Local images                      | A question can show image files that sit on the agent's computer.                                                 | `feedback.local_image_dirs`         |

### Run it

| Feature                  | What it does                                                                                                                      | Where you set it                                              |
| ------------------------ | --------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| Config file              | One `config.toml`. Most edits apply within about 2 seconds, without a restart.                                                    | **General**, and [`configuration.md`](configuration.md)       |
| Network access           | The page listens on this computer only. Set `bind_interface` to share it on your network. Other devices sign in with a token. The name `ai.local` then works where the network allows it. | `network_security`, `mdns`                                    |
| Health check and metrics | `GET /api/health` tells a script whether the server is up. Prometheus metrics and Grafana dashboards are ready to use.            | [`observability/README.md`](observability/README.md)          |
| Languages and themes     | English, Simplified Chinese, and Traditional Chinese. Light, dark, or the theme of your system.                                   | **General** for the language, the theme button for the theme  |
| Installable page         | The page installs as an app on a phone or a computer.                                                                             | Your browser                                                  |

## How one question flows

```mermaid
flowchart TD
    A(["AI needs a decision"]) --> B["AI calls interactive_feedback<br/>question, options, images"]
    B --> C["Server adds the question<br/>and starts the web page if needed"]
    C --> D["You get a notification"]
    C --> E["The question opens in a tab<br/>with a countdown"]
    D --> F{"Do you reply before<br/>the countdown ends?"}
    E --> F
    F -- Yes --> G["Your reply<br/>text, options, images"]
    F -- No --> H{"Are you typing?"}
    H -- Yes --> I["Typing hold<br/>adds a minute, up to 30 times"]
    I --> F
    H -- No --> J["Auto-reply<br/>your draft, or the auto-reply text"]
    G --> K["The AI gets the reply"]
    J --> K
    K --> L(["The AI continues"])
```

What the AI gets back:

- **Your reply:** your text, the options you ticked, and your images.
- **An auto-reply:** what you left in the tab (text, images, and options you changed). With nothing left, it gets the auto-reply text. If nobody answers again, later auto-replies can use other sentences.
- **A server error or a timeout:** the auto-reply text. After repeated failures, a message that names the cause and tells the AI to stop.

## Decisions that keep the product small

- **One tool.** The server offers `interactive_feedback` and no other tool.
- **One server, two front ends.** The web page and the VS Code panel talk to the same server, so they show the same questions. Answer in either one.
- **Settings follow your goal.** Both settings screens have **Notifications** and **Replies**. The web page adds **General**, and the VS Code panel adds **Config file**. Rare options sit in folds. Both screens fold **More options** (Bark), **Wording from the 2nd auto-reply**, and **Different text for some questions**. Only the web page has **Notification check** and **Keyboard shortcuts**.
- **One vocabulary.** The screens say question, reply, auto-reply, and tab. Config keys and API fields keep their old names, such as `resubmit_prompt` and `frontend_countdown`, so old files and scripts still work.
- **No dead controls.** The old "mobile optimization" switch did nothing, so no settings screen shows it. The `mobile_optimized` key stays in `config.toml` so old files still load.
- **Safe defaults.** Out of the box, the page listens on this computer only, Bark is off, and the countdown is 240 seconds.

## More detail

- Setup and every key: [`configuration.md`](configuration.md)
- Tool input and output: [`mcp_tools.md`](mcp_tools.md)
- Components and sequence diagrams: [`architecture.md`](architecture.md)
- Problems and fixes: [`troubleshooting.md`](troubleshooting.md)
