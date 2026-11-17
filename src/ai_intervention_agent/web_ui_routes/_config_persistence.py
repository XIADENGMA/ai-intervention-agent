"""配置接口怎么告诉页面“这次改动没有写进文件”。

``config.toml`` 手改坏一行时解析失败。运行中的服务仍用上一份好配置，之后每次保存都跳过
（``_save_config_immediate`` 记 WARNING 后返回），不会用默认值覆盖文件。页面和 VS Code 面板
里的改动在内存里照常生效。

原先接口仍答 ``200 {"status": "success"}``，页面提示“已保存”，重启后改动却没了，只有日志
里一行。写盘走后台定时器（约三秒），路由看不到写失败，但能看出“文件处于每次写盘都会跳过的状态”。

下列路由在改动交给 ``ConfigManager`` 后，把本函数的返回值展开进成功应答：

* ``/api/update-notification-config``、``/api/update-feedback-config``、
  ``/api/reset-feedback-config``（``notification.py``）；
* ``/api/update-language``（``web_ui.py``）。

判断集中在一处，四个接口对“何时算没写进文件”的回答一致。
"""

from __future__ import annotations

from typing import Any


def persistence_note(config_mgr: Any) -> dict[str, bool]:
    """文件不能收下这次改动时返回 ``{"persisted": False}``，否则 ``{}``。

    ``update_section`` 在 ``on_disk_config_invalid`` 时仍让改动在本进程生效，延迟保存到点
    后跳过。有 ``persisted: false`` 时页面改提示“已生效，没有写进文件”。目录只读、磁盘满等
    写盘失败要到后台线程才真正写，这里看不到。

    字段只会是 ``false``，老客户端不受影响。只认 ``True``：测试里 ``MagicMock`` 的属性
    都会当真值。
    """
    if getattr(config_mgr, "on_disk_config_invalid", False) is True:
        return {"persisted": False}
    return {}
