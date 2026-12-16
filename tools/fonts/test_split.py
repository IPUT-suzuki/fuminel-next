"""元のフォント（`NotoSerifJP-Regular.otf`）と、分けたフォント（`assets/fonts/noto-serif-jp/split/`）を確かめる。

    .venv/bin/python -m unittest -v test_split

組版の結果（字形番号・位置・行）の比較と、核に入れる字の決まりは `crates/fonts/tests/`。
"""

import unittest
from pathlib import Path

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont

import brotli

import source
import split


def outline(font: TTFont, glyph: int) -> list:
    name = font.getGlyphOrder()[glyph]
    # 持っていない字形は長さ0で、描けない
    if not font["CFF "].cff.topDictIndex[0].CharStrings[name].bytecode:
        return []
    glyphs = font.getGlyphSet()
    pen = DecomposingRecordingPen(glyphs)
    glyphs[name].draw(pen)
    return pen.value


class Split(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.full = split.load()
        names = (split.OUT / "files.txt").read_text().split()
        cls.core, *cls.parts = [TTFont(split.OUT / name) for name in names]
        cls.owner = (split.OUT / "owner.bin").read_bytes()
        cls.m = split.glyph_ids(cls.full)[cls.full.getBestCmap()[ord("m")]]

    def test_committed_files_are_what_the_tool_makes(self):
        committed = {path.name: path.read_bytes() for path in split.OUT.iterdir()}
        self.assertTrue(committed == split.build(), "split.py で作り直していない")

    def test_each_outline_is_in_its_owner_only_and_equals_the_original(self):
        files = {split.CORE: self.core, **dict(enumerate(self.parts))}
        for glyph, owner in enumerate(self.owner):
            if owner == split.NOBODY:
                continue
            original = outline(self.full, glyph)
            for number, font in files.items():
                # 「.notdef」と「m」は、書体として認められるために、どのファイルにも要る
                if number == owner or glyph in (0, self.m):
                    self.assertEqual(outline(font, glyph), original, f"字形 {glyph}、持ち主 {owner}")
                elif glyph < len(font.getGlyphOrder()):
                    self.assertEqual(outline(font, glyph), [], f"字形 {glyph} が {number} にもある")

    def test_core_has_the_layout_tables_of_the_original(self):
        for tag in split.LAYOUT_TABLES:
            self.assertEqual(self.core.reader[tag], self.full.reader[tag], tag)

    def test_parts_are_chosen_only_by_name_and_glyph(self):
        families = {font["name"].getDebugName(1) for font in [self.core, *self.parts]}
        self.assertEqual(len(families), 1 + split.PARTS)
        for part in self.parts:
            self.assertEqual(list(part.getBestCmap()), [ord("m")])
            self.assertFalse({"GSUB", "GPOS", "vmtx"} & set(part.keys()))

    def test_every_part_is_about_as_big_as_the_others(self):
        # 配るときの大きさ（brotli の最大）。大きすぎると1つ読むのが重く、小さすぎると読む回数が増える
        names = (split.OUT / "files.txt").read_text().split()[1:]
        sizes = [len(brotli.compress((split.OUT / name).read_bytes(), quality=9)) for name in names]
        self.assertEqual(len(sizes), split.PARTS)
        self.assertTrue(all(150_000 <= size <= 280_000 for size in sizes), sizes)

    def test_parts_for_characters_of_the_previous_font_are_unchanged(self):
        # 前の部品（0〜15）の字は、前と同じ部品にある。増えた字だけが、後ろの部品（16〜）にある
        glyphs = split.glyph_ids(self.full)
        cmap = self.full.getBestCmap()
        before = split.previous_characters()
        core = split.core_characters()
        for char, name in cmap.items():
            owner = self.owner[glyphs[name]]
            if char in core:
                continue
            if char in before:
                self.assertTrue(owner < split.PREVIOUS_PARTS or owner == split.CORE, f"U+{char:04X} が {owner}")
            else:
                self.assertTrue(split.PREVIOUS_PARTS <= owner < split.PARTS, f"U+{char:04X} が {owner}")

    def test_every_glyph_chosen_by_a_variation_sequence_has_an_owner(self):
        # 持ち主が無いと、幅だけがあって字が出ない（#111）
        lost = [glyph for glyph in split.variant_glyphs(self.full) if self.owner[glyph] == split.NOBODY]
        self.assertEqual(lost, [])


class Source(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.font = split.load()
        cls.chars = cls.font.getBestCmap()

    def test_the_font_has_what_the_previous_font_had(self):
        missing = split.previous_characters() - set(self.chars)
        self.assertEqual(missing, set())

    def test_rare_kanji_are_in_the_font_and_have_outlines(self):
        glyphs = self.font.getGlyphSet()
        for char in "𰻞龘简体字麺":
            name = self.chars[ord(char)]
            self.assertNotEqual(name, ".notdef")
            self.assertTrue(outline(self.font, split.glyph_ids(self.font)[name]), char)
            self.assertIn(name, glyphs)

    def test_hangul_is_left_out_but_the_compatibility_jamo_that_were_there_stay(self):
        hangul = [char for char in self.chars if source.is_hangul(char)]
        self.assertEqual(hangul, [])
        self.assertNotIn(ord("한"), self.chars)
        self.assertNotIn(0x1100, self.chars)
        self.assertIn(0x3131, self.chars)

    def test_the_family_name_is_the_same_as_before(self):
        self.assertEqual(self.font["name"].getDebugName(1), split.FAMILY)
        self.assertEqual(self.font["name"].getDebugName(6), "NotoSerifJP-Regular")

    def test_only_japanese_forms_are_chosen_when_no_language_is_given(self):
        for tag in ("GSUB", "GPOS"):
            for record in self.font[tag].table.ScriptList.ScriptRecord:
                tags = [lang.LangSysTag for lang in record.Script.LangSysRecord]
                self.assertIn(tags, ([], ["JAN "]), record.ScriptTag)

    def test_variation_sequences_are_kept(self):
        [table] = [t for t in self.font["cmap"].tables if t.format == 14]
        self.assertEqual(sum(len(pairs) for pairs in table.uvsDict.values()), 14_787)
        # 「葛󠄀」（葛 + U+E0100）は、葛とは別の字形。落とすと、組版の試験（#60）が失敗する
        variant = dict(table.uvsDict[0xE0100])[ord("葛")]
        self.assertNotIn(variant, (None, self.chars[ord("葛")]))

    def test_committed_font_is_what_the_tool_makes_from_the_official_file(self):
        if not source.CACHE.exists():
            self.skipTest("先に source.py で公式のファイルを取る")
        self.assertTrue(source.OUT.read_bytes() == source.build(source.CACHE.read_bytes()), "source.py で作り直していない")


if __name__ == "__main__":
    unittest.main()
