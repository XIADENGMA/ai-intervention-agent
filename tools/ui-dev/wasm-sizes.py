#!/usr/bin/env python3
"""Attribute the code bytes of a wasm module (with a name section) to crates.

Usage: wasm-sizes.py MODULE.wasm [TOP_N]
"""

import collections
import pathlib
import re
import sys


def leb(data, pos):
    result = 0
    shift = 0
    while True:
        b = data[pos]
        pos += 1
        result |= (b & 0x7F) << shift
        if not b & 0x80:
            return result, pos
        shift += 7


def sections(data):
    pos = 8
    while pos < len(data):
        sid = data[pos]
        size, p2 = leb(data, pos + 1)
        yield sid, p2, size
        pos = p2 + size


def demangle(name):
    if name.startswith("_ZN") and name.endswith("E"):
        body = name[3:-1]
        parts = []
        i = 0
        while i < len(body):
            j = i
            while j < len(body) and body[j].isdigit():
                j += 1
            if j == i:
                break
            n = int(body[i:j])
            parts.append(body[j : j + n])
            i = j + n
        if parts and re.fullmatch(r"h[0-9a-f]{16}", parts[-1]):
            parts.pop()
        text = "::".join(parts)
        text = text.replace("$LT$", "<").replace("$GT$", ">").replace("$u20$", " ")
        text = text.replace("$C$", ",").replace("$RF$", "&").replace("..", "::")
        return text
    return name


CRATES = [
    "comrak",
    "typed_arena",
    "entities",
    "caseless",
    "emojis",
    "regex_automata",
    "regex_syntax",
    "regex",
    "serde_json",
    "serde",
    "leptos",
    "reactive_graph",
    "tachys",
    "reactive_stores",
    "or_poisoned",
    "web_sys",
    "js_sys",
    "wasm_bindgen_futures",
    "wasm_bindgen",
    "aiia_ui_render",
    "aiia_ui_lottie",
    "aiia_ui_core",
    "aiia_ui_web",
    "aiia_ui",
    "aiia_types",
    "unicode_normalization",
    "unicode_general_category",
    "memchr",
    "hashbrown",
    "indexmap",
    "url",
    "idna",
    "percent_encoding",
    "base64",
    "chrono",
    "slotmap",
    "slab",
    "smallvec",
    "futures_util",
    "futures_channel",
    "futures_executor",
    "futures",
    "rustc_hash",
    "dlmalloc",
    "std",
    "core",
    "alloc",
    "compiler_builtins",
    "unicode_segmentation",
    "unicode_width",
    "unicode_xid",
    "xxhash_rust",
    "ahash",
    "once_cell",
    "send_wrapper",
    "paste",
    "pin_project_lite",
    "html_escape",
    "oco_ref",
    "throw_error",
    "const_str_slice_concat",
    "next_tuple",
    "either_of",
    "itertools",
    "tinyvec",
    "tinystr",
    "icu_",
    "litemap",
    "zerovec",
    "yoke",
    "idna_adapter",
    "form_urlencoded",
    "fnv",
    "bitflags",
    "libm",
    "num_traits",
]


def crate_of(demangled):
    best = None
    best_pos = None
    for crate in CRATES:
        m = re.search(r"(?<![A-Za-z0-9_])" + re.escape(crate), demangled)
        if m and (best_pos is None or m.start() < best_pos):
            best, best_pos = crate, m.start()
    return best or "(other)"


def main():
    path = sys.argv[1]
    top = int(sys.argv[2]) if len(sys.argv) > 2 else 40
    data = pathlib.Path(path).read_bytes()
    imports = 0
    code = None
    names = {}
    for sid, start, size in sections(data):
        if sid == 2:
            pos = start
            count, pos = leb(data, pos)
            for _ in range(count):
                ln, pos = leb(data, pos)
                pos += ln
                ln, pos = leb(data, pos)
                pos += ln
                kind = data[pos]
                pos += 1
                if kind == 0:
                    _, pos = leb(data, pos)
                    imports += 1
                elif kind == 1:
                    pos += 1
                    flags = data[pos]
                    pos += 1
                    _, pos = leb(data, pos)
                    if flags & 1:
                        _, pos = leb(data, pos)
                elif kind == 2:
                    flags = data[pos]
                    pos += 1
                    _, pos = leb(data, pos)
                    if flags & 1:
                        _, pos = leb(data, pos)
                elif kind == 3:
                    pos += 2
                elif kind == 4:
                    pos += 1
                    _, pos = leb(data, pos)
        elif sid == 10:
            code = (start, size)
        elif sid == 0:
            pos = start
            ln, pos = leb(data, pos)
            label = data[pos : pos + ln].decode()
            pos += ln
            if label == "name":
                end = start + size
                while pos < end:
                    sub = data[pos]
                    pos += 1
                    subsize, pos = leb(data, pos)
                    if sub == 1:
                        p = pos
                        count, p = leb(data, p)
                        for _ in range(count):
                            idx, p = leb(data, p)
                            ln2, p = leb(data, p)
                            names[idx] = data[p : p + ln2].decode(errors="replace")
                            p += ln2
                    pos += subsize
    if code is None:
        sys.exit("no code section")
    pos, _ = code
    count, pos = leb(data, pos)
    by_crate = collections.Counter()
    bodies = collections.defaultdict(list)
    by_fn = []
    total = 0
    for i in range(count):
        size, p2 = leb(data, pos)
        idx = imports + i
        name = demangle(names.get(idx, f"func{idx}"))
        crate = crate_of(name)
        by_crate[crate] += size
        by_fn.append((size, name))
        bodies[crate].append(data[p2 : p2 + size])
        total += size
        pos = p2 + size
    print(f"code bytes {total}, functions {count}, named {len(names)}")
    try:
        import brotli
    except ImportError:
        brotli = None
    all_br = 0
    for crate, size in by_crate.most_common(top):
        if brotli:
            comp = len(brotli.compress(b"".join(bodies[crate]), quality=9, lgwin=22))
            all_br += comp
            print(f"{size:9d} {100 * size / total:5.1f}%  br~{comp:8d}  {crate}")
        else:
            print(f"{size:9d} {100 * size / total:5.1f}%  {crate}")
    if brotli:
        whole = len(
            brotli.compress(
                b"".join(b for v in bodies.values() for b in v), quality=9, lgwin=22
            )
        )
        print(f"sum of per-crate br {all_br}, whole code br {whole}")
    print("--- biggest functions")
    for size, name in sorted(by_fn, reverse=True)[:25]:
        print(f"{size:8d}  {name[:150]}")


main()
