# bark_options

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/bark_options.md`](../api/bark_options.md)

Bark 推送的可选参数（R1095）：取值范围、规范化函数，以及把它们写进请求体的入口。

只依赖标准库：``web_ui_routes/notification.py`` 在顶层导入本模块，而那个文件加载时不能
拖入 ``notification_manager`` / ``notification_providers``（R20.10，Web UI 冷启动）。

每个参数为什么是现在这个类型，对照的是 Bark iOS 应用里通知扩展的源码（Processor 目录），
不只是文档：

* ``level`` / ``volume`` / ``call`` / ``isArchive`` 在应用端都按 ``String`` 读取（``as? String``）。
  ``volume`` 发 JSON 数字会被忽略（音量退回默认），``isArchive`` 发布尔值会被忽略（退回应用内
  设置）。所以这几个一律发字符串：``volume`` 是 ``"7"``，``call`` 是 ``"1"``，``isArchive``
  是 ``"1"`` 或 ``"0"``。
* ``ttl`` 的单位是秒，字符串和数字都能读；但 ``ttl <= 0`` 会让应用**完全不保存**这条推送，
  所以 0 在这里只表示"不发送这个参数"。
* ``volume`` 只对 ``level = "critical"`` 有效，所以只在最终的 ``level`` 是 ``critical`` 时才发。
* ``markdown`` 非空时，应用用它渲染出的文字替换通知正文；``body`` 仍要发（推送本身需要正文）。
* 整条推送要装进 APNs 的 4096 字节，超过一个字节整条被拒，而 bark-server 不做任何大小检查，
  推送就这样丢了。所以 ``markdown`` 按剩余字节数截断（``fit_to_bytes``），字节数按 bark-server
  实际写出的样子算（``_encoded_size``）：它用 Go 的 JSON 编码器，把 ``<`` ``>`` ``&`` 写成 6 字节的
  转义；``group`` 同时写进 ``thread-id`` 和自定义字段，占两份。提示词里 ``->``、``&&``、
  ``List<str>`` 很常见，3 KB 里一成这样的字符就多出 1.5 KB。

每个设置的默认值都是"不发送"：全部取默认时，请求体与加入本模块之前逐字节相同。

``bark_retract``（R1096）不是推送参数，不进请求体：它由 Bark 渠道读，决定任务结束时要不要把推送撤下来
（账本见 ``bark_retract.py``）。它放在这张表里，是为了和其余键走同一条路：配置文件、两个模型、
两条路由和设置页都不用为它另写一遍。只有它开着、事件带着任务号时，推送才会多一个 ``id``。

## 函数

### `_text(value: Any) -> str`

字符串原样；数字转成文字；``None``、布尔、列表等其他类型都当空串。

### `_number(value: Any) -> float | None`

数字或数字字符串的有限值；布尔、非数字、``inf``、``nan`` 和大到 float 装不下的整数都是 ``None``。

``None`` 的调用方一律取默认值，与配置段对其他整数设置的处理一致（R791）：读不出来的值回到默认，
只有读得出来的数才钳位。

### `as_flag(value: Any) -> bool`

开关值：布尔原样，数字非零为真（``nan`` 为假），字符串 ``1/true/yes/y/on`` 为真，其余为假。

### `_parse_level(value: Any) -> str | None`

``BARK_LEVELS`` 里的一个（大小写不分，``timesensitive`` 也认）；空白是 ``default``；认不出是 ``None``。

### `_parse_is_archive(value: Any) -> str | None`

``default`` / ``always`` / ``never``；布尔和 ``1/0``、``true/false`` 也认（真是 always）；认不出是 ``None``。

### `_parse_sound(value: Any) -> str | None`

铃声名（字母数字开头，可含 ``._-``，最长 64）；空白是空串；不合规是 ``None``。

### `_parse_image(value: Any) -> str | None`

``http://`` 或 ``https://`` 开头、不含空白、不超过 2048 个字符的地址；空白是空串；不合规是 ``None``。

### `normalize_bark_level(value: Any) -> str`

级别；认不出的值回到 ``default``（配置文件里的笔误不能让这段配置失效，R791）。

### `normalize_bark_is_archive(value: Any) -> str`

存档方式；认不出的值回到 ``default``。

### `normalize_bark_volume(value: Any) -> int`

整数，钳位到 [0, 10]；不是数字时取默认 5。

### `normalize_bark_ttl(value: Any) -> int`

秒数，上限一年；0、负数、不是数字都是 0（不发送，见模块说明里 ``ttl <= 0`` 的后果）。

### `normalize_bark_line(value: Any, limit: int = BARK_LINE_MAX) -> str`

单行文字：空白折成一个空格，去掉控制字符，最多 ``limit`` 个字符。

### `normalize_bark_sound(value: Any) -> str`

铃声名；不合规的值回到空串（不发送）。

### `normalize_bark_image(value: Any) -> str`

图片地址；不合规的值回到空串（不发送）。

### `camel_case_name(key: str) -> str`

配置键在设置页请求里的写法：下划线后的字母大写并去掉下划线，如 ``bark_device_key`` → ``barkDeviceKey``。

### `_readable(name: str, value: Any) -> bool`

### `unusable_option_fields(values: Mapping[str, Any]) -> list[str]`

``values`` 里存在但读不出来的设置名（``None`` 算没给）。

REST 调用方因此得到 400 ``invalid_value`` 和字段名，而不是一次静默的"成功"：``critial``
存成 ``default`` 之后，用户只会奇怪为什么没响（与 R828 对文字设置的处理一致，也是 R1092
对文档里列出的枚举的要求：不在列表里的值被拒绝）。配置文件里的同一个笔误则回到默认
（``normalize_*``），一个写错的值不能让整段配置失效（R791）。

读不出来的意思：文字设置不是字符串；级别、存档方式、铃声、图片认不出；数字设置不是有限数字
（布尔、列表、对象也不行）；开关设置不是布尔、数字或字符串。空白字符串是"没设"，读得出来。
不是 Bark 选项的名字不归这里管，一律放行。

### `_wire_level(level: str) -> str | None`

### `_wire_archive(mode: str) -> str | None`

### `_wire_text(text: str) -> str | None`

### `_wire_flag(on: bool) -> str | None`

### `_wire_seconds(seconds: int) -> int | None`

### `_setting(config: Any, key: str) -> Any`

``config`` 的设置值，规范化过；``config`` 没有这个属性（鸭子类型的配置对象）时取默认。

### `payload_options(config: Any) -> dict[str, Any]`

设置往每条推送里加的 Bark 参数；全部取默认时是 ``{}``。

### `_encoded_size(value: Any) -> int`

``value`` 经 bark-server 编码后的 UTF-8 JSON 字节数（最坏情况）。

Python 的紧凑 JSON 只转义引号、反斜杠和控制字符，非 ASCII 原样保留；Go 的编码器还要加上
``_GO_ESCAPE_EXTRA`` 里的字符。两者对其余字符的写法相同。

### `_payload_size(bark_data: dict[str, Any]) -> int`

bark-server 照 ``bark_data`` 建出的 APNs 请求体里，这些字段占的字节数（不含 ``aps`` 外壳）。

``group`` 在请求体里出现两次（``thread-id`` 和自定义字段），所以多算一份。

### `fit_to_bytes(text: str, limit: int) -> str`

``text`` 放进 JSON 字符串后不超过 ``limit`` 字节；放不下就截断并加 ``…``，一个字也放不下是空串。

按字符截断（不会劈开一个字符），字节数按 bark-server 的编码算（``_encoded_size``：``\n``、
``"`` 占两字节，``<`` ``>`` ``&`` 占六字节）。

### `finish_payload(bark_data: dict[str, Any], config: Any, metadata: Mapping[str, Any] | None) -> None`

事件字段并入请求体之后的两步：``volume``（仅 ``critical``），再是 ``markdown``（按剩余字节）。

必须排在事件字段之后：事件元数据可以把 ``level`` 改成 ``critical``，请求体里其他字段的
大小也要先定下来，``markdown`` 才知道自己还剩多少字节。
