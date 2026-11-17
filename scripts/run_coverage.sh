#!/bin/bash
# 跑全量 pytest 并收集覆盖率；可选 --html / --xml / --open（打开 htmlcov）

set -e

cd "$(dirname "$0")/.."

# 本机若把 PyPI 镜像设成默认索引，不冻结的 uv run 会把整份 uv.lock 改写成镜像地址。
# 这个变量让下面每个 uv 命令只读 uv.lock。改了依赖以后，先跑 make lock。
export UV_FROZEN=1

echo "运行测试并收集覆盖率..."
echo ""

# 默认选项
HTML_REPORT=false
XML_REPORT=false
OPEN_REPORT=false

# 解析命令行参数
for arg in "$@"; do
    case $arg in
        --html)
            HTML_REPORT=true
            ;;
        --xml)
            XML_REPORT=true
            ;;
        --open)
            OPEN_REPORT=true
            HTML_REPORT=true
            ;;
    esac
done

# 运行测试并收集覆盖率
uv run pytest tests/ \
    --cov=. \
    --cov-report=term-missing \
    -v

# 生成 HTML 报告
if [ "$HTML_REPORT" = true ]; then
    echo ""
    echo "生成 HTML 覆盖率报告..."
    uv run coverage html
    echo "HTML 报告已生成: htmlcov/index.html"

    # 自动打开报告
    if [ "$OPEN_REPORT" = true ]; then
        if command -v xdg-open &> /dev/null; then
            xdg-open htmlcov/index.html
        elif command -v open &> /dev/null; then
            open htmlcov/index.html
        fi
    fi
fi

# 生成 XML 报告
if [ "$XML_REPORT" = true ]; then
    echo ""
    echo "生成 XML 覆盖率报告..."
    uv run coverage xml
    echo "XML 报告已生成: coverage.xml"
fi

echo ""
echo "测试完成！"
