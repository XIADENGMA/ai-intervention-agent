"""The recipe of the wheel (``packaging/pypi``) and the release matrix that builds from it agree.

The PyPI package is one wheel per platform, and each wheel holds the Rust binary and nothing
else. Three things must stay in step: the recipe (``pyproject.toml`` and its ``LICENSE``), the
container script that builds the Linux wheels, and the matrix of ``release.yml`` that runs
them and checks that the set of wheels is whole. These tests read all three and compare.
"""

from __future__ import annotations

import importlib.util
import os
import re
import subprocess
import tomllib
from pathlib import Path
from types import ModuleType
from typing import Any

import pytest
import yaml
from packaging.requirements import Requirement
from packaging.version import Version

REPO = Path(__file__).resolve().parent.parent
RECIPE = REPO / "packaging" / "pypi"
RELEASE = REPO / ".github" / "workflows" / "release.yml"

#: leg of the matrix -> the platform part that its wheel file name must end with
WHEEL_TAGS = {
    "linux-x86_64": "manylinux_2_28_x86_64",
    "linux-aarch64": "manylinux_2_28_aarch64",
    "macos-arm64": "macosx_11_0_arm64",
    "macos-x86_64": "macosx_10_12_x86_64",
    "windows-x86_64": "win_amd64",
}


def release() -> dict[Any, Any]:
    data = yaml.safe_load(RELEASE.read_text(encoding="utf-8"))
    assert isinstance(data, dict)
    return data


def legs() -> list[dict[str, str]]:
    return release()["jobs"]["wheels"]["strategy"]["matrix"]["include"]


def recipe() -> dict[str, Any]:
    return tomllib.loads((RECIPE / "pyproject.toml").read_text(encoding="utf-8"))


def smoke_module() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "smoke_wheel_under_test", RECIPE / "smoke_wheel.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_the_license_in_the_recipe_folder_is_the_license_of_the_repository() -> None:
    # maturin refuses a `..` in `license-files`, so the recipe holds a copy.
    assert (RECIPE / "LICENSE").read_bytes() == (REPO / "LICENSE").read_bytes()


def test_the_recipe_builds_a_program_and_takes_its_version_from_cargo() -> None:
    data = recipe()
    project = data["project"]
    assert project["name"] == "ai-intervention-agent"
    assert project["dynamic"] == ["version"]
    assert "version" not in project
    assert data["tool"]["maturin"]["bindings"] == "bin"
    assert project["license-files"] == ["LICENSE"]
    assert (RECIPE / project["readme"]).is_file()
    manifest = (RECIPE / data["tool"]["maturin"]["manifest-path"]).resolve()
    package = tomllib.loads(manifest.read_text(encoding="utf-8"))["package"]
    assert package["name"] == "ai-intervention-agent"
    assert package["version"] == {"workspace": True}


def test_the_recipe_names_the_systems_that_the_wheels_run_on() -> None:
    systems = {
        c for c in recipe()["project"]["classifiers"] if c.startswith("Operating")
    }
    assert systems == {
        "Operating System :: MacOS",
        "Operating System :: Microsoft :: Windows",
        "Operating System :: POSIX :: Linux",
    }


def test_the_build_system_range_holds_the_maturin_that_the_release_installs() -> None:
    required = [Requirement(r) for r in recipe()["build-system"]["requires"]]
    maturin = next(r for r in required if r.name == "maturin")
    pinned = release()["jobs"]["wheels"]["env"]["MATURIN_VERSION"]
    assert Version(pinned) in maturin.specifier


def test_the_container_script_is_bash_that_parses_and_builds_the_tag_of_the_images() -> (
    None
):
    script = RECIPE / "build_manylinux.sh"
    assert os.access(script, os.X_OK)
    subprocess.run(["bash", "-n", str(script)], check=True)
    assert "--compatibility manylinux_2_28" in script.read_text(encoding="utf-8")


def test_the_container_script_runs_no_installer_that_it_has_not_checked_against_a_hash() -> (
    None
):
    """rustup comes from a fixed release and a sha256 per CPU, not from the script at sh.rustup.rs.

    The check runs before the file does: a wrong hash must stop the build (`set -e` and `pipefail`
    are on). The hashes themselves are not tested here (that needs the network); their shape is.
    """
    text = (RECIPE / "build_manylinux.sh").read_text(encoding="utf-8")
    code = "\n".join(
        line for line in text.splitlines() if not line.lstrip().startswith("#")
    )
    assert "sh.rustup.rs" not in code
    assert not re.search(r"\|\s*(ba)?sh\b", code), "a download is piped into a shell"
    assert re.search(r"^rustup_version=\d+\.\d+\.\d+$", text, re.M)
    hashes = re.findall(r"^\s+rustup_sha256=([0-9a-f]{64})$", text, re.M)
    assert len(hashes) == 2 and hashes[0] != hashes[1], (
        "one hash per CPU: x86_64 and aarch64"
    )
    targets = re.findall(r"^\s+rustup_target=(\S+)$", text, re.M)
    assert targets == ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]
    assert re.search(r'^rustup_init="\$rustup_dir/rustup-init"$', text, re.M), (
        "rustup runs as a proxy under any name but rustup-init (the first dry run died with: unknown proxy name: 'tmp')"
    )
    check = text.index("sha256sum --check")
    assert check < text.index('"$rustup_init" -y'), (
        "the hash is checked before the file runs"
    )


def test_the_matrix_has_the_five_legs_and_every_leg_has_a_wheel_tag() -> None:
    assert {leg["name"] for leg in legs()} == set(WHEEL_TAGS)


def test_a_container_image_is_pinned_by_digest_and_fits_the_runner_it_goes_with() -> (
    None
):
    arch_of_runner = {"ubuntu-24.04": "x86_64", "ubuntu-24.04-arm": "aarch64"}
    containers = [leg for leg in legs() if leg["manylinux_image"]]
    assert {leg["name"] for leg in containers} == {"linux-x86_64", "linux-aarch64"}
    for leg in containers:
        match = re.fullmatch(
            r"quay\.io/pypa/manylinux_2_28_(x86_64|aarch64)@sha256:[0-9a-f]{64}",
            leg["manylinux_image"],
        )
        assert match, leg["manylinux_image"]
        assert match.group(1) == arch_of_runner[leg["os"]]
        assert leg["name"].endswith(match.group(1))


def test_the_build_job_expects_exactly_the_wheels_that_the_legs_make() -> None:
    steps = release()["jobs"]["build"]["steps"]
    script = next(s["run"] for s in steps if s.get("name") == "检查 wheel 的集合与版本")
    listed = re.search(r"expected=\(\n(.*?)\n\s*\)", script, re.S)
    assert listed, "the wheel set check lost its list"
    expected = set(re.findall(r"'([^']+)'", listed.group(1)))
    assert expected == set(WHEEL_TAGS.values())


class TestTheWheelSetCheckOfTheBuildJob:
    """The shell of the step "检查 wheel 的集合与版本", run on file names that I make up.

    The step decides what reaches PyPI, so it is run for real on good and bad sets. Each bad
    set is one thing wrong with an otherwise good set.
    """

    GOOD = (
        "manylinux_2_28_x86_64",
        "manylinux_2_28_aarch64",
        "macosx_11_0_arm64",
        "macosx_10_12_x86_64",
        "win_amd64",
    )

    @staticmethod
    def names(version: str = "1.9.2", stem: str = "ai_intervention_agent") -> list[str]:
        return [
            f"{stem}-{version}-py3-none-{platform}.whl"
            for platform in TestTheWheelSetCheckOfTheBuildJob.GOOD
        ]

    @staticmethod
    def check(
        tmp_path: Path, names: list[str], tag: str = ""
    ) -> subprocess.CompletedProcess[str]:
        steps = release()["jobs"]["build"]["steps"]
        script = next(
            s["run"] for s in steps if s.get("name") == "检查 wheel 的集合与版本"
        )
        dist = tmp_path / "dist"
        dist.mkdir()
        for name in names:
            (dist / name).write_bytes(b"")
        env = {**os.environ, "TAG_NAME": tag}
        return subprocess.run(
            ["bash", "-c", script],
            cwd=tmp_path,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_the_five_wheels_of_this_package_pass_with_and_without_a_tag(
        self, tmp_path: Path
    ) -> None:
        assert self.check(tmp_path, self.names()).returncode == 0
        again = tmp_path / "again"
        again.mkdir()
        assert self.check(again, self.names(), tag="v1.9.2").returncode == 0

    def test_a_version_that_is_not_the_tag_is_refused(self, tmp_path: Path) -> None:
        result = self.check(tmp_path, self.names("1.9.2"), tag="v1.9.3")
        assert result.returncode == 1
        assert "tag 是 v1.9.3" in result.stdout

    def test_a_missing_platform_is_refused(self, tmp_path: Path) -> None:
        result = self.check(tmp_path, self.names()[:-1])
        assert result.returncode == 1
        assert "win_amd64" in result.stdout

    def test_two_wheels_for_one_platform_are_refused(self, tmp_path: Path) -> None:
        names = [
            *self.names(),
            "ai_intervention_agent-1.9.3-py3-none-macosx_11_0_arm64.whl",
        ]
        result = self.check(tmp_path, names)
        assert result.returncode == 1
        assert "实际有 2 个" in result.stdout

    def test_a_macos_wheel_for_another_deployment_target_is_refused(
        self, tmp_path: Path
    ) -> None:
        # The tags are the ones that the runners gave on the first run (2026-12-17). A wheel
        # tagged macosx_15_0 does not install on macOS 14, so a leg that moves is not shipped.
        names = [
            name.replace("macosx_11_0_arm64", "macosx_15_0_arm64")
            for name in self.names()
        ]
        result = self.check(tmp_path, names)
        assert result.returncode == 1
        assert "macosx_11_0_arm64" in result.stdout

    def test_a_wheel_of_another_package_is_refused(self, tmp_path: Path) -> None:
        names = [*self.names(), "other-1.9.2-py3-none-any.whl"]
        result = self.check(tmp_path, names)
        assert result.returncode == 1
        assert "实际有 6 个" in result.stdout

    def test_five_wheels_with_the_name_of_another_package_are_refused(
        self, tmp_path: Path
    ) -> None:
        result = self.check(tmp_path, self.names(stem="not_this_package"))
        assert result.returncode == 1
        assert "ai_intervention_agent-[0-9]*-py3-none-" in result.stdout

    def test_a_word_before_the_version_is_refused_with_no_tag_to_compare(
        self, tmp_path: Path
    ) -> None:
        # The version is compared with the tag only on a tag push. A name such as
        # ai_intervention_agent-evil-1.9.2-py3-none-win_amd64.whl matched the old pattern with a star,
        # because a star also takes the dash. It must not count as the wheel of that platform.
        names = [
            *self.names()[:-1],
            "ai_intervention_agent-evil-1.9.2-py3-none-win_amd64.whl",
        ]
        result = self.check(tmp_path, names)
        assert result.returncode == 1
        assert "平台 win_amd64" in result.stdout
        assert "实际有 0 个" in result.stdout

    @pytest.mark.parametrize(
        "stray", ["ai_intervention_agent-1.9.2.tar.gz", ".DS_Store", "notes.txt"]
    )
    def test_a_file_that_is_no_wheel_is_refused(
        self, tmp_path: Path, stray: str
    ) -> None:
        # The whole folder goes to PyPI, and no source distribution is published on purpose.
        result = self.check(tmp_path, [*self.names(), stray])
        assert result.returncode == 1
        assert "还有别的文件" in result.stdout


def test_a_leg_smoke_tests_its_wheel_before_it_uploads_it() -> None:
    steps = release()["jobs"]["wheels"]["steps"]
    names = [s.get("name", "") for s in steps]
    smoke = next(i for i, n in enumerate(names) if "smoke_wheel.py" in n)
    upload = next(
        i for i, s in enumerate(steps) if "upload-artifact" in s.get("uses", "")
    )
    assert smoke < upload


class TestTheSmokeScriptHelpers:
    def test_the_version_comes_from_the_file_name(self) -> None:
        smoke = smoke_module()
        name = "ai_intervention_agent-1.9.2-py3-none-manylinux_2_28_x86_64.whl"
        assert smoke.wheel_version(Path(name)) == "1.9.2"
        assert (
            smoke.wheel_version(Path("x-1.0.0rc1-py3-none-win_amd64.whl")) == "1.0.0rc1"
        )

    def test_a_name_that_is_no_wheel_is_refused(self) -> None:
        smoke = smoke_module()
        with pytest.raises(smoke.Failure):
            smoke.wheel_version(Path("not-a-wheel.whl"))

    def test_the_child_environment_has_its_own_home_and_no_proxy(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        smoke = smoke_module()
        for name in ("HTTP_PROXY", "https_proxy", "ALL_PROXY"):
            monkeypatch.setenv(name, "http://proxy.invalid:3128")
        env = smoke.clean_env(tmp_path)
        for name in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"):
            assert env[name] == str(tmp_path)
        assert env["XDG_CONFIG_HOME"] == str(tmp_path / ".config")
        assert not {"HTTP_PROXY", "https_proxy", "ALL_PROXY"} & set(env)
        assert env["NO_PROXY"] == "127.0.0.1,localhost" == env["no_proxy"]
