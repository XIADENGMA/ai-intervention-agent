"""Record vectors for `i18n.py`: the catalogs, language tags, `Accept-Language`, the system language.

The functions read the Flask request, the config file and the operating system. This recorder
injects all three: a Flask test request for the header, a patched `get_config` for
`web_ui.language`, and temp home directories with property lists for macOS.
"""

from __future__ import annotations

import base64
import datetime
import itertools
import plistlib
import random
import shutil
import sys
import tempfile
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from flask import Flask  # noqa: E402

from ai_intervention_agent import config_manager, i18n  # noqa: E402

data: dict = {}

# ---------------------------------------------------------------- constants and catalogs

data["constants"] = {
    "SUPPORTED_LANGS": list(i18n.SUPPORTED_LANGS),
    "DEFAULT_LANG": i18n.DEFAULT_LANG,
    "POSIX_LANG_VARS": list(i18n._POSIX_LANG_VARS),
}
data["catalog"] = {lang: list(table.items()) for lang, table in i18n._MESSAGES.items()}

# ---------------------------------------------------------------- language tags

TAGS = [
    "",
    " ",
    "en",
    "EN",
    "En-us",
    "en-US",
    "en_GB",
    "english",
    "enx",
    "e",
    "zh",
    "ZH",
    "zh-CN",
    "zh-cn",
    "zh_CN",
    "zh-SG",
    "zh-Hans",
    "zh-Hans-CN",
    "zh-TW",
    "zh-tw",
    "zh_TW",
    "zh-HK",
    "zh-hk",
    "zh-MO",
    "zh-mo",
    "zh-Hant",
    "zh-HANT",
    "zh-hant-tw",
    "zh-Hant-HK",
    "zh-hant-",
    "zh-hant_tw",
    "zh_Hant_TW",
    "zh-Hantx",
    "zh-TWx",
    "zh-",
    "zh_",
    "zhx",
    "zho",
    "chinese",
    "x-zh",
    "fr",
    "de-DE",
    "ja-JP",
    "ko",
    "pt-BR",
    "*",
    "C",
    "POSIX",
    "C.UTF-8",
    "en_US.UTF-8",
    "en_US.UTF-8@euro",
    "zh_CN.UTF-8",
    "zh_TW.Big5",
    "zh_TW.UTF-8@x",
    "en@euro",
    "zh@hant",
    "zh.UTF-8",
    ".UTF-8",
    "@x",
    "zh-CN;q=0.5",
    "zh-CN,en",
    " zh-TW ",
    "\tzh-TW\n",
    "\u3000zh-TW\u3000",
    "\xa0en",
    "zh\u0131",
    "\u212a",
    "ZH-\u0130",
    "\uff5a\uff48",
    "zh\u200b",
    "e\u0301n",
]

lang_inputs = TAGS + tricky_strings(1, 400, 12)
# Tags built from the right pieces, so that the interesting branches get many hits.
rng = random.Random(7)
PIECES = [
    "zh",
    "en",
    "ZH",
    "EN",
    "-",
    "_",
    "Hant",
    "hant",
    "Hans",
    "TW",
    "CN",
    "HK",
    "MO",
    "x",
    ".",
    "@",
    " ",
]
for _ in range(600):
    lang_inputs.append("".join(rng.choice(PIECES) for _ in range(rng.randint(1, 6))))

data["normalize_lang"] = [{"in": s, "out": i18n.normalize_lang(s)} for s in lang_inputs]
data["supported_lang"] = [
    {"in": s, "out": i18n._supported_lang(s)} for s in lang_inputs
]

# ---------------------------------------------------------------- Accept-Language

ACCEPT_TAGS = [
    "en",
    "en-US",
    "EN-gb",
    "zh",
    "zh-CN",
    "zh-TW",
    "zh-HK",
    "zh-Hant",
    "zh-Hant-TW",
    "zh-Hans",
    "zh_CN",
    "zh_TW.UTF-8",
    "fr",
    "de-DE;x",
    "ja",
    "*",
    "",
    " ",
    "C",
    "POSIX",
    "en@euro",
    "english",
    "x-zh",
    "zh-",
]
ACCEPT_PARAMS = [
    "",
    "",
    "",
    ";q=1",
    ";q=1.0",
    ";q=0",
    ";q=0.0",
    ";q=0.000",
    ";q=0.5",
    ";q=.5",
    ";q=0.9",
    ";q=0.8",
    ";q=0.7",
    ";q=0.001",
    ";q=1.5",
    ";q=2",
    ";q=10",
    ";q=-1",
    ";q=abc",
    ";q=",
    ";q",
    ";Q=0.9",
    ";q = 0.9",
    "; q=0.9",
    ";q=0.9 ",
    ";q= 0.9",
    ";q=0.9;x=1",
    ";x=1;q=0.9",
    ";level=1",
    ";charset=utf-8",
    ";q=nan",
    ";q=NaN",
    ";q=inf",
    ";q=-inf",
    ";q=1e0",
    ";q=1e-1",
    ";q=1e999",
    ";q=0x1",
    ";q=1_0",
    ";q=1__0",
    ";q=_1",
    ";q=\u0660.\u0665",
    ";q=\uff10.\uff15",
    ";q=0,5",
    ";q==0.5",
    ";=",
    ";",
    ";;",
    "; q=0.8 ;",
    ";q=\u212a",
    ";\u0071=0.5",
]


def accept_value(rng: random.Random) -> str:
    entries = []
    for _ in range(rng.randint(1, 5)):
        entry = rng.choice(ACCEPT_TAGS) + rng.choice(ACCEPT_PARAMS)
        entries.append(entry)
    sep = rng.choice([",", ", ", " , ", ",,", ",\t"])
    return sep.join(entries)


accepts = [
    "",
    ",",
    ",,",
    "*",
    "en",
    "zh-CN",
    "zh-TW,zh;q=0.9,en;q=0.8",
    "zh-CN,zh;q=0.9,en-US;q=0.8,en;q=0.7",
    "en-US,en;q=0.9,zh-TW;q=0.8",
    "fr-CH, fr;q=0.9, en;q=0.8, de;q=0.7, *;q=0.5",
    "de,fr;q=0.5",
    "zh;q=0.5,en;q=0.5",
    "en;q=0.5,zh;q=0.5",
    "zh;q=0,en;q=0",
    "zh;q=0.1,en;q=0",
    "en;q=0.4,zh-TW;q=0.4,zh-CN;q=0.4",
    "zh-HK,zh-TW;q=0.8",
    "zh-Hant-TW;q=0.9,zh-Hans;q=0.95",
    "zh;q=inf,en;q=inf",
    "zh;q=nan,en;q=0.1",
    "en;q=nan,zh;q=0.1",
    "zh;q=1e1,en;q=2",
    "en;q=3,zh;q=2,zh-TW;q=4",
    "zh;q=abc,en;q=0.1",
    "zh;q,en;q=0.1",
    "zh;q=0.5;q=0.9,en;q=0.6",
    "zh;x=1;q=0.9,en;q=0.5",
    "zh; q=0.9,en;q=0.5",
    "zh ;q=0.9,en;q=0.5",
]
rng = random.Random(11)
for _ in range(1800):
    accepts.append(accept_value(rng))
accepts += tricky_strings(2, 200, 16)
accepts = list(dict.fromkeys(accepts))

data["preferred_request_lang"] = [
    {"in": a, "out": i18n._preferred_request_lang(a)} for a in accepts
]

# ---------------------------------------------------------------- detect_request_lang


class _FakeConfig:
    def __init__(self, language):
        self.language = language

    def get_section(self, name):
        assert name == "web_ui"
        return {"language": self.language}


_app = Flask(__name__)
CONFIGS = [
    "auto",
    "en",
    "zh-CN",
    "zh-TW",
    "zh",
    "fr",
    "AUTO",
    "Auto",
    "",
    " ",
    "zh_TW",
    "zh-hant",
    " zh-TW ",
    "EN",
]
detect = []
detect_accepts = [None, "", "fr", "*", *accepts[:120]]
for accept, configured in itertools.product(detect_accepts, CONFIGS):
    with mock.patch.object(
        config_manager, "get_config", lambda c=configured: _FakeConfig(c)
    ):
        if accept is None:
            out = i18n.detect_request_lang()
        else:
            with _app.test_request_context("/", headers={"Accept-Language": accept}):
                out = i18n.detect_request_lang()
    detect.append({"accept": accept, "configured": configured, "out": out})
data["detect_request_lang"] = detect

# ---------------------------------------------------------------- Windows LANGID

langids = [
    *list(range(0, 65536, 1)),
    -1,
    -1024,
    65536,
    31748 + 65536,
    2**31,
    2**40 + 4,
    -(2**40) + 9,
]
data["lang_from_windows_langid"] = [
    {"in": n, "out": i18n._lang_from_windows_langid(n)} for n in langids
]

# ---------------------------------------------------------------- macOS property lists


def b64(raw: bytes) -> str:
    return base64.b64encode(raw).decode("ascii")


def read_languages(raw: bytes | None) -> list[str]:
    home = Path(tempfile.mkdtemp(prefix="aiia-i18n-home-"))
    try:
        if raw is not None:
            path = home / "Library" / "Preferences" / ".GlobalPreferences.plist"
            path.parent.mkdir(parents=True)
            path.write_bytes(raw)
        return i18n._macos_languages(home)
    finally:
        shutil.rmtree(home, ignore_errors=True)


def dumps(value, fmt) -> bytes:
    return plistlib.dumps(value, fmt=fmt)


LANG_LISTS = [
    [],
    ["en"],
    ["en-US"],
    ["zh-Hans-CN", "en-US"],
    ["zh-Hant-TW", "en-US", "ja-JP"],
    ["fr-FR", "de-DE", "zh-HK"],
    ["ja-JP", "ko-KR"],
    ["\u4e2d\u6587", "en"],
    ["\u00e9", "zh-Hant-TW"],
    ["x" * 20] * 20,
    [f"lang-{i}" for i in range(300)] + ["zh-Hant-TW"],
    ["en", 1, True, None, 2.5, b"data", {"a": 1}, ["zh-TW"], "zh-TW"]
    if False
    else ["en", 1, True, 2.5, b"data", {"a": 1}, ["zh-TW"], "zh-TW"],
    [1, 2, 3, "zh-CN"],
    [b"zh-TW", "en"],
    [datetime.datetime(2020, 1, 2, 3, 4, 5), "zh-TW"],
    ["zh_CN", "en"],
    ["C", "POSIX", "zh-TW"],
]
plist_cases: list[tuple[str, bytes | None]] = [("missing", None)]
for fmt_name, fmt in (("xml", plistlib.FMT_XML), ("binary", plistlib.FMT_BINARY)):
    for langs in LANG_LISTS:
        try:
            plist_cases.append((fmt_name, dumps({"AppleLanguages": langs}, fmt)))
        except Exception:
            continue
    for top in (
        {},
        {"Other": ["zh-TW"]},
        {"AppleLanguages": "zh-TW"},
        {"AppleLanguages": {"0": "zh-TW"}},
        {"AppleLanguages": 5},
        {"AppleLanguages": True},
        {
            "AppleLanguages": ["zh-TW"],
            "AppleLocale": "en_US",
            "n": 3,
            "r": 2.5,
            "d": b"x",
            "t": datetime.datetime(2001, 1, 1),
        },
        {
            "AppleLocale": "zh_TW",
            "AppleLanguages": ["en-US", "zh-TW"],
            "Nested": {"AppleLanguages": ["ja"]},
        },
        ["AppleLanguages", ["zh-TW"]],
        "AppleLanguages",
        5,
        True,
        [],
        {"AppleLanguages": []},
        {"AppleLanguages": [[]]},
        {"AppleLanguages": [["zh-TW"], "en"]},
        {"k" + str(i): i for i in range(300)} | {"AppleLanguages": ["zh-CN"]},
        {"AppleLanguages": ["zh-TW"] * 70000}
        if fmt_name == "binary"
        else {"AppleLanguages": ["en"] * 3},
        {"AppleLanguages": ["a\u00e9", "b\U0001f600", "zh-TW"]},
        {"AppleLanguages": ["\ud83d"]} if False else {"AppleLanguages": ["zh-TW"]},
        {"": "x", "AppleLanguages": ["zh-TW"]},
    ):
        try:
            plist_cases.append((fmt_name, dumps(top, fmt)))
        except Exception:
            continue

XML_HEAD = b'<?xml version="1.0" encoding="UTF-8"?>\n'
DOCTYPE = b'<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'


def xml_plist(body: str, head: bytes = XML_HEAD + DOCTYPE) -> bytes:
    return head + b'<plist version="1.0">' + body.encode("utf-8") + b"</plist>\n"


AL = "<key>AppleLanguages</key><array><string>zh-Hant-TW</string><string>en</string></array>"
xml_bodies = [
    f"<dict>{AL}</dict>",
    f"\n<dict>\n\t{AL}\n</dict>\n",
    "<dict/>",
    "<dict></dict>",
    "<array/>",
    "<string>zh-TW</string>",
    "<true/>",
    "",
    f"<dict>{AL}<key>x</key><true/><key>y</key><false/><key>n</key><integer>42</integer><key>r</key><real>1.5</real></dict>",
    f"<dict><key>d</key><date>2020-01-02T03:04:05Z</date>{AL}</dict>",
    f"<dict><key>d</key><date>2020-01-02Z</date>{AL}</dict>",
    f"<dict><key>d</key><date>2020-01Z</date>{AL}</dict>",
    f"<dict><key>d</key><date>2020-13-02T03:04:05Z</date>{AL}</dict>",
    f"<dict><key>d</key><date>nope</date>{AL}</dict>",
    f"<dict><key>d</key><data>AAEC</data>{AL}</dict>",
    f"<dict><key>n</key><integer>0x1F</integer>{AL}</dict>",
    f"<dict><key>n</key><integer>abc</integer>{AL}</dict>",
    f"<dict><key>n</key><integer></integer>{AL}</dict>",
    f"<dict><key>n</key><integer> 12 </integer>{AL}</dict>",
    f"<dict><key>n</key><integer>1_2</integer>{AL}</dict>",
    f"<dict><key>n</key><integer>0x_1f</integer>{AL}</dict>",
    f"<dict><key>n</key><real>nope</real>{AL}</dict>",
    f"<dict><key>n</key><real>1e5</real>{AL}</dict>",
    f"<dict>{AL}<key>again</key></dict>",
    "<dict><key>a</key><key>b</key><string>x</string></dict>",
    "<dict><string>x</string></dict>",
    "<array><key>a</key></array>",
    "<dict><key>AppleLanguages</key><array><string>zh&amp;TW</string><string>&#x7ae0;&#25991;</string><string><![CDATA[zh-TW]]></string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>&bogus;</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>&#0;</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>a<unknown>junk</unknown>b</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>a<b/>c</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>zh-TW</string><string>en</array></dict>",
    "<dict><key>AppleLanguages</key><array><string>zh-TW</string></array></dict><dict/>",
    "<dict><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>junk",
    "<dict><key>AppleLanguages</key><array><string>zh-TW</string></array></dict><!-- c -->",
    "<dict><!-- c --><key>AppleLanguages</key><!-- c --><array><string>zh-TW</string></array></dict>",
    "<dict><!-- a -- b --><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>",
    "<dict><?pi data?><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>zh-TW</string></array></dict><string>root2</string>",
    "<dict a=\"1\" b='2'><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>",
    '<dict a="1" a="2"><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>',
    "<dict a=1><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>",
    '<dict a="<"><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>',
    '<dict a="&amp;"><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>',
    '<dict a="&bogus;"><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>',
    "<dict><key>AppleLanguages</key><array><string>zh-TW</string></array></dict >",
    "<dict><key>AppleLanguages</key ><array><string>zh-TW</string></array></dict>",
    "<dict><key >AppleLanguages</key><array><string>zh-TW</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>zh\r\nTW</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>\x00",
    "<dict><key>AppleLanguages</key><array><string>zh\x01TW</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>\ufffe</string></array></dict>",
    "<dict><key>\u00e9</key><string>x</string><key>AppleLanguages</key><array><string>\u4e2d</string></array></dict>",
    "<dict><key></key><string>x</string><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>",
    "<dict><key></key><key>b</key><string>x</string></dict>",
    "<dict><key>a</key><dict><key>b</key><array/></dict><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>one</string></array><key>AppleLanguages</key><array><string>zh-TW</string></array></dict>",
    "<dict><key>AppleLanguages</key><array><string>zh-TW</string></array><key>AppleLanguages</key><string>x</string></dict>",
]
for body in xml_bodies:
    plist_cases.append(("xml", xml_plist(body)))
    plist_cases.append(("xml", xml_plist(body, head=b"")))
    plist_cases.append(("xml", xml_plist(body, head=XML_HEAD)))

# `<data>` is base64, and `binascii` decides what counts as base64.
DATA_TEXTS = [
    "YWI=",
    "YWI=YWI=",
    "YWI=\n\tYWI=",
    "YWI=\tYWI=",
    "YW==YW==",
    "Y=",
    "YWJj=",
    "YWJj==",
    "YWI",
    "YW",
    "Y",
    "",
    "YWI==",
    "====",
    "YW=Y",
    "YW=\nY==",
    "Y W I =",
    "YWJjZA",
    "YWJjZA=",
    "YWJjZA==",
    "YWJjZA===",
    "YWJjZ==",
    "\u00e9",
    "YW\u00e9I=",
    "**YWI=**",
    "YWJj\nZGVm",
    "YWJjZGVm=",
    "YWJjZGVmZ",
    "AAAA====",
    "=AAA",
    "A=A=A=A=",
]
for text in DATA_TEXTS:
    plist_cases.append(
        ("xml", xml_plist(f"<dict><key>d</key><data>{text}</data>{AL}</dict>"))
    )

# The XML declaration and the DOCTYPE are checked by expat before `plistlib` sees a tag.
PLAIN = f'<plist version="1.0"><dict>{AL}</dict></plist>'.encode()
ENTITY = b'<plist version="1.0"><dict><key>AppleLanguages</key><array><string>zh&bogus;TW</string></array></dict></plist>'
DECLS = [
    'version="1.0"',
    'version="1"',
    'version="1."',
    'version=".1"',
    'version="-"',
    'version="1.0.0"',
    'version="x"',
    'version=""',
    'version="a b"',
    'version=" 1.0"',
    "version='1.0\"",
    'version="1.0" ',
    'version = "1.0"',
    'version\n=\n"1.0"',
    "version='1.0'",
    'version="1.0"encoding="UTF-8"',
    'VERSION="1.0"',
    "version",
    "version=",
    'version="1.0',
    "version=1.0",
    'version="1.0" "x"',
    'v\u00e9rsion="1.0"',
    "",
    " ",
    'encoding="UTF-8"',
    'version="1.0" encoding="UTF-8"',
    'version="1.0"  encoding="UTF-8"  ',
    'version="1.0" encoding = "utf-8"',
    'version="1.0" encoding="UTF-8" standalone="no" ',
    'version="1.0" encoding="UTF-8" standalone="yes"',
    'version="1.0" standalone="no"',
    'version="1.0" standalone="yes"',
    'version="1.0" standalone="NO"',
    'version="1.0" standalone="yes "',
    'version="1.0" standalone=""',
    'version="1.0" standalone="maybe"',
    'version="1.0" standalone="no" encoding="UTF-8"',
    'version="1.0" encoding="UTF-8" extra="x"',
    'version="1.0" ENCODING="UTF-8"',
    'version="1.0" encoding=""',
    'version="1.0" encoding="8bit"',
    'version="1.0" encoding="x"',
    'version="1.0" encoding="A"',
    'version="1.0" encoding="foo"',
    'version="1.0" encoding="utf8"',
    'version="1.0" encoding="utf_8"',
    'version="1.0" encoding="Utf-8"',
    'version="1.0" encoding="UTF-8-SIG"',
    'version="1.0" encoding="latin1"',
    'version="1.0" encoding="ISO-8859-1"',
    'version="1.0" encoding="ascii"',
    'version="1.0" encoding="US-ASCII"',
    'version="1.0" encoding="ISO_8859-1"',
    'version="1.0" encoding="UCS-2"',
    'version="1.0" encoding="UTF-16"',
    'version="1.0" encoding="utf-16le"',
    'version="1.0" encoding="UTF-32"',
    'version="1.0" encoding="shift_jis"',
]
# Not recorded: other single-byte codecs (`windows-1252`, `ISO-8859-15`). Python accepts them and
# the Rust reader refuses them. The note in `plist.rs` lists this gap.
for decl in DECLS:
    for tail in (PLAIN, ENTITY):
        plist_cases.append(("xml", b"<?xml " + decl.encode() + b"?>" + tail))
for lead in (
    b"<?xml version='1.0'?>",
    b"<?XML version='1.0'?>",
    b"<?Xml version='1.0'?>",
    b" <?xml version='1.0'?>",
    b"<?xml?>",
    b"<?xml-stylesheet href='a'?>",
    b"<?xml:foo bar?>",
    b"<?foo?>",
    b"<?foo bar baz?>",
    b"<?1foo bar?>",
    b'<?foo"bar?>',
    b"<?foo?bar?>",
    b"<?xmlversion='1.0'?>",
):
    plist_cases.append(("xml", lead + PLAIN))
    plist_cases.append(("xml", XML_HEAD + lead + PLAIN))
DOCTYPES = [
    '<!DOCTYPE plist PUBLIC "-//A//B" "http://x/y.dtd">',
    '<!DOCTYPE plist SYSTEM "http://x/y.dtd">',
    "<!DOCTYPE plist [ <!ELEMENT a ANY> ]>",
    "<!DOCTYPE plist []>",
    "<!DOCTYPE plist>",
    '<!DOCTYPE plist PUBLIC "-//A//B" "x" [ <!ELEMENT a ANY> ]>',
    '<!DOCTYPE plist [ <!ENTITY % pe "x"> ]>',
    '<!DOCTYPE plist [ <!ENTITY e "x"> ]>',
    "<!DOCTYPE plist [ %pe; ]>",
    '<!DOCTYPE plist [ <!ELEMENT a (b|c)*> <!ELEMENT b EMPTY> <!ATTLIST a x CDATA #IMPLIED> <!NOTATION n SYSTEM "u"> ]>',
    "<!DOCTYPE plist [ <!ELEMENT a (#PCDATA|b)*> ]>",
    "<!DOCTYPE plist [ <!ELEMENT a ANE> ]>",
    "<!DOCTYPE plist [ <!ELEMENT ANY> ]>",
    "<!DOCTYPE plist [ <!ELEMENT a%pe;> ]>",
    "<!DOCTYPE plist [ <!ELEMENT a ANY <!-- c --> ]>",
    "<!DOCTYPE plist [ <!-- c --> <?pi x?> ]>",
    '<!DOCTYPE plist PUBLIC"-//A//B" "x">',
    '<!DOCTYPE plist PUBLIC "-//A//B""x">',
    '<!DOCTYPE plist PUBLIC "-//A//B" "x"[]>',
    '<!DOCTYPE plist PUBLIC "-//A//B" "x" >',
    '<!DOCTYPE plist PUBLIC "-//A//B" "x"\n>',
    '<!DOCTYPE plist PUBLIC "-//A//B">',
    '<!DOCTYPE plist SYSTEM "a" "b">',
    '<!DOCTYPE plist SYSTEM "a"x>',
    "<!DOCTYPE plist SYSTEM>",
    "<!DOCTYPE plist PUBLIC>",
    '<!DOCTYPE PUBLIC "-//A//B" "x">',
    '<!DOCTYPE a:b PUBLIC "-//A//B" "x">',
    '<!DOCTYPE 1a PUBLIC "-//A//B" "x">',
    '<!doctype plist PUBLIC "-//A//B" "x">',
    '<!DOCTYPE plist public "-//A//B" "x">',
    "<!DOCTYPE>",
    "<!DOCTYPE >",
    "<!DOCTYPE[",
    '<!DOCTYPE plist\n\tPUBLIC\n"-//A//B"\n"x"\n>',
    '<!DOCTYPE plist PUBLIC "-//A\t//B" "x">',
    '<!DOCTYPE plist PUBLIC "-//A&//B" "x">',
    "<!DOCTYPE plist PUBLIC '-//A\"//B' 'x'>",
    '<!DOCTYPE plist PUBLIC "-$@//B" "x">',
    '<!DOCTYPE plist PUBLIC "-`//B" "x">',
    '<!DOCTYPE plist PUBLIC "-<//B" "x">',
    '<!DOCTYPE plist PUBLIC "-\u00e9//B" "x">',
    '<!DOCTYPE plist PUBLIC "-//A//B" "x\ty">',
    '<!DOCTYPE plist PUBLIC "-//A//B" "x<y">',
    """<!DOCTYPE plist PUBLIC "-//A//B' "x">""",
    '<!DOCTYPE plist PUBLIC "-//A//B" "x"><!DOCTYPE plist PUBLIC "-//A//B" "x">',
]
for doctype in DOCTYPES:
    for head in (
        b"",
        XML_HEAD,
        b'<?xml version="1.0" standalone="yes"?>',
        b'<?xml version="1.0" standalone="no"?>',
        b"<!-- c -->",
        b"<?pi x?>",
    ):
        for tail in (PLAIN, ENTITY):
            plist_cases.append(("xml", head + doctype.encode() + tail))
plist_cases += [
    ("xml", b"\xef\xbb\xbf" + xml_plist(f"<dict>{AL}</dict>")),
    ("xml", b" " + xml_plist(f"<dict>{AL}</dict>")),
    ("xml", b"\n" + xml_plist(f"<dict>{AL}</dict>")),
    ("xml", XML_HEAD + b"\n" + b"<plist><dict>" + AL.encode() + b"</dict></plist>"),
    ("xml", b"<plist><dict>" + AL.encode() + b"</dict></plist>"),
    ("xml", b"<?xml version='1.0'?><plist><dict>" + AL.encode() + b"</dict></plist>"),
    (
        "xml",
        b"<?xml version='1.0'?>\n<?xml version='1.0'?><plist><dict>"
        + AL.encode()
        + b"</dict></plist>",
    ),
    (
        "xml",
        b"<?xml version='1.0'?><!DOCTYPE plist [<!ENTITY x 'y'>]><plist><dict>"
        + AL.encode()
        + b"</dict></plist>",
    ),
    (
        "xml",
        b"<?xml version='1.0'?><!DOCTYPE plist [<!ELEMENT a ANY>]><plist><dict>"
        + AL.encode()
        + b"</dict></plist>",
    ),
    (
        "xml",
        b"<?xml version='1.0'?><plist><!DOCTYPE plist><dict>"
        + AL.encode()
        + b"</dict></plist>",
    ),
    (
        "xml",
        b"<?xml version='1.0'?><plist><dict>" + AL.encode() + b"</dict></plist>"[:-8],
    ),
    (
        "xml",
        "\ufeff<?xml version='1.0'?><plist><dict>".encode("utf-16")
        + AL.encode("utf-16")[2:]
        + "</dict></plist>".encode("utf-16")[2:],
    ),
    ("xml", b"<plist"),
    ("xml", b"<plist>"),
    ("xml", b"<plist/>"),
    ("xml", b"<?xml"),
    ("xml", b"<?xml?>"),
    ("xml", b"<?xml version='1.0'?>"),
    ("binary", b"bplist00"),
    ("binary", b"bplist00" + b"\x00" * 24),
    ("binary", b"bplist00" + b"\x00" * 100),
    ("none", b""),
    ("none", b"\x00"),
    ("none", b"hello world"),
    ("none", b"{}"),
    ("none", b'{"AppleLanguages": ["zh-TW"]}'),
    ("none", b"bplist01" + b"\x00" * 40),
    ("none", bytes(range(256))),
]

# Damage valid files: flip, cut and overwrite bytes. The loader must fail on exactly the files
# that `plistlib` fails on, and read the same strings from the rest.
rng = random.Random(23)
seeds = [
    raw
    for fmt, raw in plist_cases
    if raw and fmt in ("xml", "binary") and 40 < len(raw) < 900
]
mutated: list[tuple[str, bytes]] = []
for _ in range(700):
    raw = bytearray(rng.choice(seeds))
    for _ in range(rng.randint(1, 3)):
        kind = rng.choice(["flip", "cut", "set", "insert", "delete", "swap"])
        if not raw:
            break
        i = rng.randrange(len(raw))
        if kind == "flip":
            raw[i] ^= 1 << rng.randrange(8)
        elif kind == "cut":
            del raw[i:]
        elif kind == "set":
            raw[i] = rng.choice(
                [
                    0,
                    1,
                    8,
                    9,
                    0x0F,
                    0x10,
                    0x22,
                    0x23,
                    0x33,
                    0x50,
                    0x60,
                    0xA0,
                    0xD0,
                    0xFF,
                    0x3C,
                    0x3E,
                    0x26,
                    0x3B,
                    0x22,
                ]
            )
        elif kind == "insert":
            raw.insert(i, rng.choice([0, 0x20, 0x3C, 0x3E, 0x26, 0xFF, 0x22]))
        elif kind == "delete":
            del raw[i]
        else:
            j = rng.randrange(len(raw))
            raw[i], raw[j] = raw[j], raw[i]
    mutated.append(("mutated", bytes(raw)))
plist_cases += mutated

data["macos_languages"] = [
    {
        "kind": kind,
        "plist": None if raw is None else b64(raw),
        "out": read_languages(raw),
    }
    for kind, raw in plist_cases
]

# ---------------------------------------------------------------- detect_system_lang

ENV_VALUES = [
    None,
    "",
    "C",
    "POSIX",
    "C.UTF-8",
    "en_US.UTF-8",
    "en_US",
    "zh_CN.UTF-8",
    "zh_TW.UTF-8",
    "zh_TW",
    "zh_HK.UTF-8",
    "zh_Hant_TW",
    "fr_FR.UTF-8",
    "de",
    "ja_JP.UTF-8:en_US",
    "fr:zh_TW:en",
    "fr:de",
    ":",
    "::zh_CN",
    "en:zh_TW",
    "zh_TW:en",
    " zh_TW ",
    "zh_TW@x:en",
]
env_cases = [{}]
rng = random.Random(31)
for _ in range(220):
    env = {}
    for name in i18n._POSIX_LANG_VARS:
        value = rng.choice(ENV_VALUES)
        if value is not None:
            env[name] = value
    if rng.random() < 0.15:
        env["HOME"] = "/nonexistent"
    env_cases.append(env)
for value in ENV_VALUES:
    for name in i18n._POSIX_LANG_VARS:
        if value is not None:
            env_cases.append({name: value})

macos_plists = [None]
for langs in (
    [],
    ["zh-Hans-CN", "en-US"],
    ["zh-Hant-TW", "en-US"],
    ["fr-FR", "de-DE"],
    ["fr-FR", "en-GB"],
    ["C"],
    ["x", "zh-HK"],
):
    macos_plists.append(dumps({"AppleLanguages": langs}, plistlib.FMT_BINARY))
macos_plists.append(dumps({"AppleLanguages": ["zh-TW"]}, plistlib.FMT_XML))
macos_plists.append(b"garbage")

system = []
for platform in ("darwin", "linux", "win32", "freebsd13"):
    for env in env_cases:
        plists = macos_plists if platform == "darwin" else [None, macos_plists[2]]
        for raw in plists:
            if platform == "darwin" and len(system) > 3000:
                continue
            home = Path(tempfile.mkdtemp(prefix="aiia-i18n-home-"))
            try:
                if raw is not None:
                    path = home / "Library" / "Preferences" / ".GlobalPreferences.plist"
                    path.parent.mkdir(parents=True)
                    path.write_bytes(raw)
                out = i18n.detect_system_lang(platform=platform, environ=env, home=home)
            finally:
                shutil.rmtree(home, ignore_errors=True)
            system.append(
                {
                    "platform": platform,
                    "env": env,
                    "plist": None if raw is None else b64(raw),
                    "out": out,
                }
            )
data["detect_system_lang"] = system

# ---------------------------------------------------------------- resolve_lang

resolve = []
for configured in (
    None,
    "",
    " ",
    "auto",
    "AUTO",
    " Auto ",
    "en",
    "EN",
    "zh-CN",
    "zh-TW",
    "zh",
    "zh-hant",
    "fr",
    "xx",
    "\u3000auto\u3000",
    "\u212a",
    "zh_TW",
    "auto\x00",
):
    for system_lang in (None, "en", "zh-CN", "zh-TW"):
        with mock.patch.object(i18n, "detect_system_lang", lambda s=system_lang: s):
            out = i18n.resolve_lang(configured)
        resolve.append({"configured": configured, "system": system_lang, "out": out})
data["resolve_lang"] = resolve

# ---------------------------------------------------------------- get_locale_message

keys = list(i18n._MESSAGES["en"].keys())
unknown_keys = [
    "nope",
    "",
    " ",
    "feedback.submitted ",
    "FEEDBACK.SUBMITTED",
    "feedback",
    "{limit}",
    "{{limit}}",
    "a {limit} b {limit}",
    "{limit} {parts}",
    "{0}",
    "{}",
    "{{}}",
    "{{{limit}}}",
    "{limit}}}",
    "{{{{x}}}}",
    "\u4e2d\u6587{limit}",
    "{\u4e2d}",
    "{_x}",
    "{x1}",
]
kwarg_sets: list[dict[str, Any]] = [
    {},
    {"limit": "5 MB"},
    {"limit": "1", "field_limit": "2", "parts": "3"},
    {"limit": 1, "field_limit": 2, "parts": 3},
    {"limit": "1"},
    {"parts": "3"},
    {"detail": "boom"},
    {"detail": ""},
    {"detail": "{limit} {{x}} {"},
    {"fields": "a, b"},
    {"fields": "\u4e2d\u6587"},
    {"extra": "x"},
    {"unknown": 1, "limit": "9"},
    {"limit": "{limit}"},
    {
        "limit": "x",
        "field_limit": "y",
        "parts": "z",
        "detail": "d",
        "fields": "f",
        "x": "q",
        "_x": "u",
        "x1": "w",
        "\u4e2d": "c",
    },
]
langs = ["en", "zh-CN", "zh-TW", "fr", "", "EN", "zh-cn", "zh", " en", "xx-YY"]
messages = []
for key, lang, kwargs in itertools.product(keys + unknown_keys, langs, kwarg_sets):
    if (
        lang not in ("en", "zh-CN", "zh-TW", "fr")
        and key not in keys[:4] + unknown_keys[:6]
    ):
        continue
    if key in unknown_keys and lang not in ("en", "zh-CN"):
        continue
    messages.append(
        {
            "key": key,
            "lang": lang,
            "kwargs": kwargs,
            "out": i18n.get_locale_message(key, lang, **kwargs),
        }
    )
data["get_locale_message"] = messages

write_vectors("i18n", data)
