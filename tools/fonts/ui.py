"""画面の文言に使う字だけを Noto Sans JP から抜き、assets/fonts/noto-sans-jp-ui/ に置く。

使い方：python ui.py
字は画面の crate のソースから集める。足りない字があると crates/ui/tests/font.rs が失敗する。
"""

import hashlib
import io
import urllib.request
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "assets/fonts/noto-sans-jp-ui"
CRATES = ["ui", "editor-view", "web"]
# 画面に出す文言を持つ、ほかの crate のファイル（目次の行の名前）
EXTRA = ["crates/app/src/toc.rs"]
SOURCE = "https://github.com/notofonts/noto-cjk/raw/Sans2.004/Sans/SubsetOTF/JP/NotoSansJP-{}.otf"
FAMILY = "Noto Sans JP UI"
WEIGHTS = {
    "Regular": "dff723ba59d57d136764a04b9b2d03205544f7cd785a711442d6d2d085ac5073",
    "Bold": "1b0edfb500b73a4fa8a4fcaae1bbbd403994e08e73e3e0da37e70d3853f42c5f",
}


def characters() -> set[str]:
    """文言の字。ソースからコメントと、ファイルの終わりに置く試験を除いて、ASCII でない字を集める。"""
    found = {chr(code) for code in range(0x20, 0x7F)}
    # かなと約物は、文言を直すたびに作り直さなくて済むよう、全部入れる
    found |= {chr(code) for code in [*range(0x3001, 0x3016), *range(0x3041, 0x3097), *range(0x30A1, 0x30FD)]}
    for crate in CRATES:
        for path in sorted((ROOT / "crates" / crate / "src").rglob("*.rs")):
            for line in path.read_text().split("#[cfg(test)]\nmod ")[0].splitlines():
                found |= {char for char in line.split("//")[0] if ord(char) > 0x7F}
    for name in EXTRA:
        for line in (ROOT / name).read_text().split("#[cfg(test)]\nmod ")[0].splitlines():
            found |= {char for char in line.split("//")[0] if ord(char) > 0x7F}
    return found


def build(weight: str, digest: str) -> None:
    data = urllib.request.urlopen(SOURCE.format(weight)).read()
    assert hashlib.sha256(data).hexdigest() == digest, f"{weight} の中身が、確かめたものと違う"
    font = TTFont(io.BytesIO(data), recalcTimestamp=False)
    options = subset.Options(layout_features=["kern", "palt"], name_IDs=["*"], hinting=False)
    subsetter = subset.Subsetter(options)
    subsetter.populate(text="".join(sorted(characters())))
    subsetter.subset(font)
    names = {1: FAMILY, 2: weight, 4: f"{FAMILY} {weight}", 6: f"NotoSansJPUI-{weight}", 16: None, 17: None}
    for name in list(font["name"].names):
        if name.nameID in names:
            font["name"].removeNames(nameID=name.nameID)
    for name_id, value in names.items():
        if value:
            font["name"].setName(value, name_id, 3, 1, 0x409)
    path = OUT / f"NotoSansJPUI-{weight}.otf"
    font.save(path)
    print(path.name, path.stat().st_size)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    for weight, digest in WEIGHTS.items():
        build(weight, digest)
