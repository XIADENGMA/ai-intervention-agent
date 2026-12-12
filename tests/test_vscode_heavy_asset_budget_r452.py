"""Heavy VS Code asset budget guard.

Packed VSIX size is covered by ``tests/test_vscode_vsix_size_budget.py``. This file
catches a known heavy asset doubling while the packed total still fits the limit.
"""

from __future__ import annotations

from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]


def _size_kib(path: Path) -> int:
    if path.is_file():
        return (path.stat().st_size + 1023) // 1024
    total = 0
    for child in path.rglob("*"):
        if child.is_file():
            total += child.stat().st_size
    return (total + 1023) // 1024


HEAVY_ASSET_BUDGETS_KIB = {
    "packages/vscode/mathjax": 2500,
    "packages/vscode/vendor/terminal-notifier": 2200,
    # R1124 ships six empty-state loops (sprout + five optimized files). Measured
    # 1489 KiB on 2026-12-12 after `optimize_lottie.py`; 1600 leaves a small
    # review slack without hiding a doubling.
    "packages/vscode/lottie": 1600,
    "packages/vscode/lottie.min.js": 350,
    "src/ai_intervention_agent/static/js/lottie.min.js": 350,
    "src/ai_intervention_agent/static/lottie/sprout.json": 500,
    "src/ai_intervention_agent/static/js/tex-mml-chtml.js": 1300,
}


def test_known_heavy_assets_stay_inside_review_budgets() -> None:
    failures: list[str] = []
    for rel, budget_kib in HEAVY_ASSET_BUDGETS_KIB.items():
        path = REPO_ROOT / rel
        assert path.exists(), f"heavy asset budget target missing: {rel}"
        actual_kib = _size_kib(path)
        if actual_kib > budget_kib:
            failures.append(f"{rel}: {actual_kib} KiB > {budget_kib} KiB")
    assert not failures, (
        "Known heavy asset budget exceeded. Either optionalize/split the asset "
        "or update this test with a measured rationale:\n" + "\n".join(failures)
    )


def test_asset_strategy_docs_record_offline_first_tradeoff() -> None:
    en = (REPO_ROOT / "docs" / "performance.md").read_text(encoding="utf-8")
    zh = (REPO_ROOT / "docs" / "performance.zh-CN.md").read_text(encoding="utf-8")
    for text in (en, zh):
        assert "terminal-notifier" in text
        assert "MathJax" in text
        assert "offline" in text.lower() or "离线" in text
        assert "tests/test_vscode_heavy_asset_budget_r452.py" in text
