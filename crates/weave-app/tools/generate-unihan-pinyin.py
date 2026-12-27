#!/usr/bin/env python3
"""Build the offline pinyin lookup from the pinned Unicode Unihan.zip."""

import argparse
import hashlib
import re
import struct
import unicodedata
from collections import defaultdict
from pathlib import Path
from zipfile import ZipFile


SOURCE_SHA256 = "b8f000df69de7828d21326a2ffea462b04bc7560022989f7cc704f10521ef3e0"
READINGS_FILE = "Unihan_Readings.txt"
LOCATION_FIELDS = {"kHanyuPinyin", "kTGHZ2013", "kXHC1983"}
READING_FIELDS = LOCATION_FIELDS | {"kMandarin", "kHanyuPinlu"}
PAGE_SIZE = 256
REMOVED_MARKS = str.maketrans("", "", "\u0300\u0301\u0302\u0304\u030c")
OUTPUT = Path(__file__).resolve().parents[1] / "data" / "unihan-pinyin-16.0.0.bin"


def read_pronunciations(archive: Path) -> dict[int, set[str]]:
    if hashlib.sha256(archive.read_bytes()).hexdigest() != SOURCE_SHA256:
        raise ValueError("Unihan.zip SHA-256 differs from the pinned Unicode 16.0.0 archive")
    with ZipFile(archive) as source:
        lines = source.read(READINGS_FILE).decode("utf-8").splitlines()

    pronunciations = defaultdict(set)
    for line in lines:
        if not line.startswith("U+"):
            continue
        codepoint, field, value = line.split("\t")
        if field not in READING_FIELDS:
            continue
        for word in value.split():
            if field in LOCATION_FIELDS:
                word = word.split(":", 1)[1]
            elif field == "kHanyuPinlu":
                word = word.split("(", 1)[0]
            for syllable in word.split(","):
                plain = unicodedata.normalize("NFD", syllable).replace("u\u0308", "v")
                plain = plain.translate(REMOVED_MARKS)
                if not re.fullmatch("[a-z]+", plain):
                    raise ValueError(f"Unsupported syllable {syllable!r} in {codepoint} {field}")
                pronunciations[int(codepoint[2:], 16)].add(plain)
    return pronunciations


def encode(pronunciations: dict[int, set[str]]) -> bytes:
    pages = {}
    offsets = {}
    pool = bytearray(b"\0")
    for codepoint, syllables in sorted(pronunciations.items()):
        record = " ".join(sorted(syllables)).encode("ascii")
        if record not in offsets:
            offsets[record] = len(pool)
            pool.extend(bytes([len(record)]) + record)
        page_number, slot = divmod(codepoint, PAGE_SIZE)
        if page_number not in pages:
            pages[page_number] = [0] * PAGE_SIZE
        pages[page_number][slot] = offsets[record]

    page_index = [0] * (max(pages) + 1)
    data = bytearray()
    for page_id, (page_number, page) in enumerate(pages.items(), start=1):
        page_index[page_number] = page_id
        data.extend(struct.pack(f"<{PAGE_SIZE}H", *page))
    header = struct.pack("<HH", len(page_index), len(pages))
    index = struct.pack(f"<{len(page_index)}H", *page_index)
    return header + index + data + pool


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path, help="Unicode 16.0.0 Unihan.zip")
    parser.add_argument("--output", type=Path, default=OUTPUT)
    args = parser.parse_args()

    pronunciations = read_pronunciations(args.archive)
    encoded = encode(pronunciations)
    args.output.write_bytes(encoded)
    print(f"{len(pronunciations)} code points, {len(encoded)} bytes")
    print(f"SHA-256 {hashlib.sha256(encoded).hexdigest()}  {args.output}")


if __name__ == "__main__":
    main()
