"""Images for the upload vectors, built with `struct` and `zlib`.

The validator reads magic numbers and scans bytes. It does not decode pixels and it does not use
Pillow, so a picture is a header and a few bytes of data. Every input is the same on every run:
the generators use a seeded `random.Random` and no clock.
"""

from __future__ import annotations

import random
import struct
import zlib

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


def png_chunk(kind: bytes, payload: bytes) -> bytes:
    body = kind + payload
    return struct.pack(">I", len(payload)) + body + struct.pack(">I", zlib.crc32(body))


def png(width: int, height: int, *, noise: int | None = None) -> bytes:
    """A PNG with a real IHDR, one IDAT and an IEND. Pixels are a gradient, or noise from a seed."""
    rng = random.Random(0 if noise is None else noise)
    rows = []
    for y in range(height):
        if noise is None:
            pixels = bytes(
                (x * 3 + y + channel) % 256
                for x in range(width)
                for channel in range(3)
            )
        else:
            pixels = rng.randbytes(width * 3)
        rows.append(b"\x00" + pixels)
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        PNG_SIGNATURE
        + png_chunk(b"IHDR", header)
        + png_chunk(b"IDAT", zlib.compress(b"".join(rows), 9))
        + png_chunk(b"IEND", b"")
    )


def jpeg(marker: int, *, scan: int = 200, seed: int = 0) -> bytes:
    """A JPEG that starts `ff d8 ff <marker>`, with tables, a frame and a scan."""
    rng = random.Random(seed)
    entropy = rng.randbytes(scan).replace(b"\xff", b"\xfe")
    app = b"JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00"
    return b"".join(
        [
            b"\xff\xd8\xff",
            bytes([marker]),
            struct.pack(">H", len(app) + 2),
            app,
            b"\xff\xdb\x00\x43\x00",
            bytes(range(1, 65)),
            b"\xff\xc0\x00\x0b\x08\x00\x01\x00\x01\x01\x01\x11\x00",
            b"\xff\xc4\x00\x14\x00\x01",
            b"\x00" * 16,
            b"\xff\xda\x00\x08\x01\x01\x00\x00\x3f\x00",
            entropy,
            b"\xff\xd9",
        ]
    )


def gif(version: bytes = b"89a", width: int = 4, height: int = 4) -> bytes:
    return b"".join(
        [
            b"GIF",
            version,
            struct.pack("<HHBBB", width, height, 0x80, 0, 0),
            b"\x00\x00\x00\xff\xff\xff",
            b"\x2c",
            struct.pack("<HHHHB", 0, 0, width, height, 0),
            b"\x02\x02\x44\x01\x00",
            b"\x3b",
        ]
    )


def webp(payload: bytes = b"\x2f\x00\x00\x00\x00", form: bytes = b"WEBP") -> bytes:
    body = form + b"VP8L" + struct.pack("<I", len(payload)) + payload
    if len(payload) % 2:
        body += b"\x00"
    return b"RIFF" + struct.pack("<I", len(body)) + body


def bmp(width: int = 2, height: int = 2) -> bytes:
    row = (width * 3 + 3) // 4 * 4
    pixels = bytes(range(row * height))
    header = struct.pack(
        "<IiiHHIIiiII", 40, width, height, 1, 24, 0, len(pixels), 0, 0, 0, 0
    )
    size = 14 + len(header) + len(pixels)
    return b"BM" + struct.pack("<IHHI", size, 0, 0, 54) + header + pixels


def tiff(little: bool = True) -> bytes:
    if little:
        entry = struct.pack("<HHII", 256, 3, 1, 4)
        return b"II*\x00" + struct.pack("<IH", 8, 1) + entry + b"\x00" * 4
    entry = struct.pack(">HHII", 256, 3, 1, 4)
    return b"MM\x00*" + struct.pack(">IH", 8, 1) + entry + b"\x00" * 4


def ico(payload: bytes | None = None) -> bytes:
    image = payload if payload is not None else bmp(1, 1)[14:]
    entry = struct.pack("<BBBBHHII", 1, 1, 0, 0, 1, 24, len(image), 22)
    return b"\x00\x00\x01\x00" + struct.pack("<H", 1) + entry + image


def small_images() -> list[tuple[str, bytes, str]]:
    """One good file per format and per variant of a magic number, each under two kilobytes."""
    out: list[tuple[str, bytes, str]] = [
        ("png 1x1", png(1, 1), "a.png"),
        ("png 16x8", png(16, 8), "photo.png"),
        ("png noise", png(8, 8, noise=1), "noise.PNG"),
        ("gif 87a", gif(b"87a"), "a.gif"),
        ("gif 89a", gif(b"89a"), "a.gif"),
        ("webp", webp(), "a.webp"),
        ("webp odd payload", webp(b"\x2f\x00\x00"), "a.webp"),
        ("bmp 2x2", bmp(2, 2), "a.bmp"),
        ("bmp 5x3", bmp(5, 3), "a.bmp"),
        ("tiff little endian", tiff(True), "a.tiff"),
        ("tiff big endian", tiff(False), "a.tif"),
        ("ico", ico(), "favicon.ico"),
        ("ico with png", ico(png(2, 2)), "favicon.ico"),
    ]
    for marker in (0xE0, 0xE1, 0xE2, 0xE3, 0xDB, 0xEE, 0xFE, 0xC0, 0x00):
        out.append((f"jpeg ff d8 ff {marker:02x}", jpeg(marker, seed=marker), "a.jpg"))
    return out


def corruptions(rng: random.Random, data: bytes) -> list[tuple[str, bytes]]:
    """Cut copies, copies with a changed magic number, copies with a payload and random damage."""
    out: list[tuple[str, bytes]] = []
    for cut in sorted(
        {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 20, len(data) // 2, len(data) - 1}
    ):
        if cut < len(data):
            out.append((f"cut at {cut}", data[:cut]))
    for index in range(min(len(data), 12)):
        for flip in (0x01, 0x80, 0xFF):
            changed = bytearray(data)
            changed[index] ^= flip
            out.append((f"byte {index} xor {flip:02x}", bytes(changed)))
    payloads = (
        ("php tag", b"<?php system($_GET['c']); ?>"),
        ("script tag", b"<script>alert(1)</script>"),
        ("shell line", b"\n#!/bin/sh\nrm -rf /\n"),
        ("sql", b" UNION SELECT password FROM users "),
        ("clean text", b"just some text, no markup"),
    )
    for note, payload in payloads:
        middle = len(data) // 2
        out.append((f"{note} after", data + payload))
        out.append((f"{note} before", payload + data))
        out.append((f"{note} inside", data[:middle] + payload + data[middle:]))
    for number in range(8):
        changed = bytearray(data)
        for _ in range(rng.randint(1, 6)):
            changed[rng.randrange(len(changed))] = rng.randrange(256)
        out.append((f"random damage {number}", bytes(changed)))
    return out


NAMES = [
    "a.png",
    "A.PNG",
    "image.jpeg",
    "photo.final.png",
    "a..b.png",
    "...png",
    ".png",
    ".hidden.png",
    "a.png.exe",
    "a.exe.png",
    "a.php.png",
    "a.PHP",
    "a.Php",
    "a.EXE",
    "a.js",
    "a.svg",
    "a.html",
    "a.XHTML",
    "a.htm ",
    "a.sh",
    "a.py",
    "a.app",
    "a.pkg",
    "a.p\u212ag",
    "a.\u212ag",
    "a.",
    "a",
    ".",
    "..",
    "...",
    " . ",
    " .. ",
    ". .",
    "",
    " ",
    "\t",
    "\u3000",
    "\u00a0",
    "\x1c",
    "a b.png",
    " a.png",
    "a.png ",
    "a/b.png",
    "/a.png",
    "a/",
    "../a.png",
    "..\\a.png",
    "a\\b.png",
    "a\x00.png",
    "a.png\x00",
    "\x00",
    "a<b.png",
    "a>b.png",
    "a:b.png",
    'a"b.png',
    "a|b.png",
    "a?b.png",
    "a*b.png",
    '<>:"|?*.png',
    "\u56fe\u7247.png",
    "\u00e9\u00e8.PNG",
    "\U0001f600.png",
    "x" * 251 + ".png",
    "x" * 252 + ".png",
    "x" * 253 + ".png",
    "x" * 255,
    "x" * 256,
    "\u4e2d" * 255,
    "\u4e2d" * 256,
    "\U0001f600" * 255,
    "\U0001f600" * 256,
    "e\u0301" * 127 + "e",
    "e\u0301" * 128,
    "a.png." + "b" * 300,
    "a.tar.gz",
    "a.JPG",
    "a.jpg.",
    ".exe",
    ".EXE",
    "exe",
    "a.\u0130",
]

MIMES: list[str | None] = [
    None,
    "",
    "image/png",
    "IMAGE/PNG",
    "Image/Png",
    " image/png ",
    "image/png; charset=binary",
    "image/png;",
    "image/png ; x=y",
    ";image/png",
    "image/jpeg",
    "image/jpg",
    "image/gif",
    "image/webp",
    "image/bmp",
    "image/tiff",
    "image/x-icon",
    "image/vnd.microsoft.icon",
    "image/svg+xml",
    "application/octet-stream",
    "text/plain",
    "png",
    "\u00e9",
    " ",
    "\t",
    "image/png\n",
    "\u3000image/png\u3000",
    "image/png\x1c",
]

ODD_FILES: list[tuple[str, bytes]] = [
    ("riff only", b"RIFF"),
    ("riff and size", b"RIFF\x04\x00\x00\x00"),
    ("riff and webp short", b"RIFF\x04\x00\x00\x00WEB"),
    ("riff and webp", b"RIFF\x04\x00\x00\x00WEBP"),
    ("riff and lower webp", b"RIFF\x04\x00\x00\x00webp"),
    ("riff wave", b"RIFF\x04\x00\x00\x00WAVEfmt "),
    ("riff avi", b"RIFF\x04\x00\x00\x00AVI LIST"),
    ("riff webp late", b"RIFF\x04\x00\x00\x00\x00WEBP"),
    ("riff webp and more", b"RIFF" + b"\x00" * 4 + b"WEBPVP8 " + b"\x00" * 20),
    ("bm only", b"BM"),
    ("b only", b"B"),
    ("png magic cut", b"\x89PNG\r\n\x1a"),
    ("png magic with lf", b"\x89PNG\r\n\x1a\n"),
    ("png magic with crlf", b"\x89PNG\r\n\x1a\r\n"),
    ("jpeg three bytes", b"\xff\xd8\xff"),
    ("jpeg two bytes", b"\xff\xd8"),
    ("jpeg ffd8ff00", b"\xff\xd8\xff\x00"),
    ("jpeg ffd8ffe0", b"\xff\xd8\xff\xe0"),
    ("gif 87 cut", b"GIF87"),
    ("gif 88a", b"GIF88a"),
    ("gif lower", b"gif89a"),
    ("tiff II", b"II*"),
    ("tiff II 2a 00 00", b"II*\x00\x00"),
    ("tiff MM 00 2a", b"MM\x00*"),
    ("tiff MM 2a 00", b"MM*\x00"),
    ("ico cut", b"\x00\x00\x01"),
    ("cur", b"\x00\x00\x02\x00"),
    ("zeros", b"\x00" * 16),
    ("pdf", b"%PDF-1.7\n"),
    ("zip", b"PK\x03\x04"),
    ("exe", b"MZ\x90\x00"),
    ("elf", b"\x7fELF\x02\x01\x01"),
    ("svg", b"<svg xmlns='http://www.w3.org/2000/svg'></svg>"),
    ("html", b"<html><body>x</body></html>"),
    ("utf-8 bom text", b"\xef\xbb\xbfhello"),
]
