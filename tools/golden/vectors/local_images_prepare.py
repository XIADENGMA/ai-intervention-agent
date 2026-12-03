"""Record `prepare_prompt_images` and `encode_prompt_images` of `local_images.py`.

`prepare_prompt_images` finds the references of a prompt, looks for the files, reads the images
and builds the prompt that goes to the Web UI. It reads the files of a tree, so a case names a
tree and the folders that are allowed. The trees are in the vector file, and the Rust test
builds the same ones. `<root>` stands for the folder of the tree in a prompt and in a result.

Sets:

- `trees`: the trees. `small` has images of every format, names that need care (spaces, `%`,
  `#`, `?`, non-ASCII), links that stay inside and links that lead out, loops, a pipe, a folder
  named like an image and a file that cannot be read. `big` has files at the size limits.
- `prepare`: a case is a tree, the folders that are allowed (`roots`, below the root of the
  tree), the home, the task id and the prompt. The result is the prompt that Python builds, the
  images as `[mime_type, size, sha256]` and the references that were skipped with the name of
  the reason.
- `encode`: `encode_prompt_images` for lists of images.

Each case runs under two roots of different lengths, and the recorder stops if the results
differ, because the Rust test runs under a root of its own. A file that cannot be read needs a
user who is not the superuser, and so does the recorder.
"""

from __future__ import annotations

import hashlib
import os
import random
from pathlib import Path
from typing import Any
from unittest import mock

from _local_images_prompts import DESTINATIONS, hand_prompts, random_prompt
from _local_images_tree import blur, fill, tree
from _uploads_blob import Blob
from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import local_images as li  # noqa: E402

MIB = 1024 * 1024

PNG_HEAD = b"\x89PNG\r\n\x1a\n"
TEXT = b"plain text, not an image"
SVG = b'<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"></svg>'


def png(tag: int) -> bytes:
    return PNG_HEAD + b"\x00\x00\x00\rIHDR" + bytes([tag]) * 12


def jpeg(tag: int) -> bytes:
    return b"\xff\xd8\xff\xe0\x00\x10JFIF" + bytes([tag]) * 12


def gif(tag: int) -> bytes:
    return b"GIF89a" + bytes([tag]) * 12


def webp(tag: int) -> bytes:
    return b"RIFF\x00\x00\x00\x00WEBPVP8 " + bytes([tag]) * 8


def bmp(tag: int) -> bytes:
    return b"BM" + bytes([tag]) * 12 + (40).to_bytes(4, "little") + bytes(8)


def avif(tag: int) -> bytes:
    return b"\x00\x00\x00\x1cftypavif" + bytes([tag]) * 12


def spec(data: bytes) -> list[Any]:
    return Blob(data).spec()


def sized(head: bytes, size: int) -> list[Any]:
    """A file that starts with `head` and is `size` bytes long."""
    return Blob(head, (0, size - len(head))).spec()


SMALL: dict[str, Any] = {
    "dirs": [
        "work",
        "work/sub",
        "work/sub/deep",
        "work/folder.png",
        "work/empty",
        "outside",
        "outside/inner",
        "home",
        "home/pics",
        "tmp",
        "many",
    ],
    "files": {
        "work/a.png": spec(png(1)),
        "work/b.jpg": spec(jpeg(2)),
        "work/c.gif": spec(gif(3)),
        "work/d.webp": spec(webp(4)),
        "work/e.bmp": spec(bmp(5)),
        "work/f.avif": spec(avif(6)),
        "work/g.jpeg": spec(jpeg(7)),
        "work/UPPER.PNG": spec(png(8)),
        "work/Mixed.JpG": spec(jpeg(9)),
        "work/a b.png": spec(png(10)),
        "work/a%20b.png": spec(png(11)),
        "work/a#b.png": spec(png(12)),
        "work/a?b.png": spec(png(13)),
        "work/\u00e9.png": spec(png(14)),
        "work/\u4e2d\u6587.png": spec(png(15)),
        "work/\U0001f600.png": spec(png(16)),
        "work/a(b).png": spec(png(17)),
        "work/a'b.png": spec(png(18)),
        "work/a&b.png": spec(png(19)),
        "work/a.png.bak": spec(png(20)),
        "work/not-image.png": spec(TEXT),
        "work/noext": spec(png(21)),
        "work/.png": spec(png(22)),
        "work/png": spec(png(23)),
        "work/pic.svg": spec(SVG),
        "work/empty.png": [],
        "work/gif-as.png": spec(gif(24)),
        "work/png-as.jpg": spec(png(25)),
        "work/tiny.png": spec(PNG_HEAD),
        "work/trunc.bmp": spec(b"BM" + bytes(4)),
        "work/bad-dib.bmp": spec(b"BM" + bytes(12) + (41).to_bytes(4, "little")),
        "work/sub/s.png": spec(png(26)),
        "work/sub/b.jpg": spec(jpeg(27)),
        "work/sub/deep/d.png": spec(png(28)),
        "work/dot.dir/.hidden.png": spec(png(29)),
        "work/sub.dir/x.png": spec(png(30)),
        "work/locked.png": spec(png(31)),
        "outside/o.png": spec(png(40)),
        "outside/secret.txt": spec(TEXT),
        "outside/inner/i.png": spec(png(41)),
        "home/h.png": spec(png(50)),
        "home/pics/hp.png": spec(png(51)),
        "tmp/t.png": spec(png(60)),
        **{f"many/i{n}.png": spec(png(70 + n)) for n in range(10)},
    },
    "links": {
        "work/link-in.png": "a.png",
        "work/link-abs.png": "<root>/work/a.png",
        "work/link-out.png": "<root>/outside/o.png",
        "work/link-out-rel.png": "../outside/o.png",
        "work/link-dir": "sub",
        "work/link-out-dir": "../outside",
        "work/loop1": "loop2",
        "work/loop2": "loop1",
        "work/dangling.png": "missing.png",
        "work/link-to-folder.png": "folder.png",
        "work/chain1.png": "chain2.png",
        "work/chain2.png": "a.png",
        "work/home-link.png": "<root>/home/h.png",
        "work/link-svg.png": "pic.svg",
        "work/link-text.png": "not-image.png",
        "work/a-link.jpg": "a.png",
        "work/up": "..",
        "alias": "work",
    },
    "fifos": ["work/pipe.png"],
    "locked": ["work/locked.png"],
}

BIG: dict[str, Any] = {
    "dirs": ["work"],
    "files": {
        "work/m1.png": sized(PNG_HEAD, 6 * MIB),
        "work/m2.png": sized(PNG_HEAD, 6 * MIB),
        "work/m3.png": sized(PNG_HEAD, 6 * MIB),
        "work/p8a.png": sized(PNG_HEAD, 8 * MIB),
        "work/p8b.jpg": sized(b"\xff\xd8\xff\xe0", 8 * MIB),
        "work/over.png": sized(PNG_HEAD, 8 * MIB + 1),
        "work/under.png": sized(PNG_HEAD, 8 * MIB - 1),
        "work/small.png": spec(png(3)),
        "work/small2.png": spec(png(4)),
    },
}

TREES = {"small": SMALL, "big": BIG}

# --- the prompts -------------------------------------------------------------------------------

ALL_FORMATS = "![a](a.png) ![b](b.jpg) ![c](c.gif) ![d](d.webp) ![e](e.bmp) ![f](f.avif) ![g](g.jpeg)"

SMALL_PROMPTS = [
    # Every format, and the suffix rules.
    ALL_FORMATS,
    "![a](UPPER.PNG) ![b](Mixed.JpG)",
    "![a](a.png.bak)",
    "![a](noext) ![b](png) ![c](.png)",
    "![a](pic.svg)",
    "![a](not-image.png)",
    "![a](empty.png)",
    "![a](gif-as.png)",
    "![a](png-as.jpg)",
    "![a](tiny.png)",
    "![a](trunc.bmp) ![b](bad-dib.bmp)",
    # Where the file is.
    "![a](a.png)",
    "![a](./a.png)",
    "![a](sub/s.png)",
    "![a](./sub/./deep/d.png)",
    "![a](sub//deep///d.png)",
    "![a](sub/../a.png)",
    "![a](sub/deep/../../a.png)",
    "![a](../outside/o.png)",
    "![a](../work/a.png)",
    "![a](sub/../../work/a.png)",
    "![a](<root>/work/a.png)",
    "![a](<root>/work/sub/../a.png)",
    "![a](<root>/outside/o.png)",
    "![a](<root>/work/missing.png)",
    "![a](<root>/missing/a.png)",
    "![a](/nonexistent-aiia-xyz/a.png)",
    "![a](/)",
    "![a](/etc/passwd)",
    "![a](/etc/hosts.png)",
    "![a](missing.png)",
    "![a](sub)",
    "![a](folder.png)",
    "![a](empty)",
    "![a](dot.dir/.hidden.png)",
    "![a](sub.dir/x.png)",
    # Links.
    "![a](link-in.png)",
    "![a](link-abs.png)",
    "![a](link-out.png)",
    "![a](link-out-rel.png)",
    "![a](link-dir/s.png)",
    "![a](link-dir/deep/d.png)",
    "![a](link-out-dir/o.png)",
    "![a](loop1)",
    "![a](loop1/x.png)",
    "![a](dangling.png)",
    "![a](link-to-folder.png)",
    "![a](chain1.png)",
    "![a](home-link.png)",
    "![a](link-svg.png)",
    "![a](link-text.png)",
    "![a](a-link.jpg)",
    "![a](up/outside/o.png)",
    "![a](up/work/a.png)",
    "![a](<root>/alias/a.png)",
    "![a](<root>/alias/link-out.png)",
    "![a](pipe.png)",
    "![a](locked.png)",
    # Names.
    "![a](a b.png)",
    "![a](<a b.png>)",
    "![a](a%20b.png)",
    "![a](a%2520b.png)",
    "![a](a%20c.png)",
    "![a](a#b.png)",
    "![a](a%23b.png)",
    "![a](a?b.png)",
    "![a](a%3Fb.png)",
    "![a](a.png?v=1)",
    "![a](a.png#frag)",
    "![a](a.png?v=1#frag)",
    "![a](a.png#frag?x)",
    "![a](a.png%3Fv=1)",
    "![a](\u00e9.png)",
    "![a](%C3%A9.png)",
    "![a](%c3%a9.png)",
    "![a](\u4e2d\u6587.png)",
    "![a](%E4%B8%AD%E6%96%87.png)",
    "![a](\U0001f600.png)",
    "![a](%F0%9F%98%80.png)",
    "![a](a\\(b\\).png)",
    "![a](a(b).png)",
    "![a](a'b.png)",
    "![a](a&b.png)",
    "![a](a&amp;b.png)",
    '<img src="a&amp;b.png">',
    '<img src="a&#46;png">',
    '<img src="a%20b.png">',
    '<img src="a b.png">',
    "![a](a.png%00)",
    "![a](a%00.png)",
    "![a](%2e%2e/outside/o.png)",
    "![a](%2e%2e%2foutside%2fo.png)",
    "![a](..%2foutside/o.png)",
    "![a](sub%2fs.png)",
    "![a](sub%5cs.png)",
    "![a](sub\\s.png)",
    # file: URIs.
    "![a](file://<root>/work/a.png)",
    "![a](file://localhost<root>/work/a.png)",
    "![a](file://LOCALHOST<root>/work/a.png)",
    "![a](file://host<root>/work/a.png)",
    "![a](file:<root>/work/a.png)",
    "![a](FILE://<root>/work/a.png)",
    "![a](file://<root>/work/a%20b.png)",
    "![a](file://<root>/work/a b.png)",
    "![a](<file://<root>/work/a b.png>)",
    "![a](file://<root>/work/a.png?x=1#y)",
    "![a](file://<root>/outside/o.png)",
    "![a](file://<root>/work/missing.png)",
    "![a](file:///)",
    "![a](file://)",
    "![a](file:)",
    "![a](file:a.png)",
    "![a](file:///C:/dir/a.png)",
    '<img src="file://<root>/work/a.png">',
    # Not local.
    "![a](http://example.com/a.png)",
    "![a](HTTPS://example.com/a.png)",
    "![a](data:image/png;base64,AAAA)",
    "![a](#frag)",
    "![a](//host/share/a.png)",
    "![a](mailto:me@example.com)",
    "![a](a:b)",
    "![a](ftp://host/a.png)",
    "![a](x-y.z+w:rest)",
    "![a](\\\\host\\share\\a.png)",
    "![a](C:\\dir\\a.png)",
    "![a](C:/dir/a.png)",
    "![a](c:a.png)",
    "![a]()",
    "![a]( )",
    "![a](<>)",
    # `~`.
    "![a](~/h.png)",
    "![a](~/pics/hp.png)",
    "![a](~\\h.png)",
    "![a](~)",
    "![a](~/)",
    "![a](~/missing.png)",
    "![a](~user/h.png)",
    "![a](~nosuchuser_zzzz/h.png)",
    "![a](a~b.png)",
    "![a](./~/h.png)",
    "![a](%7E/h.png)",
    "![a](file://<root>/home/h.png)",
    "![a](<root>/home/h.png)",
    # Tags.
    '<img src="a.png">',
    '<img src="a.png" alt="the a">',
    '<img alt="the a" src=\'b.jpg\' width="10">',
    "<img src=a.png>",
    "<img src=sub/s.png alt=x>",
    '<img src="missing.png" alt="gone">',
    '<img src="../outside/o.png" alt="out">',
    '<img src="http://example.com/a.png" alt="web">',
    '<img alt="no source">',
    '<img src="">',
    '<img src="a.png" alt="*em* _em_ `code` [link](x) \\ back">',
    '<img src="a.png" alt="line one\nline two">',
    '<IMG SRC="a.png">',
    '<img src="a.png"><img src="b.jpg">',
    '<img src="a.png" alt="x"> ![a](a.png)',
    # Repeats and order.
    "![a](a.png) ![b](a.png) ![c](./a.png) ![d](sub/../a.png)",
    "![a](a.png) ![b](link-in.png) ![c](link-abs.png)",
    "![b](b.jpg) ![a](a.png) ![b](b.jpg)",
    "![a](a.png) ![x](missing.png) ![a](a.png)",
    '![a](a.png) <img src="a.png"> ![a](a.png "title")',
    "![a](a.png)![b](b.jpg)![c](c.gif)",
    "![a](a.png)\n![b](b.jpg)\r\n![c](c.gif)",
    # Code is left alone.
    "`![a](a.png)`",
    "```\n![a](a.png)\n```\n![b](b.jpg)",
    '`<img src="a.png">` <img src="b.jpg">',
    "\\![a](a.png) ![b](b.jpg)",
    # Many images.
    " ".join(f"![i{n}](../many/i{n}.png)" for n in range(10)),
    " ".join(f"![i{n}](../many/i{n}.png)" for n in range(8)),
    " ".join(f"![i{n}](../many/i{n}.png)" for n in range(9)),
    " ".join(f"![i{n}](../many/i{n}.png)" for n in range(10))
    + " ![again](../many/i0.png)",
    " ".join(f"![i{n}](../many/i{n}.png)" for n in (9, 8, 7, 6, 5, 4, 3, 2, 1, 0)),
    "![a](a.png) " * 300,
    "![a](missing.png) " * 300,
    "![a](missing.png) " * 256 + "![b](a.png)",
    "![a](missing.png) " * 257 + "![b](a.png)",
    '<img src="a.png"> ' * 300,
    '<img src="missing.png"> ' * 300,
    "![a](a.png) " * 255 + '<img src="b.jpg"> ' * 300,
    # Placeholders of every length.
    "![a](" + "x" * 119 + ".png)",
    "![a](" + "x" * 130 + ".png)",
    "![a](" + "x" * 230 + ".png)",
    "![a](" + "\u00e9" * 130 + ".png)",
    "![a](`" + "x" * 5 + "`.png)",
    "![a](a|b.png)",
    '<img src="' + "x" * 130 + '.png">',
    '<img src="x|y`z.png">',
    "![a](" + "x" * 2040 + ".png)",
    "![a](" + "x" * 2043 + ".png)",
    '<img src="' + "x" * 2043 + '.png">',
]

MANY_PROMPTS = [
    " ".join(f"![i{n}](i{n}.png)" for n in range(10)),
    " ".join(f"![i{n}](i{n}.png)" for n in range(8)),
    " ".join(f"![i{n}](i{n}.png)" for n in range(9)),
    " ".join(f"![i{n}](i{n}.png)" for n in range(10)) + " ![again](i0.png)",
    " ".join(f"![i{n}](i{n}.png)" for n in range(10)) + " ![again](i9.png)",
    " ".join(f"![i{n}](i{n}.png)" for n in (9, 8, 7, 6, 5, 4, 3, 2, 1, 0)),
    " ".join(f'<img src="i{n}.png" alt="n{n}">' for n in range(10)),
    " ".join(f"![i{n}](i{n}.png) ![x](missing.png)" for n in range(10)),
    " ".join(
        f"![i{n}](i{n}.png)" if n % 2 else f'<img src="i{n}.png">' for n in range(12)
    ),
    "![a](i0.png) " * 20 + "![b](i1.png)",
    " ".join(f"![i{n}](./i{n}.png)" for n in range(10)),
]

BIG_PROMPTS = [
    "![a](m1.png)",
    "![a](m1.png) ![b](m2.png)",
    "![a](m1.png) ![b](m2.png) ![c](m3.png)",
    "![a](m1.png) ![b](m2.png) ![c](m3.png) ![d](small.png)",
    "![a](m1.png) ![b](m2.png) ![c](m3.png) ![d](m1.png)",
    "![a](p8a.png)",
    "![a](p8a.png) ![b](p8b.jpg)",
    "![a](p8a.png) ![b](p8b.jpg) ![c](small.png)",
    "![a](p8a.png) ![b](p8b.jpg) ![c](p8a.png) ![d](p8b.jpg)",
    "![a](p8a.png) ![b](p8b.jpg) ![c](small.png) ![d](small2.png)",
    "![a](p8a.png) ![b](small.png) ![c](p8b.jpg)",
    "![a](p8b.jpg) ![b](p8a.png) ![c](small.png)",
    "![a](small.png) ![b](p8a.png) ![c](p8b.jpg)",
    "![a](over.png)",
    "![a](over.png) ![b](small.png)",
    "![a](under.png)",
    "![a](under.png) ![b](p8a.png)",
    "![a](under.png) ![b](p8a.png) ![c](small.png)",
    "![a](m1.png) ![b](over.png) ![c](m2.png) ![d](m3.png)",
    "![a](small.png) ![b](small2.png)",
    '<img src="p8a.png" alt="big"> <img src="p8b.jpg"> <img src="small.png">',
]

ROOT_SETS: list[list[str]] = [
    ["work"],
    ["work", "home"],
    [],
    ["outside"],
    ["work/sub"],
    ["tmp", "home/pics"],
    ["."],
    ["work", "work/sub"],
    ["alias"],
]


def prepare_cases() -> list[dict[str, Any]]:
    cases = []

    def add(prompt: str, roots: list[str], tree_name: str = "small") -> None:
        cases.append(
            {
                "tree": tree_name,
                "roots": roots,
                "home": "home",
                "task_id": "task-1",
                "prompt": prompt,
            }
        )

    for prompt in SMALL_PROMPTS:
        add(prompt, ["work"])
        add(prompt, ["work", "home"])
    for prompt in MANY_PROMPTS:
        add(prompt, ["many"])
        add(prompt, ["many", "work"])
    for roots in ROOT_SETS[2:]:
        for prompt in SMALL_PROMPTS[::5]:
            add(prompt, roots)
    for prompt in hand_prompts():
        add(prompt.replace("{tree}", "<root>/work"), ["work"])
    rng = random.Random(51)
    for _ in range(500):
        add(random_prompt(rng, rng.randint(1, 8)), ["work", "work/sub"])
    for destination in DESTINATIONS:
        add(f"![x]({destination})", ["work"])
        add(f"<img src={destination.replace(' ', '%20')} alt=x>", ["work"])
    for prompt in BIG_PROMPTS:
        add(prompt, ["work"], "big")
    for task_id in ("t", "my-task 1", "a/b", "\u00e9", "x" * 80):
        cases.append(
            {
                "tree": "small",
                "roots": ["work"],
                "home": "home",
                "task_id": task_id,
                "prompt": '![a](a.png) <img src="b.jpg" alt="x"> ![z](missing.png)',
            }
        )
    seen: set[str] = set()
    unique = []
    for case in cases:
        key = repr(case)
        if key not in seen:
            seen.add(key)
            unique.append(case)
    return unique


def python_prepare(case: dict[str, Any], root: Path) -> dict[str, Any]:
    roots = [Path(os.path.realpath(root / rel)) for rel in case["roots"]]
    home = root / case["home"]
    with mock.patch.object(li, "safe_home", lambda: home):
        prepared = li.prepare_prompt_images(
            fill(case["prompt"], root), case["task_id"], roots
        )
    return {
        "prompt": blur(prepared.prompt, root),
        "images": [
            [
                image.mime_type,
                len(image.data),
                hashlib.sha256(image.data).hexdigest(),
            ]
            for image in prepared.images
        ],
        "skipped": [
            [blur(skipped.ref, root), skipped.reason.name]
            for skipped in prepared.skipped
        ],
    }


def record_prepare() -> list[dict[str, Any]]:
    cases = prepare_cases()
    results: list[dict[str, Any] | None] = [None] * len(cases)
    for name, tree_spec in TREES.items():
        wanted = [number for number, case in enumerate(cases) if case["tree"] == name]
        with tree(tree_spec) as short, tree(tree_spec, extra_depth=30) as long:
            for number in wanted:
                case = cases[number]
                first, second = python_prepare(case, short), python_prepare(case, long)
                if first != second:
                    raise SystemExit(
                        f"the root changes the result of {case!r}:\n{first!r}\n{second!r}"
                    )
                results[number] = first
    out = []
    for case, result in zip(cases, results, strict=True):
        assert result is not None
        reads_locked = "locked.png" in case["prompt"]
        out.append(
            {
                **case,
                "out": result,
                **({"needs_unreadable": True} if reads_locked else {}),
            }
        )
    return out


# --- encode ------------------------------------------------------------------------------------


def record_encode() -> list[dict[str, Any]]:
    everything = bytes(range(256))
    cases = [
        [],
        [("image/png", Blob(png(1)))],
        [("image/png", Blob(png(1))), ("image/jpeg", Blob(jpeg(2)))],
        [("image/gif", Blob(b""))],
        [("image/png", Blob(b"a"))],
        [("image/png", Blob(b"ab"))],
        [("image/png", Blob(b"abc"))],
        [("image/png", Blob(b"abcd"))],
        [("image/webp", Blob(everything))],
        [("image/bmp", Blob(everything * 3 + b"x"))],
        [("image/avif", Blob(b"\xfb\xff\xfe\xff"))],
        [("image/png", Blob(PNG_HEAD, (255, 100000)))],
        [("image/png", Blob((0, 1 * MIB)))],
        [("text/odd \u00e9", Blob(b"x")), ("", Blob(b"y"))],
        [("image/png", Blob(png(n))) for n in range(10)],
    ]
    out = []
    for images in cases:
        built = [li.PromptImage(mime, blob.data()) for mime, blob in images]
        out.append(
            {
                "images": [
                    {"mime_type": mime, "data": blob.spec()} for mime, blob in images
                ],
                "out": li.encode_prompt_images(built),
            }
        )
    return out


def main() -> None:
    if os.geteuid() == 0:
        raise SystemExit("run the recorder as a user who is not the superuser")
    write_vectors(
        "local_images_prepare",
        {
            "trees": TREES,
            "prepare": record_prepare(),
            "encode": record_encode(),
        },
    )


if __name__ == "__main__":
    main()
