"""Record what the Python server answers for every file that it ships.

The recorder asks the real Flask app for each file under `static/`, `icons/` and `sounds/`, and for
the three file routes at the root, under several `Accept-Encoding` headers and with and without a
`?v=` query. It stores the status, the headers that the routes decide, the sorted `Vary` tokens, and
the length and CRC-32 of the decoded body. The Rust test serves the same URLs from its embedded
copy and compares. The compressed bytes differ between the two servers, so only the decoded body is
compared.
"""

from __future__ import annotations

import gzip
import sys
import zlib
from pathlib import Path
from urllib.parse import quote

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import brotli  # noqa: E402
from backports import zstd  # noqa: E402

from ai_intervention_agent import web_ui  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
PACKAGE = REPO / "src" / "ai_intervention_agent"

ui = web_ui.WebFeedbackUI(prompt="file vectors", task_id="files", port=19791)
ui.app.config["TESTING"] = True
ui.limiter.enabled = False
client = ui.app.test_client()

ACCEPTS = ["", "gzip", "br", "gzip, br", "deflate", "zstd", "*", "identity"]
HEADERS = [
    "content-type",
    "content-encoding",
    "content-disposition",
    "cache-control",
    "accept-ranges",
    "service-worker-allowed",
    "pragma",
    "expires",
]


def decode(body: bytes, encoding: str | None) -> bytes:
    if encoding == "gzip":
        return gzip.decompress(body)
    if encoding == "br":
        return brotli.decompress(body)
    if encoding == "deflate":
        return zlib.decompress(body)
    if encoding == "zstd":
        return zstd.decompress(body)
    assert encoding is None, encoding
    return body


def record(url: str, accept: str) -> list:
    headers = {"Accept-Encoding": accept} if accept else {}
    response = client.get(url, headers=headers)
    body = decode(response.get_data(), response.headers.get("Content-Encoding"))
    seen = {
        name: response.headers[name] for name in HEADERS if name in response.headers
    }
    vary = sorted(
        token.strip()
        for value in response.headers.getlist("Vary")
        for token in value.split(",")
        if token.strip()
    )
    return [
        url,
        accept,
        response.status_code,
        seen,
        vary,
        "ETag" in response.headers,
        "Last-Modified" in response.headers,
        len(body),
        zlib.crc32(body),
    ]


def files(directory: str) -> list[str]:
    base = PACKAGE / directory
    return sorted(
        path.relative_to(base).as_posix() for path in base.rglob("*") if path.is_file()
    )


urls = []
for path in files("static"):
    urls.append("/static/" + quote(path, safe="/"))
for path in files("icons"):
    urls.append("/icons/" + quote(path, safe="/"))
for path in files("sounds"):
    urls.append("/sounds/" + quote(path, safe="/"))
urls += ["/favicon.ico", "/manifest.webmanifest", "/notification-service-worker.js"]

cases = [record(url, accept) for url in urls for accept in ACCEPTS]
# The cache lifetime depends on `?v=`. A versioned and an empty `v` are the two ends.
for url in urls:
    if url.startswith(("/static/js/", "/static/css/", "/static/locales/")):
        cases.append(record(url + "?v=1", ""))
        cases.append(record(url + "?v=", ""))

statuses: dict[int, int] = {}
for case in cases:
    statuses[case[2]] = statuses.get(case[2], 0) + 1
print("statuses:", statuses, file=sys.stderr)

write_vectors("assets_files", {"cases": cases, "files": len(urls)})
