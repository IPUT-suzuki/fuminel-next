"""5つの見た目の画面の文言と題名に使う書体を作り、assets/fonts/looks/ に置く。

使い方：python looks.py
元は Google Fonts のリポジトリ（google/fonts）の、commit を固定したファイル。SHA-256 を確かめてから使う。
- 文言用（ui）：画面の crate のソースから集めた字だけを抜いた分。画面を出す前に、選んだ見た目の分だけ読む
- 題名用（title）：かな・記号・英数・JIS 第1・第2水準の漢字。画面が出たあとに、選んだ見た目の分だけ読む
- 数字用（mono）：機材の数字だけ。IBM Plex Mono
IBM Plex は「Plex」を予約した名前に持つので、作り直した版は別の名前（Fuminel …）にする（OFL）。
名前に中身の SHA-256 を入れる（本文の部品と同じ）。files.txt の各行は「見た目の名前 役割 ファイル名」。
"""

import hashlib
import io
import urllib.request
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "assets/fonts/looks"
CRATES = ["ui", "editor-view", "web"]
# 画面に出す文言を持つ、ほかの crate のファイル（目次の行の名前）
EXTRA = ["crates/app/src/toc.rs"]
COMMIT = "214da10a99e5a6d390cb7465c4bd217f4d3f41ce"
BASE = f"https://raw.githubusercontent.com/google/fonts/{COMMIT}/ofl"

# 見た目の名前、元のファイル、SHA-256、太さ（書体の中に1つだけ持つ）、作り直した書体の名前
SOURCES = {
    "machine": ("ibmplexsansjp/IBMPlexSansJP-SemiBold.ttf", "5985c29d2d5d444072915cf5874dc80e0a3f5fadbf14a9e3013a03a8fe6d7ff5", 600, "Fuminel Machine"),
    "morph": ("zenkakugothicnew/ZenKakuGothicNew-Black.ttf", "795819a979184981842994d8f4eb9e14ce443d687bd5e731d6ca67ded8f92261", 900, "Fuminel Morph"),
    # 可変書体。太さを700に決めて取り出す
    "cursor": ("murecho/Murecho[wght].ttf", "3a273c2f11e0164f829bc15c0689e587fe34d1493ff167d5afff8fe71a29e667", 700, "Fuminel Cursor"),
    "dot": ("dotgothic16/DotGothic16-Regular.ttf", "3ad9af88726d42b40f7f365f0dcac785af73cf20ea6f1d5b44e57cc21150b8f1", 400, "Fuminel Dot"),
}
MONO = ("ibmplexmono/IBMPlexMono-SemiBold.ttf", "d3c38e55c78f5b0f28009fddba4834ec503278936a5986032424c9bd2d23aa46", 600, "Fuminel Machine Mono")
LICENSES = {
    "ibmplexsansjp/OFL.txt": "7e6b2818edbd8f6a01ae80641cc8f16a51080d08fb4e532be3a0b6f74adb07da",
    "zenkakugothicnew/OFL.txt": "0fac78a235c98d640cb06332eb5362c211d86fa03c011df438c35005d22ad2c7",
    "murecho/OFL.txt": "7d9f69e9be971aaa0caf64555545b3d34d23204d53ee88085790866ee21c75f9",
    "dotgothic16/OFL.txt": "b6630c61ea078cacd7fabe37d14ffe557a0b45b06683374a9aa9e24262993e33",
}


def fetch(path: str, digest: str) -> bytes:
    data = urllib.request.urlopen(f"{BASE}/{path.replace('[', '%5B').replace(']', '%5D')}").read()
    assert hashlib.sha256(data).hexdigest() == digest, f"{path} の中身が、確かめたものと違う"
    return data


def ui_characters() -> set[str]:
    """文言の字。`ui.py` と同じ集め方。"""
    found = {chr(code) for code in range(0x20, 0x7F)}
    found |= {chr(code) for code in [*range(0x3001, 0x3016), *range(0x3041, 0x3097), *range(0x30A1, 0x30FD)]}
    for crate in CRATES:
        for path in sorted((ROOT / "crates" / crate / "src").rglob("*.rs")):
            for line in path.read_text().split("#[cfg(test)]\nmod ")[0].splitlines():
                found |= {char for char in line.split("//")[0] if ord(char) > 0x7F}
    for name in EXTRA:
        for line in (ROOT / name).read_text().split("#[cfg(test)]\nmod ")[0].splitlines():
            found |= {char for char in line.split("//")[0] if ord(char) > 0x7F}
    return found


def title_characters() -> set[str]:
    """題名の字。ASCII、全角の英数、かな、記号、JIS X 0208（第1・第2水準の漢字を含む）。"""
    found = {chr(code) for code in range(0x20, 0x7F)}
    found |= {chr(code) for code in range(0xFF01, 0xFF5F)}
    for row in range(0xA1, 0xF5):
        for cell in range(0xA1, 0xFF):
            try:
                found.add(bytes([row, cell]).decode("euc_jp"))
            except UnicodeDecodeError:
                pass
    return found


def build(data: bytes, weight: int, family: str, text: str, variable: bool, features: list[str]) -> bytes:
    font = TTFont(io.BytesIO(data), recalcTimestamp=False)
    if variable:
        font = instancer.instantiateVariableFont(font, {"wght": weight}, inplace=False)
    options = subset.Options(layout_features=features, name_IDs=["*"], hinting=False, notdef_outline=True)
    subsetter = subset.Subsetter(options)
    subsetter.populate(text=text)
    subsetter.subset(font)
    names = {1: family, 2: "Regular", 4: family, 6: family.replace(" ", ""), 16: None, 17: None}
    for name in list(font["name"].names):
        if name.nameID in names or name.nameID in (3, 5):
            font["name"].removeNames(nameID=name.nameID)
    for name_id, value in names.items():
        if value:
            font["name"].setName(value, name_id, 3, 1, 0x409)
    font["name"].setName(f"{family} {weight}", 3, 3, 1, 0x409)
    font["OS/2"].usWeightClass = weight
    if "STAT" in font:
        del font["STAT"]
    out = io.BytesIO()
    font.save(out)
    return out.getvalue()


def write(kind: str, role: str, data: bytes, lines: list[str]) -> None:
    digest = hashlib.sha256(data).hexdigest()
    name = f"{kind}-{role}-{digest}.ttf"
    (OUT / name).write_bytes(data)
    lines.append(f"{kind} {role} {name}")
    print(name, len(data))


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    for old in OUT.glob("*.ttf"):
        old.unlink()
    lines: list[str] = []
    ui, title = "".join(sorted(ui_characters())), "".join(sorted(title_characters()))
    for kind, (path, digest, weight, family) in SOURCES.items():
        source = fetch(path, digest)
        variable = "[" in path
        write(kind, "ui", build(source, weight, f"{family} UI", ui, variable, ["kern", "palt"]), lines)
        write(kind, "title", build(source, weight, f"{family} Title", title + ui, variable, ["kern", "palt", "vert", "vrt2"]), lines)
    path, digest, weight, family = MONO
    digits = "".join(chr(code) for code in range(0x20, 0x7F))
    write("machine", "mono", build(fetch(path, digest), weight, family, digits, False, ["kern"]), lines)
    (OUT / "files.txt").write_text("\n".join(lines) + "\n")
    licenses = OUT / "licenses"
    licenses.mkdir(exist_ok=True)
    for path, digest in LICENSES.items():
        (licenses / f"{path.split('/')[0]}-OFL.txt").write_bytes(fetch(path, digest))
