"""上传文件处理工具 — 从 Flask request 提取已验证的图片列表。

供 task.py 和 feedback.py 中的提交端点共用，消除图片处理逻辑重复。

分层防御（与 ``static/js/image-upload.js`` 的客户端阈值对齐，按拒绝时机由
早到晚排列；任何一层 fail 都不会进入下一层）：

第一层：``app.config["MAX_CONTENT_LENGTH"] = MAX_TOTAL_UPLOAD_BYTES + 1 MB``
    在 ``web_ui.py`` 设置。Flask/Werkzeug 在 multipart 解析阶段直接拒绝
    超大请求（返回 413 Request Entity Too Large），避免恶意 100GB 单
    part 先被流到磁盘临时文件再被下游 cap 发现。OWASP "Limit upload
    size" 推荐做法。

第二层：``MAX_FILE_SIZE_BYTES = 10 MB`` 单文件读取硬上限
    本文件 ``file.read(MAX_FILE_SIZE_BYTES + 1)`` 限制 per-part 读取
    字节数。即使第一层被反向代理 / 网关 strip 掉了 ``Content-Length``
    头（导致 ``MAX_CONTENT_LENGTH`` 无法生效），本层仍能阻止"单 part
    无限大 → 进程内存爆"的 OOM 路径。读取后若 ``len(file_content) >
    MAX_FILE_SIZE_BYTES`` 立即丢弃。

第三层：``MAX_IMAGES_PER_REQUEST = 10``（数量预算）+
       ``MAX_TOTAL_UPLOAD_BYTES = 100 MB``（累计字节预算）
    本文件层面的累计限额。客户端 (``MAX_IMAGE_COUNT`` /
    ``MAX_IMAGE_SIZE``) 同值；这层是"客户端被人为绕过 / 直接 curl
    调 API"时的兜底。任何累计超限的请求都会被丢弃后续文件，已通过
    验证的前几张仍正常返回（避免全有或全无导致客户端体验突然中断；
    前端通过 toast 提示用户重试）。

第四层：``validate_uploaded_file`` magic-number / extension / content-scan
    在 ``file_validator.py``。即使尺寸过关也要确认是真图片且无恶意
    内容（脚本注入、php 标签、可执行扩展名等）。
"""

from __future__ import annotations

import base64
import hashlib
import uuid
from pathlib import Path
from typing import Any, Final

from flask import Request

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.file_validator import validate_uploaded_file

logger = EnhancedLogger(__name__)

#: 上传的图片文件要放在名字以它开头的表单字段里（``image_0``、``image_1`` …，区分大小写）。
#: 页面、VS Code 面板和自动重提交都这样发；放在别的字段名里的文件不会被读取（R1071）。
IMAGE_FIELD_PREFIX: Final[str] = "image_"

MAX_IMAGES_PER_REQUEST: int = 10
MAX_TOTAL_UPLOAD_BYTES: int = 100 * 1024 * 1024


MAX_FILE_SIZE_BYTES: int = 10 * 1024 * 1024


def is_image_field(name: str) -> bool:
    """这个表单字段名是放图片文件的字段吗（以 ``IMAGE_FIELD_PREFIX`` 开头）。"""
    return name.startswith(IMAGE_FIELD_PREFIX)


def extract_uploaded_images(
    request: Request, *, include_metadata: bool = False
) -> list[dict[str, Any]]:
    """从 Flask request.files 中提取所有 image_* 文件，返回验证通过的图片列表。

    参数:
        request: Flask 请求对象
        include_metadata: 是否包含额外元数据（safe_filename, file_hash, validation_warnings）

    返回:
        已验证的图片字典列表，每个包含 filename, data(base64), content_type, size

    限额行为：
        - 累计验证通过的图片数到达 ``MAX_IMAGES_PER_REQUEST`` 时，
          后续 ``image_*`` 字段会被跳过并 WARNING 一次（按字段名）。
        - 累计原始字节数达到或即将超过 ``MAX_TOTAL_UPLOAD_BYTES`` 时跳过
          当前/后续字段，确保返回的图片总字节数不会越过服务端预算。
    """
    images: list[dict[str, Any]] = []
    total_bytes = 0
    cap_logged_count = False
    cap_logged_bytes = False
    ignored_fields: list[str] = []
    for key in request.files:
        if not is_image_field(key):
            ignored_fields.append(key)
            continue

        if len(images) >= MAX_IMAGES_PER_REQUEST:
            if not cap_logged_count:
                logger.warning(
                    f"达到单次请求图片数量上限 ({MAX_IMAGES_PER_REQUEST})，"
                    "已丢弃后续 image_* 字段（深度防御，与客户端 MAX_IMAGE_COUNT 对齐）"
                )
                cap_logged_count = True
            continue
        if total_bytes >= MAX_TOTAL_UPLOAD_BYTES:
            if not cap_logged_bytes:
                logger.warning(
                    f"达到单次请求累计字节上限 "
                    f"({MAX_TOTAL_UPLOAD_BYTES // (1024 * 1024)} MB)，"
                    "已丢弃后续 image_* 字段（深度防御）"
                )
                cap_logged_bytes = True
            continue

        file = request.files[key]
        if not file or not file.filename:
            continue
        try:
            file_content = file.read(MAX_FILE_SIZE_BYTES + 1)
            if len(file_content) > MAX_FILE_SIZE_BYTES:
                logger.warning(
                    f"文件超过单文件上限 ({MAX_FILE_SIZE_BYTES // (1024 * 1024)} MB): "
                    f"{file.filename} - 已读 {len(file_content)} bytes，拒绝"
                )
                continue
            if total_bytes + len(file_content) > MAX_TOTAL_UPLOAD_BYTES:
                if not cap_logged_bytes:
                    logger.warning(
                        f"达到单次请求累计字节上限 "
                        f"({MAX_TOTAL_UPLOAD_BYTES // (1024 * 1024)} MB)，"
                        "已丢弃会超过上限的 image_* 字段（深度防御）"
                    )
                    cap_logged_bytes = True
                continue
            validation_result = validate_uploaded_file(
                file_content, file.filename, file.content_type
            )
            if not validation_result["valid"]:
                logger.warning(
                    f"文件验证失败: {file.filename} - {'; '.join(validation_result['errors'])}"
                )
                continue

            if validation_result.get("warnings"):
                logger.info(
                    f"文件验证警告: {file.filename} - {'; '.join(validation_result['warnings'])}"
                )

            original_filename = Path(file.filename.replace("\\", "/")).name
            base64_data = base64.b64encode(file_content).decode("utf-8")
            mime = validation_result["mime_type"] or file.content_type or "image/jpeg"

            entry: dict[str, Any] = {
                "filename": original_filename,
                "data": base64_data,
                "content_type": mime,
                "size": len(file_content),
            }

            if include_metadata:
                entry["safe_filename"] = (
                    f"{uuid.uuid4().hex}{validation_result.get('extension', '.bin')}"
                )
                entry["file_hash"] = hashlib.sha256(file_content).hexdigest()[:16]
                entry["validated_type"] = validation_result["file_type"]
                entry["validation_warnings"] = validation_result["warnings"]

            images.append(entry)
            total_bytes += len(file_content)
            logger.debug(
                f"处理图片: {original_filename} ({len(file_content)} bytes) "
                f"- 类型: {validation_result['file_type']}"
            )
        except Exception as e:
            logger.error(f"处理文件 {file.filename} 时出错: {e}", exc_info=True)
    if ignored_fields:
        # R1071：这些文件没人读，发送方却会收到 200：日志是唯一能让第三方客户端的作者发现
        # 字段名写错的地方。名字来自请求，截短后用 repr 写（不让换行进日志）。
        logger.warning(
            f"已忽略 {len(ignored_fields)} 个字段名不以 {IMAGE_FIELD_PREFIX} 开头的上传文件: "
            f"{[name[:40] for name in ignored_fields[:5]]!r}"
        )
    return images
