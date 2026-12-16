#!/usr/bin/env python3
"""公式の全部入りの Noto Serif CJK JP から、`assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf` を作る（issue #105）。

* 取るのは、notofonts/noto-cjk の `Serif2.003`。SHA-256 を確かめる。24MB あり、リポジトリには入れない
* ハングルは除く。約1万1千字の表と輪郭の分だけ、核が大きくなるため。日本語の文章に混ざる互換字母（U+3131〜318E）は、
  今まで持っていたので残す
* 組版で使う置き換え（`split.FEATURES`）と字の詰め（GPOS）は残す。異体字を選ぶための置き換え（`aalt`・`jp78` など）は、
  split.py が使わないので入れない
* 中国と韓国の字形に替える決まり（`locl` の ZHS・ZHT・ZHH・KOR）は除く。言語を指定しない文章で、日本の字形のままにするため
* 書体名は `Noto Serif JP`。異体字の指定（cmap の形式14）は残す

使い方：.venv/bin/python source.py [公式のファイル（既定：.cache/ に取る）]

同じ入力と、`requirements.txt` の版の fonttools なら、出力は毎回同じバイト列になる。
"""

import hashlib
import io
import sys
import urllib.request
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

import split

HERE = Path(__file__).resolve().parent
OUT = HERE.parents[1] / "assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf"
CACHE = HERE / ".cache" / "NotoSerifCJKjp-Regular.otf"

URL = "https://github.com/notofonts/noto-cjk/raw/Serif2.003/Serif/OTF/Japanese/NotoSerifCJKjp-Regular.otf"
SHA256 = "d9854c7a8ef170b5a7932558856fd64eb8de0b007cd823fed6f9f514ad2803d3"

# ハングルの範囲。ハングル字母、互換字母、字母拡張A、音節とその拡張B
HANGUL = [(0x1100, 0x11FF), (0x3130, 0x318F), (0xA960, 0xA97F), (0xAC00, 0xD7FF)]
# このうち残す字。#105 より前の書体が持っていた互換字母（U+3164 の埋め字は無かった）
KEPT = set(range(0x3131, 0x318F)) - {0x3164}

# 日本語の文章で使う文字体系と、その中の言語。ほかの言語の組み合わせは除く
SCRIPTS = ["DFLT", "cyrl", "grek", "hani", "kana", "latn"]
LANGUAGE = "JAN "

# 字の詰め（GPOS）の機能
POSITIONING = ["halt", "kern", "mark", "palt", "vert", "vhal", "vkrn", "vpal"]


def fetch() -> bytes:
    if CACHE.exists():
        data = CACHE.read_bytes()
    else:
        with urllib.request.urlopen(URL, timeout=120) as response:
            data = response.read()
    if hashlib.sha256(data).hexdigest() != SHA256:
        sys.exit(f"公式のファイルの SHA-256 が違う（{CACHE} を消して取り直す）")
    CACHE.parent.mkdir(exist_ok=True)
    CACHE.write_bytes(data)
    return data


def is_hangul(char: int) -> bool:
    return char not in KEPT and any(low <= char <= high for low, high in HANGUL)


def only_japanese(font: TTFont) -> None:
    """文字体系ごとの言語を、日本語だけにする。"""
    for tag in ("GSUB", "GPOS"):
        scripts = font[tag].table.ScriptList
        scripts.ScriptRecord = [r for r in scripts.ScriptRecord if r.ScriptTag in SCRIPTS]
        scripts.ScriptCount = len(scripts.ScriptRecord)
        for record in scripts.ScriptRecord:
            script = record.Script
            script.LangSysRecord = [r for r in script.LangSysRecord if r.LangSysTag == LANGUAGE]
            script.LangSysCount = len(script.LangSysRecord)


def rename(font: TTFont) -> None:
    """書体名を `Noto Serif JP` にする。gpui は書体名で書体を区別する。"""
    old = {"Noto Serif CJK JP": "Noto Serif JP", "NotoSerifCJKjp": "NotoSerifJP"}
    for name in font["name"].names:
        text = str(name)
        for before, after in old.items():
            text = text.replace(before, after)
        name.string = text
    top = font["CFF "].cff.topDictIndex[0]
    for attr in ("FullName", "FamilyName"):
        setattr(top, attr, getattr(top, attr).replace("Noto Serif CJK JP", "Noto Serif JP"))
    cff = font["CFF "].cff
    cff.fontNames = [name.replace("NotoSerifCJKjp", "NotoSerifJP") for name in cff.fontNames]


def build(official: bytes) -> bytes:
    font = TTFont(io.BytesIO(official), recalcTimestamp=False, recalcBBoxes=False)
    only_japanese(font)
    keep = sorted(char for char in font.getBestCmap() if not is_hangul(char))

    options = subset.Options()
    options.layout_features = [*split.FEATURES, *POSITIONING]
    options.layout_scripts = SCRIPTS
    options.recalc_timestamp = False
    options.notdef_outline = True
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.hinting = True
    options.glyph_names = False
    options.drop_tables += ["DSIG"]
    # 異体字の指定（cmap の形式14）を残す
    options.legacy_cmap = True
    options.retain_all_variation_sequences = True
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=keep)
    subsetter.subset(font)
    rename(font)
    buffer = io.BytesIO()
    font.save(buffer)
    return buffer.getvalue()


def main() -> None:
    official = Path(sys.argv[1]).read_bytes() if len(sys.argv) > 1 else fetch()
    if hashlib.sha256(official).hexdigest() != SHA256:
        sys.exit("公式のファイルの SHA-256 が違う")
    data = build(official)
    OUT.write_bytes(data)
    print(f"{len(data):>9}  {OUT.name}")


if __name__ == "__main__":
    main()
