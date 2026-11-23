# web_ui_mdns

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_mdns.md`](../api/web_ui_mdns.md)

mDNS 生命周期 Mixin，从 WebFeedbackUI 提取。

发布在 ``run()`` 起的 daemon 线程里做。发布之后，另一个 daemon 线程盯着网络
（``watch_network``）：网络变了、电脑睡醒了、或者上一次没发布成，就把 Zeroconf 整个重建一遍再发布。
重建而不是修补，是因为 Zeroconf 只在构造时绑定网卡和多播组，之后换了网络它不会跟着变。

## 函数

### `get_config() -> Any`

Lazy proxy kept patchable for tests and mixin callers.

## 类

### `class MdnsMixin`

mDNS/Zeroconf 服务发布、注销，以及换了网络之后的重新发布。

#### 方法
