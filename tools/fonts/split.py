#!/usr/bin/env python3
"""Noto Serif JP を、先に読む分（核）と、後から読む分（部品）に分ける。分け方の理由は issue #22・#38。

* 字形番号は、分ける前と同じままにする（`retain_gids`）。組版が返す字形番号が、どのファイルでも同じ字形を指す
* 核は、核の字の輪郭に加えて、全部の字の文字表・送り幅・縦書きの置き換え（GSUB）・約物の詰め（GPOS）を持つ。
  組版は核だけで全部の字の位置を決められるので、後から輪郭を足しても行は動かない
* 部品は、輪郭だけを持つ。1つの字形の輪郭は、どれか1つのファイルにだけある

使い方：.venv/bin/python split.py [出力先（既定：assets/fonts/noto-serif-jp/split）]

同じ入力と、`requirements.txt` の版の fonttools なら、出力は毎回同じバイト列になる。
"""

import hashlib
import io
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables.DefaultTable import DefaultTable

HERE = Path(__file__).resolve().parent
FONT = HERE.parents[1] / "assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf"
OUT = FONT.parent / "split"
# 核に無い字を、使われる回数の多い順に並べたもの。`corpus.py` が作る
FREQUENCY = HERE / "frequency.txt"

FAMILY = "Noto Serif JP"
# 部品の数。前の書体（#105 より前）にあった字は、前の16個にそのまま入れる。書体を全部入りに替えて増えた字だけを、後ろの部品に入れる
PREVIOUS_PARTS = 16
ADDED_PARTS = 25
# 異体字の指定（U+E0100 など）からしか届かない字形を入れる、いちばん後ろの部品の数
VARIANT_PARTS = 2
PARTS = PREVIOUS_PARTS + ADDED_PARTS + VARIANT_PARTS
# 前の書体にあった字。前の部品の字の並べ方を、今も同じにするために要る
PREVIOUS = HERE / "previous-chars.txt"
# 字形の持ち主の表（owner.bin）で、部品の番号の代わりに使う値
CORE = 255
NOBODY = 254

# 組版で働く置き換え。異体字を選ぶためのもの（aalt・jp78 など）は使わないので、その字形は持たない
FEATURES = ["ccmp", "locl", "rlig", "liga", "clig", "calt", "vert", "vrt2", "fwid"]
# 組版が読む表。核には、元のバイト列のまま入れる
LAYOUT_TABLES = [
    "cmap", "GSUB", "GPOS", "GDEF", "BASE", "hmtx", "vmtx", "VORG", "hhea", "vhea", "maxp",
]  # fmt: skip


# ---------------------------------------------------------------- 核の字


def jis_x0208(ku_from: int, ku_to: int) -> set[int]:
    """JIS X 0208 の区 `ku_from`〜`ku_to` の文字。"""
    chars = set()
    for ku in range(ku_from, ku_to + 1):
        for ten in range(1, 95):
            try:
                chars.add(ord(bytes([0xA0 + ku, 0xA0 + ten]).decode("euc_jp")))
            except UnicodeDecodeError:
                pass
    return chars


def core_characters() -> set[int]:
    chars = jis_x0208(1, 13)  # かな・記号・英数
    chars |= jis_x0208(16, 47)  # 第1水準の漢字
    chars |= set(range(0x20, 0x7F))
    chars |= set(range(0xFF01, 0xFF5F))  # 全角の英数と記号
    chars |= set(range(0xFF61, 0xFFA0))  # 半角のカナ
    chars |= set(range(0x3000, 0x3100))  # CJK の記号、ひらがな、カタカナ
    chars |= {0x2014, 0x2015, 0x2025, 0x2026, 0x00A0, 0x00B7, 0xFE19}
    # 本文の字としては打たれないが、組版が使う字。傍点と、相手のいない濁点などに添える丸
    chars |= {ord("﹅"), ord("◌")}
    return chars


# ---------------------------------------------------------------- 分け方


def load() -> TTFont:
    # 保存の時刻を入れず、外枠の寸法も計算し直さない
    return TTFont(FONT, recalcTimestamp=False, recalcBBoxes=False)


def glyph_ids(font: TTFont) -> dict[str, int]:
    return {name: i for i, name in enumerate(font.getGlyphOrder())}


def options(**changes) -> subset.Options:
    result = subset.Options()
    result.layout_features = FEATURES
    result.retain_gids = True
    result.recalc_timestamp = False
    result.notdef_outline = True
    result.name_IDs = ["*"]
    result.name_languages = ["*"]
    # 輪郭のヒントを残す。落とすと、gpui の描画が元と1画素ずつ変わる
    result.hinting = True
    # 輪郭の共通部分を、ファイルごとに持つより、展開して圧縮したほうが小さい
    result.desubroutinize = True
    for name, value in changes.items():
        setattr(result, name, value)
    return result


def reachable(chars: set[int]) -> set[int]:
    """文字から、組版の置き換えをたどって届く字形番号。縦書きの字形と、「——」のつながった字形を含む。"""
    font = load()
    subsetter = subset.Subsetter(options())
    subsetter.populate(unicodes=sorted(chars))
    subsetter._prune_pre_subset(font)
    subsetter._closure_glyphs(font)
    ids = glyph_ids(font)
    return {ids[name] for name in subsetter.glyphs_retained}


def variant_glyphs(font: TTFont) -> list[int]:
    """異体字の指定（cmap の形式14）が選ぶ字形番号。もとの字の番号の順。"""
    ids = glyph_ids(font)
    [table] = [table for table in font["cmap"].tables if table.format == 14]
    pairs = [(char, selector, name) for selector, chars in table.uvsDict.items() for char, name in chars]
    # 名前が None のものは、もとの字と同じ字形
    return list(dict.fromkeys(ids[name] for _, _, name in sorted(p for p in pairs if p[2])))


def outline_sizes() -> dict[int, int]:
    """文字ごとの、輪郭のバイト数。"""
    font = load()
    cff = font["CFF "].cff
    cff.desubroutinize()
    outlines = cff.topDictIndex[0].CharStrings
    sizes = {}
    for char, name in font.getBestCmap().items():
        outlines[name].compile()
        sizes[char] = len(outlines[name].bytecode)
    return sizes


def divide(chars: list[int], count: int) -> list[set[int]]:
    """並び順のまま、輪郭の量がほぼ同じになるよう `count` 個に分ける。"""
    sizes = outline_sizes()
    total = sum(sizes[char] for char in chars)
    result: list[set[int]] = [set()]
    done = 0
    for char in chars:
        if len(result) < count and done >= total * len(result) / count:
            result.append(set())
        result[-1].add(char)
        done += sizes[char]
    return result


def arrange(chars: set[int], frequent: str) -> list[int]:
    """後から読む字の並べ方。一緒に要る字を、なるべく同じ部品に集める。

    使われる回数の多い字、残りの第2水準の漢字、それ以外の順。第2水準を先にしないと、作品の中で
    数回だけ出る字が、めったに使わない字に混ざって全部の部品に散る（#38）。
    """
    rank = {ord(char): i for i, char in enumerate(frequent)}
    level2 = jis_x0208(48, 84)
    return sorted(chars, key=lambda c: (rank.get(c, len(rank)), c not in level2, c))


def previous_characters() -> set[int]:
    """前の書体にあった字。1行に1つの字か、字の範囲を16進数で書く。"""
    chars = set()
    for line in PREVIOUS.read_text().split():
        first, _, last = line.partition("-")
        chars |= set(range(int(first, 16), int(last or first, 16) + 1))
    return chars


def divide_parts(have: set[int], frequent: str) -> list[set[int]]:
    """核に無い字の、部品ごとの分け方。

    前の書体にあった字は、前と同じ並べ方で前の部品に入れる。増えた字は、字の番号の順に後ろの部品に入れる。
    """
    before = have & previous_characters()
    rest = arrange(before - core_characters(), frequent)
    return [*divide(rest, PREVIOUS_PARTS), *divide(sorted(have - before), ADDED_PARTS)]


def owners() -> list[int]:
    """字形番号ごとの持ち主。部品の番号か、CORE か、組版で出てこない字形なら NOBODY。"""
    font = load()
    have = set(font.getBestCmap())
    before = have & previous_characters()
    core = core_characters() & have
    parts = divide_parts(have - core, FREQUENCY.read_text(encoding="utf-8").strip())
    groups = [(CORE, core), *enumerate(parts)]
    result = [NOBODY] * len(font.getGlyphOrder())
    for owner, chars in groups:
        for glyph in reachable(chars):
            if result[glyph] == NOBODY:
                result[glyph] = owner
    # 別々の部品の字が並んだときだけ現れる字形（「#」と囲みキーキャップなど）は、最後の部品に入れる。
    # 前の書体にあった字の分は、前と同じ部品に入れる
    for last, chars in [(PREVIOUS_PARTS - 1, before), (PREVIOUS_PARTS + ADDED_PARTS - 1, have)]:
        for glyph in reachable(chars):
            if result[glyph] == NOBODY:
                result[glyph] = last
    variants = [glyph for glyph in variant_glyphs(font) if result[glyph] == NOBODY]
    for i, glyph in enumerate(variants):
        result[glyph] = PREVIOUS_PARTS + ADDED_PARTS + i * VARIANT_PARTS // len(variants)
    return result


# ---------------------------------------------------------------- ファイル


def save(font: TTFont, glyphs: set[int]) -> bytes:
    """`glyphs` の輪郭だけを残して書き出す。

    持っていない字形は、長さ0にする。1バイトでも置くと、字形の位置の表が圧縮で縮まない。
    """
    outlines = font["CFF "].cff.topDictIndex[0].CharStrings
    for glyph, name in enumerate(font.getGlyphOrder()):
        if glyph not in glyphs:
            outlines[name].program = None
            outlines[name].bytecode = b""
    buffer = io.BytesIO()
    font.save(buffer)
    return buffer.getvalue()


def build_core(glyphs: set[int]) -> bytes:
    full, font = load(), load()
    last = len(full.getGlyphOrder()) - 1  # 字形の数を、元と同じにする
    subsetter = subset.Subsetter(options(layout_closure=False))
    subsetter.populate(gids=sorted(glyphs | {last}))
    subsetter.subset(font)
    for tag in LAYOUT_TABLES:
        table = DefaultTable(tag)
        table.data = full.reader[tag]
        font[tag] = table
    return save(font, glyphs)


def build_part(number: int, glyphs: set[int]) -> bytes:
    font = load()
    # gpui は、「m」の字形が無い書体を受け付けない
    m = font.getBestCmap()[ord("m")]
    glyphs = glyphs | {0, glyph_ids(font)[m]}
    drop = ["GSUB", "GPOS", "GDEF", "BASE", "VORG", "vmtx", "vhea"]
    subsetter = subset.Subsetter(options(layout_closure=False, drop_tables=drop))
    subsetter.populate(gids=sorted(glyphs))
    subsetter.subset(font)
    # ほかの字は文字表から外す。文字から選ばれることがなくなり、字形番号でだけ使われる
    font["cmap"].tables = [table for table in font["cmap"].tables if table.format == 4]
    for table in font["cmap"].tables:
        table.cmap = {ord("m"): m}
    # gpui は書体名で書体を区別する
    names = {1: f"{FAMILY} Part {number:02}", 2: "Regular", 6: f"NotoSerifJPPart{number:02}-Regular"}
    font["name"].names = []
    for name_id, value in names.items():
        font["name"].setName(value, name_id, 3, 1, 0x409)
    return save(font, glyphs)


def build() -> dict[str, bytes]:
    """出力するファイルの、名前と中身。

    フォントの名前には中身の SHA-256 を入れる。中身が変われば名前も変わるので、ブラウザにいつまでも残せる。
    """
    owner = owners()

    def owned(by: int) -> set[int]:
        return {glyph for glyph, who in enumerate(owner) if who == by}

    fonts = [("core", build_core(owned(CORE)))]
    fonts += [(f"part-{i:02}", build_part(i, owned(i))) for i in range(PARTS)]
    files = {f"{name}-{hashlib.sha256(data).hexdigest()}.otf": data for name, data in fonts}
    names = "".join(f"{name}\n" for name in files)
    return {**files, "files.txt": names.encode(), "owner.bin": bytes(owner)}


def main() -> None:
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else OUT
    files = build()
    out.mkdir(parents=True, exist_ok=True)
    for old in out.glob("*.otf"):
        old.unlink()
    for name, data in files.items():
        (out / name).write_bytes(data)
        print(f"{len(data):>9}  {name}")


if __name__ == "__main__":
    main()
