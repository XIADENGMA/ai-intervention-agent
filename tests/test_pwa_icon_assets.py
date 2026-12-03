"""PWA 图标文件须与 manifest、HTML 和 CSS 引用一致。

锁住：声明的 PNG/ICO/SVG 存在；maskable 与 any 字节不同，maskable 的四角不透明；
多尺寸 ICO；VS Code 与主包 ``icon.svg`` 等镜像字节一致。
Apple-touch 细节见 ``tests/test_pwa_apple_touch_icon_r723.py``。

仅校验磁盘资产，不重新渲染；改 SVG 后须跑 ``scripts/generate_pwa_icons.py``。

The Rust cutover removed the Python code that this file tested. The default notification sound is now read from ``sound.rs``. The route scan skips the page build, which the binary embeds. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import hashlib
import json
import re
import struct
from collections.abc import Iterable
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ICONS_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "icons"
MANIFEST_PATH = ICONS_DIR / "manifest.webmanifest"
TEMPLATE_PATH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
)
STATIC_JS_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
VSCODE_PACKAGE_PATH = REPO_ROOT / "packages" / "vscode" / "package.json"
SOUND_RS = REPO_ROOT / "crates" / "aiia-ui-core" / "src" / "sound.rs"

WEB_ASSET_RE = re.compile(
    r"""["'](?P<path>/(?:static|icons|sounds|fonts)/[^"'?#]+|/manifest\.webmanifest|/notification-service-worker\.js)"""
)

# CSS 中 ``url(/static/...)`` / ``url(/icons/...)`` 没有引号的形式
# （也允许 ``url("...")`` / ``url('...')``），单独识别。
WEB_ASSET_CSS_URL_RE = re.compile(
    r"""url\(\s*["']?(?P<path>/(?:static|icons|sounds|fonts)/[^"'?#)\s]+)["']?\s*\)"""
)


def _png_dimensions(path: Path) -> tuple[int, int]:
    """读取 PNG IHDR 宽高，不引入 Pillow 依赖。"""
    data = path.read_bytes()
    assert data.startswith(b"\x89PNG\r\n\x1a\n"), f"{path.name} 不是 PNG 文件"
    return struct.unpack(">II", data[16:24])


def _icons_path_from_src(src: str) -> Path:
    assert src.startswith("/icons/"), f"PWA icon src 必须是 /icons/ 路径：{src!r}"
    rel = src.removeprefix("/icons/")
    assert "/" not in rel and ".." not in rel, (
        f"PWA icon src 不应包含子路径或穿越：{src!r}"
    )
    return ICONS_DIR / rel


def _web_route_to_path(route: str) -> Path:
    """把 ``/static/...`` 与 ``/icons/...`` 映射到 ``src/ai_intervention_agent/`` 下路径。"""
    pkg_root = REPO_ROOT / "src" / "ai_intervention_agent"
    clean = route.rstrip("/")
    if clean == "/manifest.webmanifest":
        return MANIFEST_PATH
    if clean == "/notification-service-worker.js":
        return STATIC_JS_DIR / "notification-service-worker.js"
    return pkg_root / clean.lstrip("/")


def _production_web_sources() -> Iterable[Path]:
    """返回浏览器会加载的全部 web 源文件。

    范围：``templates/web_ui.html``、``static/js/*.js`` 和 ``static/css/*.css``。
    CSS 里的 ``url(/static/...)`` 和 ``url(/icons/...)`` 一旦失效，背景图就会消失，
    所以 CSS 也要扫。

    ``*.min.js`` 不扫，原因有两个：

    * 项目自己的 ``*.min.js``（``app.min.js``、``i18n.min.js`` 等）由
      ``scripts/minify_assets.py`` 从同名源文件压缩生成，资源引用与源文件一致，
      扫源文件就够了；
    * 第三方的 ``*.min.js``（``prism.min.js``、``lottie.min.js`` 等）里的字符串由
      上游负责，不属于本项目的资源检查。它们内部若有路径引用，应该在上游修，
      这里扫到只会是噪声。

    ``static/js/prism-components/*.js`` 也不扫：Prism 的 ``Prism.plugins.autoloader``
    在运行时按检测到的语言拼出子语言路径，这些路径不会作为字面量出现在源码里。
    """

    yield TEMPLATE_PATH
    for path in sorted(STATIC_JS_DIR.glob("*.js")):
        if path.name.endswith(".min.js"):
            continue
        yield path
    static_css_dir = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css"
    if static_css_dir.is_dir():
        for path in sorted(static_css_dir.glob("*.css")):
            if path.name.endswith(".min.css"):
                continue
            yield path


def test_manifest_icon_files_exist_and_match_declared_png_sizes() -> None:
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    icons = manifest.get("icons")
    assert isinstance(icons, list) and icons, "manifest.webmanifest 必须声明 icons"

    purposes = set()
    for icon in icons:
        assert isinstance(icon, dict), "manifest icons 条目必须是对象"
        src = str(icon.get("src", ""))
        icon_path = _icons_path_from_src(src)
        assert icon_path.is_file(), f"manifest 引用的 PWA 图标文件不存在：{src}"

        purpose = str(icon.get("purpose", "any"))
        purposes.update(part.strip() for part in purpose.split())

        if icon.get("type") == "image/png":
            sizes = str(icon.get("sizes", ""))
            match = re.fullmatch(r"(\d+)x(\d+)", sizes)
            assert match, f"PNG icon 必须声明固定尺寸：{src} sizes={sizes!r}"
            expected = (int(match.group(1)), int(match.group(2)))
            assert _png_dimensions(icon_path) == expected, (
                f"{src} 实际尺寸与 manifest sizes 不一致"
            )

    assert "maskable" in purposes, "PWA manifest 必须包含 maskable 图标"


def test_manifest_covers_pwa_installation_icon_sizes() -> None:
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    icons = [icon for icon in manifest.get("icons", []) if isinstance(icon, dict)]

    # 每个尺寸可能同时被 any / maskable 两条 entry 占用，按 (size, purpose)
    # 索引避免后加入的 entry 把前一条覆盖掉。
    by_size_purpose: dict[tuple[str, str], dict] = {}
    for icon in icons:
        sizes = str(icon.get("sizes"))
        for purpose in str(icon.get("purpose", "any")).split():
            by_size_purpose[(sizes, purpose)] = icon

    for size in ("72x72", "96x96", "128x128", "144x144", "192x192", "512x512"):
        icon = by_size_purpose.get((size, "any"))
        assert icon is not None, f"PWA manifest 应覆盖常见安装图标尺寸（any）：{size}"
        assert icon.get("type") == "image/png", f"{size} any PWA icon 应使用 PNG"

    # Lighthouse PWA audit 推荐 192 与 512 两档都提供 maskable，
    # 缺 192 maskable 会让 Android Chrome 把 512 下采样到 192 启动器槽位 → 毛刺。
    for size in ("192x192", "512x512"):
        maskable = by_size_purpose.get((size, "maskable"))
        assert maskable is not None, (
            f"PWA manifest 必须提供 {size} maskable 图标（Lighthouse PWA audit 推荐）"
        )
        assert maskable.get("type") == "image/png", (
            f"{size} maskable icon 应使用 PNG（W3C maskable spec 要求实色画布）"
        )


def test_web_ui_icon_links_reference_existing_assets() -> None:
    template = TEMPLATE_PATH.read_text(encoding="utf-8")
    hrefs = re.findall(r'href="(/icons/[^"]+)"', template)
    assert hrefs, "web_ui.html 应声明 favicon / apple-touch-icon / mask-icon"

    for href in hrefs:
        # icon URL 带 ``?v={{ version }}`` cache-busting query；
        # 测试只关心物理文件是否存在，需要剥掉 query string + Jinja2 模板片段。
        pure_path = href.split("?", 1)[0]
        assert _icons_path_from_src(pure_path).is_file(), (
            f"HTML 引用的图标文件不存在：{href}（剥离 query 后路径：{pure_path}）"
        )


def test_favicon_ico_asset_exists_for_browser_default_request() -> None:
    icon_path = ICONS_DIR / "icon.ico"
    assert icon_path.is_file(), "/favicon.ico 路由依赖 icons/icon.ico，文件必须存在"
    header = icon_path.read_bytes()[:6]
    assert header[:4] == b"\x00\x00\x01\x00", "icons/icon.ico 必须是 ICO 文件"
    assert int.from_bytes(header[4:6], "little") >= 1, "ICO 文件至少需要包含一个图标"


def test_production_web_asset_routes_reference_existing_files() -> None:
    missing: list[str] = []
    for source in _production_web_sources():
        text = source.read_text(encoding="utf-8")
        for match in WEB_ASSET_RE.finditer(text):
            route = match.group("path")
            if route.startswith("/static/js/wasm/"):
                # the page build, embedded in the binary; ``s1b_wasm_route.rs`` holds it
                continue
            path = _web_route_to_path(route)
            if not path.exists():
                missing.append(f"{source.relative_to(REPO_ROOT)} -> {route}")
        # CSS 文件还要扫 ``url(...)`` 形式的引用（无引号或单/双引号都算）
        if source.suffix == ".css":
            for match in WEB_ASSET_CSS_URL_RE.finditer(text):
                route = match.group("path")
                path = _web_route_to_path(route)
                if not path.exists():
                    missing.append(f"{source.relative_to(REPO_ROOT)} -> url({route})")

    assert not missing, "生产 Web 源码引用了不存在的静态资产：\n  " + "\n  ".join(
        missing
    )


def test_vscode_package_declared_icon_assets_exist() -> None:
    pkg = json.loads(VSCODE_PACKAGE_PATH.read_text(encoding="utf-8"))
    vscode_dir = VSCODE_PACKAGE_PATH.parent

    icon = pkg.get("icon")
    assert isinstance(icon, str) and icon, "VS Code package.json 必须声明 icon"
    assert (vscode_dir / icon).is_file(), f"VS Code 扩展 icon 文件不存在：{icon}"

    containers = pkg.get("contributes", {}).get("viewsContainers", {})
    for entries in containers.values():
        for entry in entries:
            declared_icon = entry.get("icon")
            if declared_icon:
                assert (vscode_dir / declared_icon).is_file(), (
                    f"VS Code activity bar icon 文件不存在：{declared_icon}"
                )


def test_vscode_package_literal_file_entries_exist() -> None:
    """VS Code package.json.files 的源码/资源字面量应在仓库中存在。"""
    pkg = json.loads(VSCODE_PACKAGE_PATH.read_text(encoding="utf-8"))
    vscode_dir = VSCODE_PACKAGE_PATH.parent
    missing: list[str] = []

    for entry in pkg.get("files", []):
        assert isinstance(entry, str), "package.json files 条目必须是字符串"
        if any(ch in entry for ch in "*?["):
            # dist/**/*.js 等构建产物 glob 由 npm run compile/package 验证。
            continue
        if not (vscode_dir / entry).exists():
            missing.append(entry)

    assert not missing, (
        "VS Code package.json.files 声明了不存在的源码/资源：\n  "
        + "\n  ".join(missing)
    )


def test_default_notification_sound_asset_exists_and_is_wav() -> None:
    sound_path = REPO_ROOT / "src" / "ai_intervention_agent" / "sounds" / "deng.wav"
    assert sound_path.is_file(), "默认通知声音 /sounds/deng.wav 必须随仓库发布"
    data = sound_path.read_bytes()
    assert data[:4] == b"RIFF" and data[8:12] == b"WAVE", (
        "sounds/deng.wav 必须是浏览器可解码的 WAV 文件"
    )

    source = SOUND_RS.read_text(encoding="utf-8")
    assert 'pub const DEFAULT_URL: &str = "/sounds/deng.wav";' in source
    assert "deng.mp3" not in source, "默认通知声音不应再引用缺失的 deng.mp3"


# ──────────────────────────────────────────────────────────────────────────
# 下面的测试各锁一处图标资产的回归；docstring 写明锁的是哪一处。
# ──────────────────────────────────────────────────────────────────────────


def _ico_image_sizes(path: Path) -> list[tuple[int, int]]:
    """读取 ICO 文件的目录区，返回内嵌图像的 ``(width, height)`` 列表。

    ICO 由 6 字节文件头和 N 个 16 字节目录项组成。目录项里的宽或高为 0，表示 256
    （尺寸只占 1 个字节，放不下 256）。
    """

    data = path.read_bytes()
    if len(data) < 6:
        return []
    reserved, image_type, num_images = struct.unpack("<HHH", data[:6])
    sizes: list[tuple[int, int]] = []
    for i in range(num_images):
        entry = data[6 + i * 16 : 6 + (i + 1) * 16]
        if len(entry) < 16:
            break
        width = entry[0] or 256
        height = entry[1] or 256
        sizes.append((width, height))
    return sizes


def test_favicon_ico_contains_required_multi_sizes() -> None:
    """``icons/icon.ico`` 必须是多尺寸 ICO，至少含 16×16 和 32×32。

    曾经有一次改动，把 16+32 的双尺寸 ICO 换成了只有 32×32 的单尺寸 ICO。
    浏览器标签页用 16×16 的槽位，只能把 32×32 缩小，图标明显发糊，
    用户看到的就是“PWA 图标不对”。这个测试防止单尺寸 ICO 再次进入主分支。
    """

    icon_path = ICONS_DIR / "icon.ico"
    sizes = _ico_image_sizes(icon_path)
    assert sizes, f"icon.ico 解析失败或不含图像目录：{icon_path}"

    width_set = {w for (w, _) in sizes}
    required = {16, 32}
    missing = required - width_set
    assert not missing, (
        f"icon.ico 必须至少包含 16×16 与 32×32 双尺寸（浏览器 tab 槽 16，桌面 32），"
        f"当前 ICO 实际尺寸 = {sorted(width_set)}，缺失 = {sorted(missing)}"
    )

    assert len(sizes) >= 2, (
        f"icon.ico 必须是 multi-size ICO（至少 2 个尺寸），当前只有 {len(sizes)} 个"
    )


def test_maskable_icon_distinct_from_any_icon() -> None:
    """``icon-maskable-{192,512}.png`` 与对应的 any 版本，字节必须不同。

    W3C 的 maskable 规范要求：maskable 图标的底色铺满整张画布，主体落在中心 80% 的
    安全区内。any 图标可以保留透明角，主体也可以延伸到边缘。两者的视觉设计不同，
    不能是同一份字节。如果把 maskable PNG 做成 any PNG 的副本，两边的要求会同时被破坏：
    maskable 出现透明角，any 的主体被压小。

    192 和 512 两档都要查：脚本出错或渲染回退时，192 的 maskable 同样可能与 any 字节相同。
    """

    pairs = (
        (ICONS_DIR / "icon-192.png", ICONS_DIR / "icon-maskable-192.png", "192x192"),
        (ICONS_DIR / "icon-512.png", ICONS_DIR / "icon-maskable-512.png", "512x512"),
    )
    for any_path, maskable_path, size_label in pairs:
        assert any_path.is_file(), f"missing: {any_path}"
        assert maskable_path.is_file(), f"missing: {maskable_path}"

        any_hash = hashlib.sha256(any_path.read_bytes()).hexdigest()
        maskable_hash = hashlib.sha256(maskable_path.read_bytes()).hexdigest()
        assert any_hash != maskable_hash, (
            f"{maskable_path.name} 与 {any_path.name} ({size_label}) 字节完全"
            "相同——maskable 与 any purpose 的视觉设计必须独立。请运行 "
            "`uv run python scripts/generate_pwa_icons.py` 从 "
            "icons/icon-maskable.svg 重新生成 maskable PNG。"
        )


def _decode_png_pixels(path: Path) -> tuple[int, int, int, bytearray]:
    """解码 PNG，返回 ``(width, height, bytes_per_pixel, pixels)``（不依赖 Pillow）。

    这是最小实现：只读 IDAT 块，再还原 PNG 的行过滤。只支持 8 位、非交错的 RGBA
    （``color_type=6``，每像素 4 字节）和 RGB（``color_type=2``，每像素 3 字节，
    没有 alpha 通道）；其他格式抛出 ``ValueError``。
    """

    import zlib

    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"{path.name} 不是 PNG")
    width, height = struct.unpack(">II", data[16:24])
    bit_depth = data[24]
    color_type = data[25]
    interlace = data[28]
    if color_type not in (2, 6) or bit_depth != 8 or interlace != 0:
        raise ValueError(
            f"{path.name} 必须是 RGB/RGBA 8-bit 非交错 PNG（实际 ct={color_type} "
            f"bd={bit_depth} interlace={interlace}）"
        )
    bpp = 4 if color_type == 6 else 3

    idat = b""
    pos = 8
    while pos < len(data):
        chunk_len = struct.unpack(">I", data[pos : pos + 4])[0]
        chunk_type = data[pos + 4 : pos + 8]
        chunk_data = data[pos + 8 : pos + 8 + chunk_len]
        pos += 12 + chunk_len
        if chunk_type == b"IDAT":
            idat += chunk_data

    raw = zlib.decompress(idat)
    bytes_per_row = bpp * width + 1  # +1 for filter byte
    pixels = bytearray()
    prev_row = bytes(width * bpp)
    for y in range(height):
        row_start = y * bytes_per_row
        filter_byte = raw[row_start]
        row = bytearray(raw[row_start + 1 : row_start + bytes_per_row])
        if filter_byte == 0:
            pass
        elif filter_byte == 1:  # Sub
            for i in range(bpp, len(row)):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif filter_byte == 2:  # Up
            for i in range(len(row)):
                row[i] = (row[i] + prev_row[i]) & 0xFF
        elif filter_byte == 3:  # Average
            for i in range(len(row)):
                left = row[i - bpp] if i >= bpp else 0
                up = prev_row[i]
                row[i] = (row[i] + ((left + up) // 2)) & 0xFF
        elif filter_byte == 4:  # Paeth
            for i in range(len(row)):
                left = row[i - bpp] if i >= bpp else 0
                up = prev_row[i]
                up_left = prev_row[i - bpp] if i >= bpp else 0
                p = left + up - up_left
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - up_left)
                if pa <= pb and pa <= pc:
                    pred = left
                elif pb <= pc:
                    pred = up
                else:
                    pred = up_left
                row[i] = (row[i] + pred) & 0xFF
        else:
            raise ValueError(f"未知 PNG filter type: {filter_byte}")
        pixels.extend(row)
        prev_row = bytes(row)

    return width, height, bpp, pixels


def _png_alpha_at(path: Path, points: list[tuple[int, int]]) -> list[int]:
    """读取 PNG 指定坐标点的 alpha 值；RGB PNG 没有 alpha 通道，按完全不透明 255 计。"""

    width, _height, bpp, pixels = _decode_png_pixels(path)
    return [pixels[(y * width + x) * bpp + 3] if bpp == 4 else 255 for x, y in points]


def test_maskable_icon_has_opaque_canvas() -> None:
    """``icon-maskable-{192,512}.png`` 的整张画布必须不透明，四角不能透明。

    W3C maskable 规范：操作系统会按自己的形状（圆形、squircle、水滴等）裁切图标。
    透明角裁切后会留下空洞，与系统其他图标不一致。测试只采样 8 个点：四个角，
    以及离每个角 5 像素的四个点（不读全图，省 CI 时间）。任何一点的 alpha 低于 250
    就失败。

    192 和 512 两档都要查：192 的 maskable 渲染时如果 stride padding 出错，
    也可能在四角留下半透明像素。
    """

    expected_sizes = {
        "icon-maskable-192.png": 192,
        "icon-maskable-512.png": 512,
    }

    for filename, expected in expected_sizes.items():
        path = ICONS_DIR / filename
        width, height = _png_dimensions(path)
        assert width == height == expected, (
            f"{filename} 尺寸应为 {expected}×{expected}，实际 {width}×{height}"
        )

        corners = [
            (0, 0),
            (width - 1, 0),
            (0, height - 1),
            (width - 1, height - 1),
            (5, 5),
            (width - 6, 5),
            (5, height - 6),
            (width - 6, height - 6),
        ]
        alphas = _png_alpha_at(path, corners)
        transparent_corners = [
            pt for pt, a in zip(corners, alphas, strict=True) if a < 250
        ]
        assert not transparent_corners, (
            f"{filename} 不应有透明角落（W3C maskable spec：OS 蒙板裁切后会留空洞）。"
            f"以下采样点 alpha < 250: {transparent_corners}"
        )


def test_apple_touch_icon_has_opaque_corners() -> None:
    """``apple-touch-icon.png`` 角落必须不透明。

    iOS 的 ``Add to Home Screen`` 把 apple-touch-icon 直接合成到主屏幕，不处理
    alpha 透明度：透明的地方会被填成黑色，图标四周出现黑边，与系统其他图标不一致。
    """

    path = ICONS_DIR / "apple-touch-icon.png"
    width, height = _png_dimensions(path)
    assert width == height == 180, (
        f"apple-touch-icon.png 尺寸应为 180×180（iOS Safari 添加到主屏幕硬性要求），"
        f"实际 {width}×{height}"
    )

    corners = [(0, 0), (width - 1, 0), (0, height - 1), (width - 1, height - 1)]
    alphas = _png_alpha_at(path, corners)
    transparent_corners = [pt for pt, a in zip(corners, alphas, strict=True) if a < 250]
    assert not transparent_corners, (
        "apple-touch-icon.png 角落必须不透明（iOS 不处理 alpha，透明处会被填成黑色）。"
        f"以下角落 alpha < 250: {transparent_corners}"
    )


def test_maskable_source_svg_exists_and_distinct_from_any_svg() -> None:
    """maskable 必须有独立的 SVG 源，不能与 any purpose 共用。

    检查 ``src/ai_intervention_agent/icons/icon-maskable.svg`` 存在，并且与
    ``src/ai_intervention_agent/icons/icon.svg`` 字节不同。这是脚本
    ``scripts/generate_pwa_icons.py`` 的输入约定：maskable.svg 丢失时，``--check`` 会立即报错；
    如果有人把 ``icon.svg`` 复制成 ``icon-maskable.svg``，两边会生成字节相同的 PNG，
    就回到了 maskable 与 any 不分的旧问题。
    """

    any_svg = ICONS_DIR / "icon.svg"
    maskable_svg = ICONS_DIR / "icon-maskable.svg"
    assert any_svg.is_file(), f"missing: {any_svg}"
    assert maskable_svg.is_file(), (
        f"missing: {maskable_svg}（PWA maskable 必须独立 SVG 源；"
        "见 scripts/generate_pwa_icons.py 文档头）"
    )

    any_hash = hashlib.sha256(any_svg.read_bytes()).hexdigest()
    maskable_hash = hashlib.sha256(maskable_svg.read_bytes()).hexdigest()
    assert any_hash != maskable_hash, (
        "icon-maskable.svg 与 icon.svg 字节完全相同——必须为 maskable 重新设计"
        "（实色背景 + 主体缩到中心 80% safe zone 内）。"
    )


def test_icon_svg_byte_parity_between_web_and_vscode() -> None:
    """``src/ai_intervention_agent/icons/icon.svg`` 与 ``packages/vscode/icon.svg`` 必须字节相同。

    ``packages/vscode/`` 是 VS Code 扩展的打包根目录，``vsce package`` 不会引用目录外的
    ``../../src/ai_intervention_agent/icons/icon.svg``，所以扩展必须带自己的副本。
    两份副本没有字节级检查，迟早会一边更新、一边被遗忘：声明都对，字节却对不上。

    ``tests/test_tri_state_panel_parity.py`` 已经为 tri-state-panel 的 JS 和 CSS 做了
    同样的字节检查，这个测试把它扩展到 icon.svg。以后若再有两份镜像文件，
    请复用同一种字节检查，不要各写一套。
    """

    web_svg = ICONS_DIR / "icon.svg"
    vscode_svg = REPO_ROOT / "packages" / "vscode" / "icon.svg"
    assert web_svg.is_file(), f"missing: {web_svg}"
    assert vscode_svg.is_file(), f"missing: {vscode_svg}"

    web_hash = hashlib.sha256(web_svg.read_bytes()).hexdigest()
    vscode_hash = hashlib.sha256(vscode_svg.read_bytes()).hexdigest()
    assert web_hash == vscode_hash, (
        f"icon.svg byte parity 失败：\n"
        f"  src/ai_intervention_agent/icons/icon.svg  sha256 = {web_hash[:32]}…\n"
        f"  packages/vscode/icon.svg                  sha256 = {vscode_hash[:32]}…\n"
        f"  修法：把 src/ai_intervention_agent/icons/icon.svg 复制到 packages/vscode/icon.svg "
        f"（cp src/ai_intervention_agent/icons/icon.svg packages/vscode/icon.svg）。两边任何一边修改"
        f"必须同步，与 tests/test_tri_state_panel_parity.py 同源策略。"
    )


def test_lottie_sprout_byte_parity_between_web_and_vscode() -> None:
    """``static/lottie/sprout.json`` 与 ``packages/vscode/lottie/sprout.json`` 必须字节相同。

    理由与 icon.svg 相同：两份文件是同一个 Lottie 动画，没有字节级检查就会慢慢漂移。
    """

    web_lottie = (
        REPO_ROOT
        / "src"
        / "ai_intervention_agent"
        / "static"
        / "lottie"
        / "sprout.json"
    )
    vscode_lottie = REPO_ROOT / "packages" / "vscode" / "lottie" / "sprout.json"
    assert web_lottie.is_file(), f"missing: {web_lottie}"
    assert vscode_lottie.is_file(), f"missing: {vscode_lottie}"

    web_hash = hashlib.sha256(web_lottie.read_bytes()).hexdigest()
    vscode_hash = hashlib.sha256(vscode_lottie.read_bytes()).hexdigest()
    assert web_hash == vscode_hash, (
        f"sprout.json byte parity 失败：\n"
        f"  static/lottie/sprout.json                  sha256 = {web_hash[:32]}…\n"
        f"  packages/vscode/lottie/sprout.json         sha256 = {vscode_hash[:32]}…\n"
        f"  修法：cp static/lottie/sprout.json packages/vscode/lottie/sprout.json"
    )


# ──────────────────────────────────────────────────────────────────────────
# 下面的测试锁住 manifest 的三条规则：不声明 apple-touch-icon，显式写
# prefer_related_applications，每个 icon 显式写 purpose。
# ──────────────────────────────────────────────────────────────────────────


def test_pwa_manifest_does_not_declare_apple_touch_icon() -> None:
    """``manifest.webmanifest`` 不应声明 ``apple-touch-icon.png``（180×180）。

    iOS Safari 的 ``Add to Home Screen`` 不读 ``manifest.webmanifest``，它读 HTML 里的
    ``<link rel="apple-touch-icon" sizes="180x180" href="...">``。如果 manifest 的 icons
    里也列出 180×180，Android Chrome 的 PWA 安装器会把它当成 purpose 为 ``any`` 的
    180px 候选，选 192 的启动器图标时可能把它拉伸，用户就会觉得“安装后图标不对”。

    ``apple-touch-icon.png`` 文件和 ``templates/web_ui.html`` 里的
    ``<link rel="apple-touch-icon">`` 仍然要保留。这个测试只检查 manifest 的 icons 里
    没有 180×180 或 apple-touch 的条目。
    """

    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    icons = manifest.get("icons", [])

    offending: list[dict] = []
    for icon in icons:
        if not isinstance(icon, dict):
            continue
        src = str(icon.get("src", ""))
        sizes = str(icon.get("sizes", ""))
        if "apple-touch" in src or sizes == "180x180":
            offending.append(icon)

    assert not offending, (
        "manifest.webmanifest 不应声明 apple-touch-icon / 180×180（iOS 不读"
        " manifest，Android Chrome 会把它误选为 192 启动器槽位）。多余条目："
        f"{offending}"
    )


def test_pwa_manifest_explicitly_disables_related_applications() -> None:
    """``manifest.webmanifest`` 必须显式写 ``prefer_related_applications: false``。

    W3C 规范里这个字段的默认值就是 ``false``。但字段缺省时，Chrome 和 Edge 的安装横幅
    偶尔会提示“安装相关应用”（``related_applications`` 也没声明时，这个提示不起作用，
    横幅文案仍可能让用户困惑）。显式写 ``false``，安装检查就只走“安装本 PWA”这一条路径。
    """

    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    assert manifest.get("prefer_related_applications") is False, (
        "manifest.webmanifest 必须显式声明 prefer_related_applications=false，"
        "避免 Chrome 安装 banner 在某些版本上回退到模糊提示。"
    )


def test_pwa_manifest_icon_purposes_explicitly_declared() -> None:
    """manifest 里每个 icon 都必须显式写 ``purpose``。

    W3C 规范规定 ``purpose`` 缺省为 ``any``，但显式写出更稳。以前 favicon-16/32 没有
    ``purpose``，靠默认值。哪天某个 PWA 安装器改了缺省行为（例如把缺省当成
    ``monochrome``，或提高 ``maskable`` 的优先级），没写 ``purpose`` 的条目就会悄悄变样。
    显式写出后，manifest 的行为不再依赖规范的缺省值。
    """

    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    icons = manifest.get("icons", [])

    missing: list[str] = []
    for icon in icons:
        if not isinstance(icon, dict):
            continue
        if "purpose" not in icon:
            missing.append(str(icon.get("src", icon)))

    assert not missing, (
        "manifest.webmanifest 中以下 icon entry 缺 explicit purpose 字段："
        f"{missing}。每个 icon 都应显式写 purpose: any / maskable / monochrome。"
    )
