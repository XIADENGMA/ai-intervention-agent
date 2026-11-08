"""配置接口怎么告诉页面“这次改动没有写进文件” — 一个字段，一处判断（R1065 / R1069）。

``config.toml`` 常被手改，写错一行（比如单独一行 ``this is not valid toml``）就解析不了。
运行中的服务能扛住（R783）：加载失败后内存里保留上一份好配置，之后每次保存都跳过
（``_save_config_immediate`` 记一条 WARNING 就返回），不用默认值覆盖人家的文件。
页面和 VS Code 面板里的改动在运行中的进程里照常生效。

没人告诉用户的是：接口照样答 ``200 {"status": "success"}``，页面于是提示“已保存”，重启后
改动却不见了，只有日志里有一行。写盘是延迟的（后台定时器，三秒），路由看不到写失败；但**看得到**
“文件现在处于每次写盘都会被跳过的状态”。

用这个函数的路由，在改动已经交给 ``ConfigManager`` 之后，把它的返回值展开进成功的应答里：

* ``/api/update-notification-config``、``/api/update-feedback-config``、
  ``/api/reset-feedback-config``（R1065，``notification.py``）；
* ``/api/update-language``（R1069，``web_ui.py``）。

这里只有一处判断，所以四个接口对“什么时候算没写进文件”的回答永远一样。
"""

from __future__ import annotations

from typing import Any


def persistence_note(config_mgr: Any) -> dict[str, bool]:
    """``{"persisted": False}`` when the config file cannot take the change just made, else ``{}``。

    ``update_section`` 在文件解析不了（``ConfigManager.on_disk_config_invalid``）时照常返回：改动
    在本进程里生效，延迟保存到点后记一条 WARNING 就跳过（R783）。接口原来对此照样答
    “已更新”，页面于是提示“已保存”，重启后改动却不见了。有这个字段时页面改提示“已生效，没有写进
    文件”。写盘失败（目录只读、磁盘已满）要到后台线程真正写的时候才知道，这里看不到，不算。

    字段只会是 ``false``：正常的应答和以前一模一样，读应答的老客户端不会因此出错。

    只认 ``True``：测试里常把配置管理器换成 ``MagicMock``，它的任何属性都是真值。
    """
    if getattr(config_mgr, "on_disk_config_invalid", False) is True:
        return {"persisted": False}
    return {}
