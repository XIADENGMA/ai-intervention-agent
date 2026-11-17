# notification_models

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/notification_models.md`](../api/notification_models.md)

通知领域模型：枚举与事件结构（避免 manager/provider 循环依赖）。

## 类

### `class NotificationType`

通知类型枚举：WEB(浏览器)、SOUND(声音)、BARK(iOS推送)、SYSTEM(系统)

### `class NotificationTrigger`

通知触发时机：立即/延迟/重复/反馈收到/错误。

``NotificationManager`` 只处理 ``IMMEDIATE`` 和 ``DELAYED``。其余三个值的事件只入队，
不会触发发送。

### `class NotificationPriority`

通知优先级。事件上存着这个值，但发送流程不读它：它不影响路由、降级和节流。

### `class NotificationEvent`

通知事件 - 封装一次通知的标题/消息/类型/触发时机/重试信息。

#### 方法

##### `coerce_none_metadata(cls, v: Any) -> dict[str, Any]`
