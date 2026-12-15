#!/usr/bin/env python3
"""青空文庫の著作権の切れた作品を取ってきて、本文だけの文字列にし、核に無い字の並べ方を決める。

文章（`corpus/`）はリポジトリに入れない。字の並び（`frequency.txt`）だけを入れ、`split.py` が使う。
何度動かしても、青空文庫の側が変わらない限り同じ結果になる。

使い方：.venv/bin/python corpus.py
"""

import hashlib
import io
import re
import urllib.request
import zipfile
from collections import Counter
from collections.abc import Iterable
from pathlib import Path

import split

# 名前、著者、青空文庫の図書カード番号、zip の場所
WORKS = [
    ("kokoro", "夏目漱石『こころ』", 773, "cards/000148/files/773_ruby_5968.zip"),
    ("wagahai", "夏目漱石『吾輩は猫である』", 789, "cards/000148/files/789_ruby_5639.zip"),
    ("ginga", "宮沢賢治『銀河鉄道の夜』", 456, "cards/000081/files/456_ruby_145.zip"),
    ("ningen", "太宰治『人間失格』", 301, "cards/000035/files/301_ruby_5915.zip"),
    ("rasho", "芥川龍之介『羅生門』", 127, "cards/000879/files/127_ruby_150.zip"),
]
BASE = "https://www.aozora.gr.jp/"


def fetch(path: str) -> bytes:
    with urllib.request.urlopen(BASE + path, timeout=60) as response:
        return response.read()


def clean(raw: str) -> str:
    """ルビと注記を外し、本文だけにする。"""
    raw = raw.replace("\r", "")
    # 冒頭の記号の説明（-------- で囲まれた所）を落とす
    parts = re.split(r"-{20,}\n", raw)
    if len(parts) >= 3:
        raw = parts[0].split("\n", 2)[-1] + parts[2]  # 題名と著者の行は捨てる
    # 末尾の底本の説明
    raw = re.split(r"\n底本：", raw)[0]
    # 外字：※［＃「…」、U+4FE1、ページ-行］ は文字そのものにする。符号が無ければ捨てる
    raw = re.sub(
        r"※［＃[^］]*?U\+([0-9A-Fa-f]{4,5})[^］]*］", lambda m: chr(int(m.group(1), 16)), raw
    )
    raw = re.sub(r"※［＃[^］]*］", "", raw)
    raw = re.sub(r"［＃[^］]*］", "", raw)  # 注記
    raw = re.sub(r"《[^》]*》", "", raw)  # ルビ
    raw = raw.replace("｜", "")
    return raw.strip() + "\n"


def frequent(texts: Iterable[str]) -> str:
    """核に無い字を、使われる回数の多い順に並べる。"""
    counts = Counter(char for text in texts for char in text)
    rest = set(split.load().getBestCmap()) - split.core_characters()
    return "".join(sorted((c for c in counts if ord(c) in rest), key=lambda c: (-counts[c], c)))


def main() -> None:
    out = split.HERE / "corpus"
    (out / "zip").mkdir(parents=True, exist_ok=True)
    texts = {}
    for name, title, card, path in WORKS:
        cache = out / "zip" / Path(path).name
        if not cache.exists():
            cache.write_bytes(fetch(path))
        data = cache.read_bytes()
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            members = [m for m in archive.namelist() if m.endswith(".txt")]
            assert len(members) == 1, members
            raw = archive.read(members[0]).decode("shift_jis_2004", errors="replace")
        text = clean(raw)
        (out / f"{name}.txt").write_text(text, encoding="utf-8")
        texts[name] = text
        digest = hashlib.sha256(data).hexdigest()[:12]
        print(f"{name}\t{title}\t図書カード {card}\t{len(text):>7}字\tzip {digest}")

    chars = frequent(texts.values())
    split.FREQUENCY.write_text(chars + "\n", encoding="utf-8")
    print(f"核に無い字 {len(chars)} 種類を {split.FREQUENCY.name} に書いた")


if __name__ == "__main__":
    main()
