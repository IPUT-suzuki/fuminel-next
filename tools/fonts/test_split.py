"""分けたフォント（`assets/fonts/noto-serif-jp/split/`）が、元のフォントと同じ輪郭と組版の表を持つかを確かめる。

    .venv/bin/python -m unittest -v test_split

組版の結果（字形番号・位置・行）の比較と、核に入れる字の決まりは `crates/fonts/tests/`。
"""

import unittest

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont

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


if __name__ == "__main__":
    unittest.main()
