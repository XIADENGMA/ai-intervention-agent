"""The script of the sign-in page, run in Node with a small stand-in for the browser.

The page that the token wall serves with its ``401`` has one inline script. It signs in with the
token that the visitor types, or with the token in a link (``http://host:port/#token=<token>``).
The tests render the real template with Jinja2, take the script out of it and run that script against
stand-ins for the document, the address bar and ``fetch``.

The Rust cutover removed the Python code that this file tested. The Flask app that rendered the template is
gone, so the template is rendered with Jinja2 directly. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest
from jinja2 import Environment, FileSystemLoader, select_autoescape

TEMPLATES = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "templates"
)

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node is not installed"
)

LINK_TOKEN = "link-token-0123456789-abcdefg"
TYPED_TOKEN = "typed-token-0123456789-abcdef"

HARNESS = r"""
const fs = require('fs');
const vm = require('vm');
const html = fs.readFileSync(process.argv[1], 'utf8');
const spec = JSON.parse(process.argv[2]);
const script = html.match(/<script nonce="[^"]*">([\s\S]*?)<\/script>/)[1];
const mainTag = html.match(/<main[^>]*>/)[0];
const attribute = (name) => {
  const found = mainTag.match(new RegExp(name + '="([^"]*)"'));
  return found ? found[1] : null;
};

const handlers = {};
const elements = {};
function element(id) {
  if (!elements[id]) {
    elements[id] = {
      id, textContent: '', className: '', value: '', disabled: false, readOnly: false,
      firstChild: null, selected: 0,
      select() { this.selected += 1; },
      addEventListener(type, fn) { (handlers[type] = handlers[type] || []).push(fn); },
    };
  }
  return elements[id];
}

const seen = { fetches: [], replaced: [], reloads: 0 };
const location = {
  hash: spec.hash || '', pathname: '/', search: spec.search || '',
  reload() { seen.reloads += 1; },
};
const context = {
  document: {
    title: '',
    documentElement: { lang: 'en', setAttribute() {} },
    querySelector: (selector) =>
      selector === 'main' ? { getAttribute: (name) => attribute(name) } : null,
    getElementById: (id) => element(id),
  },
  location,
  history: {
    replaceState(_state, _title, url) { seen.replaced.push(url); location.hash = ''; },
  },
  addEventListener(type, fn) { (handlers[type] = handlers[type] || []).push(fn); },
  navigator: { language: spec.language || 'en-US' },
  localStorage: { getItem: () => null },
  URLSearchParams,
  parseInt,
  fetch: async (url, init) => {
    seen.fetches.push({ url, method: init.method, body: JSON.parse(init.body) });
    if (spec.fetchThrows) throw new TypeError('network down');
    return {
      ok: spec.status === 200,
      status: spec.status,
      headers: { get: (name) => (name === 'Retry-After' ? spec.retryAfter || null : null) },
    };
  },
};
context.window = context;
vm.createContext(context);

const settle = () => new Promise((resolve) => setImmediate(resolve));

(async () => {
  vm.runInContext(script, context);
  await settle();
  for (const step of spec.steps || []) {
    if ('hash' in step) {
      location.hash = step.hash;
      for (const fn of handlers.hashchange || []) fn({});
    }
    if ('typed' in step) {
      element('token').value = step.typed;
      for (const fn of handlers.submit || []) fn({ preventDefault() {} });
    }
    await settle();
  }
  console.log(JSON.stringify({
    ...seen,
    hashAfter: location.hash,
    status: element('status').textContent,
    statusClass: element('status').className,
    input: element('token').value,
    buttonDisabled: element('submit').disabled,
    inputReadOnly: element('token').readOnly,
    inputSelected: element('token').selected,
    formHandlers: (handlers.submit || []).length,
    hashchangeHandlers: (handlers.hashchange || []).length,
  }));
})();
"""


def served_page(
    tmp_path: Path, *, token_configured: bool = True, wait_seconds: int = 0
) -> Path:
    """The page as the Web UI renders it, in a file."""
    environment = Environment(
        loader=FileSystemLoader(TEMPLATES), autoescape=select_autoescape(["html"])
    )
    html = environment.get_template("sign_in.html").render(
        token_configured=token_configured,
        can_make_token_here=True,
        port=19291,
        wait_seconds=wait_seconds,
        csp_nonce="nonce",
    )
    path = tmp_path / "sign_in.html"
    path.write_text(html, encoding="utf-8")
    return path


def run_page(
    tmp_path: Path, *, page: Path | None = None, **spec: Any
) -> dict[str, Any]:
    spec.setdefault("status", 200)
    result = subprocess.run(
        ["node", "-e", HARNESS, str(page or served_page(tmp_path)), json.dumps(spec)],
        capture_output=True,
        text=True,
        timeout=20,
        check=False,
    )
    assert result.returncode == 0, result.stderr
    answer: dict[str, Any] = json.loads(result.stdout)
    return answer


def session_call(token: str) -> dict[str, Any]:
    return {"url": "/api/session", "method": "POST", "body": {"token": token}}


class TestALinkWithTheToken:
    def test_a_page_that_loads_with_the_token_in_the_link_signs_in(
        self, tmp_path: Path
    ) -> None:
        seen = run_page(tmp_path, hash=f"#token={LINK_TOKEN}")

        assert seen["fetches"] == [session_call(LINK_TOKEN)]
        assert seen["reloads"] == 1

    def test_the_token_is_taken_out_of_the_address_bar(self, tmp_path: Path) -> None:
        seen = run_page(tmp_path, hash=f"#token={LINK_TOKEN}", search="?lang=en")

        assert seen["replaced"] == ["/?lang=en"]
        assert seen["hashAfter"] == ""

    def test_a_link_that_is_pasted_into_the_open_sign_in_page_signs_in_too(
        self, tmp_path: Path
    ) -> None:
        # The browser changes only the part after ``#`` and does not load the page again.
        seen = run_page(tmp_path, steps=[{"hash": f"#token={LINK_TOKEN}"}])

        assert seen["fetches"] == [session_call(LINK_TOKEN)]
        assert seen["replaced"] == ["/"]
        assert seen["hashAfter"] == ""
        assert seen["input"] == LINK_TOKEN
        assert seen["reloads"] == 1

    def test_a_second_link_signs_in_again_when_the_first_token_was_wrong(
        self, tmp_path: Path
    ) -> None:
        seen = run_page(
            tmp_path,
            status=401,
            steps=[{"hash": "#token=wrong-one"}, {"hash": f"#token={LINK_TOKEN}"}],
        )

        assert [call["body"]["token"] for call in seen["fetches"]] == [
            "wrong-one",
            LINK_TOKEN,
        ]

    def test_a_change_of_the_fragment_without_a_token_does_nothing(
        self, tmp_path: Path
    ) -> None:
        seen = run_page(tmp_path, steps=[{"hash": "#section"}, {"hash": "#other=1"}])

        assert seen["fetches"] == []
        assert seen["replaced"] == []

    def test_a_page_without_a_link_waits_for_the_form(self, tmp_path: Path) -> None:
        seen = run_page(tmp_path)

        assert seen["fetches"] == []
        assert seen["reloads"] == 0
        assert seen["formHandlers"] == 1
        assert seen["hashchangeHandlers"] == 1


class TestTheForm:
    def test_the_typed_token_is_sent_without_the_spaces_around_it(
        self, tmp_path: Path
    ) -> None:
        seen = run_page(tmp_path, steps=[{"typed": f"  {TYPED_TOKEN}\n"}])

        assert seen["fetches"] == [session_call(TYPED_TOKEN)]
        assert seen["reloads"] == 1

    def test_an_empty_form_sends_nothing(self, tmp_path: Path) -> None:
        seen = run_page(tmp_path, steps=[{"typed": "   "}])

        assert seen["fetches"] == []

    def test_a_wrong_token_says_so_and_gives_the_form_back(
        self, tmp_path: Path
    ) -> None:
        seen = run_page(tmp_path, status=401, steps=[{"typed": "nope-0123456789"}])

        assert seen["status"] == "That token is not right."
        assert seen["statusClass"] == "status is-error"
        assert seen["reloads"] == 0
        assert seen["buttonDisabled"] is False
        assert seen["inputReadOnly"] is False
        assert seen["inputSelected"] == 1

    def test_too_many_tries_shows_the_wait_that_the_server_named(
        self, tmp_path: Path
    ) -> None:
        seen = run_page(
            tmp_path, status=429, retryAfter="42", steps=[{"typed": "nope-0123456789"}]
        )

        assert seen["status"] == "Too many tries. Wait 42 seconds, then try again."
        assert seen["statusClass"] == "status is-error"
        assert seen["buttonDisabled"] is False

    def test_too_many_tries_without_a_wait_in_the_answer_says_sixty_seconds(
        self, tmp_path: Path
    ) -> None:
        seen = run_page(tmp_path, status=429, steps=[{"typed": "nope-0123456789"}])

        assert seen["status"] == "Too many tries. Wait 60 seconds, then try again."

    def test_a_web_ui_that_does_not_answer_says_so_and_gives_the_form_back(
        self, tmp_path: Path
    ) -> None:
        seen = run_page(
            tmp_path, fetchThrows=True, steps=[{"typed": "nope-0123456789"}]
        )

        assert seen["status"] == "The Web UI did not answer. Try again."
        assert seen["buttonDisabled"] is False
        assert seen["reloads"] == 0

    def test_a_page_that_loads_while_the_address_must_wait_says_so(
        self, tmp_path: Path
    ) -> None:
        page = served_page(tmp_path, wait_seconds=17)

        seen = run_page(tmp_path, page=page)

        assert seen["status"] == "Too many tries. Wait 17 seconds, then try again."

    def test_a_chinese_browser_gets_chinese_texts(self, tmp_path: Path) -> None:
        seen = run_page(
            tmp_path, language="zh-CN", status=401, steps=[{"typed": "nope-0123456789"}]
        )

        assert seen["status"] == "令牌不对。"


class TestAWebUiWithoutAToken:
    def test_the_page_has_no_form_to_sign_in_with(self, tmp_path: Path) -> None:
        page = served_page(tmp_path, token_configured=False)

        seen = run_page(tmp_path, page=page, hash=f"#token={LINK_TOKEN}")

        assert seen["fetches"] == []
        assert seen["formHandlers"] == 0
        assert seen["hashchangeHandlers"] == 0
