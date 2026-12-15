"""分けたフォントが、分ける前と同じ字形・幅・詰めを持つかを確かめる。

    .venv/bin/python -m unittest -v test_split

`out/default/` に分けたフォントが無ければ、既定の分け方で作る（1分ほどかかる）。
組版の結果（字形番号・位置・行）の比較は Rust 側：`spikes/font-split/tests/layout_compare.rs`。
"""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont

import fontsplit as fs

HERE = Path(__file__).resolve().parent
OUT = HERE / "out/default"

full: TTFont
core: TTFont
parts: list[TTFont]
manifest: dict
owners: list[int]  # 字形番号 → 持ち主（-1 核、-2 無し、0 以上は部品）


def setUpModule() -> None:
    global full, core, parts, manifest, owners
    if not (OUT / "manifest.json").exists():
        plan = fs.make_plan(fs.DEFAULT_FONT, "jis1", 8, "code", "bytes", HERE / "corpus", [])
        fs.write(fs.build(fs.DEFAULT_FONT, plan), OUT)
    full = TTFont(fs.DEFAULT_FONT)
    manifest = json.loads((OUT / "manifest.json").read_text(encoding="utf-8"))
    core = TTFont(OUT / manifest["core"]["file"])
    parts = [TTFont(OUT / p["file"]) for p in manifest["parts"]]
    owners = manifest["owner"]


def outline(font: TTFont, gid: int) -> list:
    order = font.getGlyphOrder()
    if gid >= len(order):  # 部品は、最後の持ち字形より後ろの字形番号を持たない
        return []
    gs = font.getGlyphSet()
    pen = DecomposingRecordingPen(gs)
    gs[order[gid]].draw(pen)
    return pen.value


def raw(font: TTFont, tag: str) -> bytes:
    return font.reader[tag]


class Outlines(unittest.TestCase):
    def test_every_owned_glyph_has_the_same_outline_as_the_original(self):
        """持ち主のファイルの字形が、元のフォントの同じ字形番号と、輪郭の点まで同じ。"""
        order = full.getGlyphOrder()
        files = {-1: core, **dict(enumerate(parts))}
        checked, bad = 0, []
        for gid, owner in enumerate(owners):
            if owner == -2:
                continue
            checked += 1
            if outline(files[owner], gid) != outline(full, gid):
                bad.append((gid, order[gid], owner))
        self.assertGreater(checked, 17000)
        self.assertEqual(bad[:10], [])

    def test_each_outline_is_in_exactly_one_file(self):
        """輪郭が入っているのは持ち主だけ（核の最後の字形と、m は例外）。重なりが無い。"""
        order = full.getGlyphOrder()
        m_gid = order.index(full.getBestCmap()[ord("m")])
        files = [core, *parts]
        for gid, owner in enumerate(owners):
            if owner == -2:
                continue
            has = [i - 1 for i, f in enumerate(files) if outline(f, gid)]
            allowed = {owner}
            if gid == m_gid:
                allowed |= set(range(-1, len(parts)))  # gpui が書体を受け入れるのに要る
            if gid == len(order) - 1:
                allowed.add(-1)  # 字形数を元と合わせる詰め物
            self.assertTrue(set(has) <= allowed, f"gid {gid}: owner {owner}, in {has}")
            if outline(full, gid):  # 空白などの輪郭が空の字形は、どこにも輪郭が入らない
                self.assertIn(owner, has, f"gid {gid} が持ち主のファイルに無い")

    def test_everything_reachable_from_the_cmap_has_an_owner(self):
        """文字表から、GSUB の置き換えをたどって届く字形に、持ち主が1つずつある。"""
        reachable = fs.closure(fs.DEFAULT_FONT, sorted(full.getBestCmap()))
        missing = [g for g in reachable if owners[g] == -2]
        self.assertEqual(missing, [])


class LayoutTables(unittest.TestCase):
    def test_core_keeps_every_table_the_layout_reads_byte_for_byte(self):
        """組版が読む表（文字表・幅・縦書きの置き換え・約物の詰め）が、元と同じバイト列。"""
        for tag in ("cmap", "GSUB", "GPOS", "GDEF", "hmtx", "vmtx", "VORG", "hhea", "vhea"):
            self.assertEqual(raw(core, tag), raw(full, tag), tag)

    def test_core_has_the_same_glyph_count_as_the_original(self):
        self.assertEqual(core["maxp"].numGlyphs, full["maxp"].numGlyphs)
        self.assertEqual(manifest["glyph_count"], full["maxp"].numGlyphs)

    def test_vertical_and_halfwidth_features_survive(self):
        gsub = {r.FeatureTag for r in core["GSUB"].table.FeatureList.FeatureRecord}
        gpos = {r.FeatureTag for r in core["GPOS"].table.FeatureList.FeatureRecord}
        self.assertTrue({"vert", "vrt2"} <= gsub)
        self.assertTrue({"vhal", "halt", "vkrn", "kern"} <= gpos)


class Parts(unittest.TestCase):
    def test_gpui_accepts_each_part(self):
        """gpui は、文字表に m の無い書体を主の書体にしない。名前は部品ごとに別。"""
        families = set()
        for part in parts:
            self.assertEqual(part.getBestCmap().get(ord("m")) is not None, True)
            family = part["name"].getDebugName(1)
            self.assertNotIn(family, families)
            families.add(family)
            self.assertEqual(part["name"].getDebugName(1), part["name"].getDebugName(4))
        self.assertNotIn(core["name"].getDebugName(1), families)

    def test_parts_carry_no_layout_tables(self):
        for part in parts:
            for tag in ("GSUB", "GPOS", "vmtx"):
                self.assertNotIn(tag, part)

    def test_chars_are_split_without_overlap(self):
        """ある字が入る部品は、1つだけ（核に入る字は、部品に入らない）。"""
        cmap = full.getBestCmap()
        for cp in list(cmap)[::7]:
            self.assertNotEqual(owners[full.getGlyphID(cmap[cp])], -2, hex(cp))


class Reproducible(unittest.TestCase):
    def test_same_bytes_every_time(self):
        """条件を変えて（ハッシュの種）2回作り、全部のファイルが同じバイト列になる。"""
        hashes = []
        for seed in ("1", "12345"):
            with tempfile.TemporaryDirectory() as tmp:
                env = {**os.environ, "PYTHONHASHSEED": seed}
                subprocess.run(
                    [sys.executable, str(HERE / "split.py"), "--core", "base", "--parts", "2", "--out", tmp],
                    check=True,
                    capture_output=True,
                    env=env,
                    cwd=HERE,
                )
                hashes.append(
                    {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(Path(tmp).iterdir())}
                )
        self.assertEqual(hashes[0], hashes[1])
        self.assertEqual(len(hashes[0]), 4)  # 核、部品2つ、manifest


if __name__ == "__main__":
    unittest.main()
