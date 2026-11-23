"""web_ui_routes：WebFeedbackUI 路由 Mixin 模块。

把 ``web_ui.py`` 里 ``setup_routes`` 的路由拆成多个 Mixin，由 ``WebFeedbackUI`` 多重继承组合。
每个 Mixin 定义各自的 route-setup 方法；闭包路由通过 ``self`` 访问宿主实例。
"""

from ai_intervention_agent.web_ui_routes.auth import AuthRoutesMixin
from ai_intervention_agent.web_ui_routes.feedback import FeedbackRoutesMixin
from ai_intervention_agent.web_ui_routes.lease import LeaseRoutesMixin
from ai_intervention_agent.web_ui_routes.notification import NotificationRoutesMixin
from ai_intervention_agent.web_ui_routes.skills import SkillRoutesMixin
from ai_intervention_agent.web_ui_routes.static import StaticRoutesMixin
from ai_intervention_agent.web_ui_routes.system import SystemRoutesMixin
from ai_intervention_agent.web_ui_routes.task import TaskRoutesMixin

__all__ = [
    "AuthRoutesMixin",
    "FeedbackRoutesMixin",
    "LeaseRoutesMixin",
    "NotificationRoutesMixin",
    "SkillRoutesMixin",
    "StaticRoutesMixin",
    "SystemRoutesMixin",
    "TaskRoutesMixin",
]
