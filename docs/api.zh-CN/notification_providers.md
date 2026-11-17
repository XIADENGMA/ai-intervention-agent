# notification_providers

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/notification_providers.md`](../api/notification_providers.md)

通知提供者实现 - Web/Sound/Bark/System 四种通知方式。

## 函数

### `_is_acceptable_bark_click_url(url: str) -> bool`

判断字符串是否可作为 Bark 点击跳转 URL（任意 ``scheme://`` 形式）。

### `_stripped(value: Any) -> Any`

字符串去掉首尾空白；不是字符串的值原样返回。

### `_bark_url_is_loopback(url: str) -> bool`

Bark provider 内部 helper：判断渲染出的点击 URL 是否回环地址。

### `_coerce_bark_format_value(value: Any) -> str`

把任意 value 转成对 URL 友好的字符串；非标量一律视为空。

### `render_bark_url_template(template: str, params: dict[str, Any]) -> str`

安全渲染 Bark 点击 URL 模板；任何渲染失败都退化为空 URL，不抛异常。

模板是 ``str.format`` 语法，``params`` 里没有的名字原样保留（``{foo}`` 渲染为
``{foo}``）。模板写坏时（括号不成对、``{0}`` / ``{task_id[99]}`` 越界、
``{task_id.foo}`` 取不存在的属性、``{task_id[abc]}`` 用非整数下标、格式说明符
非法）一律记 warning 并返回空串：调用方 ``BarkNotificationProvider.send`` 据此
发出不带点击链接的推送，而不是因为一个异常把整条推送丢掉（此前只接住
``ValueError`` / ``IndexError``，``AttributeError`` / ``TypeError`` 会一路抛到
``send`` 最外层，推送整条没发出去）。

### `create_notification_providers(config) -> dict[NotificationType, BaseNotificationProvider]`

工厂函数：按 web / sound / bark 的开关创建提供者实例。

系统通知的提供者只要环境支持就创建；``system_enabled`` 由
``NotificationManager.send_notification`` 单独检查。

### `initialize_notification_system(config)`

创建提供者并注册到全局 notification_manager

## 类

### `class _LazyHttpx`

延迟加载 httpx，同时保留 ``notification_providers.httpx.X`` 访问形态。

#### 方法

### `class _BarkSafeFormatDict`

str.format_map() 的兜底字典：未命中的 key 原样返回 "{key}"。

#### 方法

### `class BaseNotificationProvider`

通知 Provider 抽象基类。

#### 方法

##### `__init__(self, config)`

##### `send(self, event: NotificationEvent) -> bool`

发送/准备通知。失败返回 False，异常应在内部捕获并降级为 False。

##### `close(self) -> None`

释放资源（可选）。默认无操作。

### `class WebNotificationProvider`

Web 通知 - 把通知数据写进 event.metadata；没有代码读它，页面自己展示通知。

#### 方法

##### `__init__(self, config)`

##### `register_client(self, client_id: str, client_info: dict[str, Any])`

注册 Web 客户端

##### `unregister_client(self, client_id: str)`

注销 Web 客户端

##### `send(self, event: NotificationEvent) -> bool`

准备通知数据到 event.metadata['web_notification_data']

### `class SoundNotificationProvider`

声音通知 - 把音频数据写进 event.metadata；没有代码读它，页面自己播放声音。

#### 方法

##### `__init__(self, config)`

##### `send(self, event: NotificationEvent) -> bool`

准备声音数据到 event.metadata['sound_notification_data']，静音时返回True但不播放

### `class BarkNotificationProvider`

Bark iOS 推送 - 通过 HTTP POST 发送通知到 Bark 服务器。

#### 方法

##### `__init__(self, config)`

初始化 Session 连接池（3次重试）

##### `close(self) -> None`

关闭 HTTP Session，释放连接池资源（幂等）。

##### `retract(self, task_id: str, timeout: float | None = None) -> bool`

任务结束了：把它的推送从手机上撤下来，返回是否有一条删除被服务器接受。

推送还在发送时只是记下"要撤回"，删除由发送它的线程补发（见 ``_post_for_task``）；
没发过推送的任务只是被记为已结束。同一个任务调用多次是安全的。

##### `retract_in_background(self, task_id: str) -> None`

在一个自己的线程里撤回，立刻返回。

调用方（MCP 的事件循环）不会被 Bark 服务器拖住。线程是守护线程，而且不放进通知线程池：
线程池的 worker 不是守护线程，解释器退出时会一直等到它们的请求返回，Bark 服务器不答复时
进程退出就要多等 ``bark_timeout`` 秒（实测：IDE 关窗口，退出慢了整整一个超时）。
退出路径用 ``wait_for_retractions`` 限时地等。线程起不来时抛 ``RuntimeError``。

##### `wait_for_retractions(self, timeout: float) -> bool`

等后台撤回做完，最多 ``timeout`` 秒；返回等的那些线程是否都做完了。

期间新启动的撤回线程也等。时间到了还在跑的线程只被等这一次：它们是守护线程，留给自己
去做，之后的调用不再等它们（退出路径会先后进来好几次，每次都等满，预算就被乘上了几倍）。

##### `send(self, event: NotificationEvent) -> bool`

HTTP POST 发送通知到 Bark，返回成功与否

### `class SystemNotificationProvider`

系统通知 - 通过 plyer 发送桌面通知；macOS 另需 pyobjus（不随包安装）。

#### 方法

##### `__init__(self, config)`

检查 plyer 库是否可用

##### `send(self, event: NotificationEvent) -> bool`

调用 plyer 发送系统通知
