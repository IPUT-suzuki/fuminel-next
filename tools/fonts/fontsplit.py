"""フォントを、先に読む分（核）と、後から読む分（部品）に分ける。

分け方の考え方（結果は issue #22）：

* 字形番号（グリフ ID）は、分ける前と同じままにする（`retain_gids`）。組版が返す字形番号が、
  どのファイルから描いても同じ字形を指す。
* 核（`core-layout.otf`）は、核の字の輪郭に加えて、**全部の字の**文字表（cmap）・送り幅・
  縦書きの置き換え（GSUB）・約物の詰め（GPOS）を持つ。組版は核だけで全部の字の位置を決められる
  ので、後から輪郭を足しても行は動かない。
* 部品（`part-NN.otf`）は、輪郭だけを持つ。字形番号ごとに持ち主が1つだけで、重ならない。
* `manifest.json` に、字形番号 → 部品の対応と、大きさを書く。

同じ入力と同じ版の fonttools なら、出力は毎回同じバイト列になる（タイムスタンプを入れない）。
"""

from __future__ import annotations

import hashlib
import io
import json
from dataclasses import dataclass, field
from pathlib import Path

import brotli
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables.DefaultTable import DefaultTable

DEFAULT_FONT = (
    Path(__file__).resolve().parents[2] / "assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf"
)

# 部品に持たせる表。組版は核でするので、部品に GSUB・GPOS・縦書きの表は要らない
PART_DROP = ["GSUB", "GPOS", "GDEF", "BASE", "VORG", "vmtx", "vhea", "DSIG", "MATH"]
FAMILY = "Noto Serif JP"


# ---------------------------------------------------------------- 文字の集まり


def jis_x0208(ku_from: int, ku_to: int) -> list[str]:
    """JIS X 0208 の区 `ku_from`〜`ku_to` の文字。第1水準の漢字は16〜47区、第2水準は48〜84区。"""
    chars = []
    for ku in range(ku_from, ku_to + 1):
        for ten in range(1, 95):
            try:
                chars.append(bytes([0xA0 + ku, 0xA0 + ten]).decode("euc_jp"))
            except UnicodeDecodeError:
                pass
    return chars


def is_ideograph(cp: int) -> bool:
    return (
        0x4E00 <= cp <= 0x9FFF
        or 0x3400 <= cp <= 0x4DBF
        or 0x20000 <= cp <= 0x3FFFF
        or 0xF900 <= cp <= 0xFAFF
        or 0x2F00 <= cp <= 0x2FDF  # 康熙部首
    )


def jis_level1() -> list[str]:
    return jis_x0208(16, 47)


def jis_level2() -> list[str]:
    return jis_x0208(48, 84)


def jis_symbols() -> list[str]:
    """かな・記号・英数（JIS X 0208 の1〜13区）。"""
    return jis_x0208(1, 13)


def base_chars() -> set[int]:
    """どの分け方でも核に入れる字：ASCII、JIS X 0208 の非漢字、全角・半角の英数、約物。"""
    cps = set(range(0x20, 0x7F))
    cps |= {ord(c) for c in jis_symbols()}
    cps |= set(range(0xFF01, 0xFF5F))  # 全角の英数と記号
    cps |= set(range(0xFF61, 0xFFA0))  # 半角のカナ
    cps |= set(range(0x3000, 0x3040))  # CJK の記号、ひらがな
    cps |= set(range(0x30A0, 0x3100))  # カタカナ
    cps |= {0x2014, 0x2015, 0x2025, 0x2026, 0x00A0, 0x00B7, 0x30FB, 0xFE19}
    return cps


# ---------------------------------------------------------------- 分け方


@dataclass
class Plan:
    """どの字をどのファイルに入れるか。字は Unicode の符号位置で持つ。"""

    core: list[int]
    parts: list[list[int]]
    name: str = ""
    note: str = ""


def chunk(items: list[int], count: int) -> list[list[int]]:
    """順番を保ったまま、`count` 個に（ほぼ）同じ字数で分ける。"""
    size, extra = divmod(len(items), count)
    out, at = [], 0
    for i in range(count):
        n = size + (1 if i < extra else 0)
        out.append(items[at : at + n])
        at += n
    return out


def chunk_by_weight(items: list[int], weight: dict[int, int], count: int) -> list[list[int]]:
    """順番を保ったまま、重みの合計（ほぼ）同じになるよう `count` 個に分ける。"""
    total = sum(weight[c] for c in items)
    out: list[list[int]] = [[]]
    acc = 0
    for c in items:
        if len(out) < count and acc >= total * len(out) / count:
            out.append([])
        out[-1].append(c)
        acc += weight[c]
    return out


# ---------------------------------------------------------------- 部分集合の作り方


# 輪郭の共通部分（サブルーチン）を展開する。部品ごとに共通部分を持つより、展開して圧縮したほうが小さい（issue #22）
DESUBROUTINIZE = True


def _options(**kw) -> subset.Options:
    o = subset.Options()
    o.layout_features = ["*"]
    o.retain_gids = True
    o.notdef_outline = True
    o.recalc_timestamp = False
    o.name_IDs = ["*"]
    o.name_languages = ["*"]
    o.glyph_names = False
    o.hinting = True  # 輪郭のヒント（hstem など）を残す。落とすと、gpui の描画が元と1画素ずつ変わる
    o.legacy_kern = False
    o.layout_closure = True
    o.desubroutinize = DESUBROUTINIZE
    for k, v in kw.items():
        setattr(o, k, v)
    return o


def load(path: Path = DEFAULT_FONT) -> TTFont:
    # 保存の時刻を入れない（毎回同じバイト列にする）。外枠の寸法も、字形から計算し直さず元のまま
    return TTFont(path, recalcTimestamp=False, recalcBBoxes=False)


def closure(font_path: Path, unicodes: list[int], gids: list[int] | None = None) -> set[int]:
    """文字から、GSUB の置き換えをたどって届く字形番号の全部を返す。"""
    font = load(font_path)
    s = subset.Subsetter(_options())
    s.populate(unicodes=unicodes, gids=gids or [])
    s._prune_pre_subset(font)
    s._closure_glyphs(font)
    order = font.getGlyphOrder()
    index = {n: i for i, n in enumerate(order)}
    return {index[g] for g in s.glyphs_retained}


def _save(font: TTFont) -> bytes:
    buf = io.BytesIO()
    font.save(buf)
    return buf.getvalue()


def _rename(font: TTFont, family: str, ps: str) -> None:
    """名前表の書体名を差し替える。gpui は書体名でファイルを選ぶので、既定では部品ごとに別の名前にする。"""
    name = font["name"]
    for rec in list(name.names):
        if rec.nameID in (16, 17, 21, 22, 25):
            name.removeNames(nameID=rec.nameID)
    for rec in name.names:
        if rec.nameID == 1:
            rec.string = family
        elif rec.nameID == 4:
            rec.string = family
        elif rec.nameID == 6:
            rec.string = ps
        elif rec.nameID == 3:
            rec.string = f"{ps};fuminel-split"


def build_core(font_path: Path, core_unicodes: list[int], pad_gid: int | None) -> tuple[bytes, set[int]]:
    """核：核の字の輪郭 + 全部の字の幅・文字表・GSUB・GPOS。`pad_gid` は字形数を元と合わせるための最後の字形番号。"""
    full = load(font_path)
    glyph_set = closure(font_path, core_unicodes)
    gids = sorted(glyph_set | ({pad_gid} if pad_gid is not None else set()))
    core = load(font_path)
    s = subset.Subsetter(_options(layout_closure=False))
    s.populate(gids=gids)
    s.subset(core)
    # 組版が使う表は、元の全部を持たせる。GSUB・GPOS は字形番号で参照しているので、そのまま入れられる
    # 作り直さず、元のバイト列をそのまま入れる
    for tag in ("cmap", "GSUB", "GPOS", "GDEF", "BASE", "hmtx", "vmtx", "VORG", "hhea", "vhea", "maxp"):
        if tag in full.reader:
            raw = DefaultTable(tag)
            raw.data = full.reader[tag]
            core[tag] = raw
    return _save(core), glyph_set


def build_part(font_path: Path, gids: set[int], family: str, ps: str, keep: set[int]) -> bytes:
    """部品：`gids` の輪郭だけ。`keep` は gpui が書体を受け入れるのに要る字（m）の字形番号。"""
    font = load(font_path)
    s = subset.Subsetter(
        _options(layout_closure=False, layout_features=[], drop_tables=PART_DROP, notdef_outline=False)
    )
    s.populate(gids=sorted(gids | keep))
    s.subset(font)
    _rename(font, family, ps)
    return _save(font)


def brotli_size(data: bytes) -> int:
    return len(brotli.compress(data, quality=11, lgwin=24))


@dataclass
class Result:
    core: bytes
    parts: list[bytes]
    manifest: dict
    files: dict[str, bytes] = field(default_factory=dict)


def build(font_path: Path, plan: Plan, same_family: bool = False) -> Result:
    """分け方 `plan` のとおりにフォントを作る。`same_family` は、部品に核と同じ書体名を付ける（gpui の選び方の実験用）。"""
    full = load(font_path)
    cmap = full.getBestCmap()
    order = full.getGlyphOrder()
    last = len(order) - 1
    m_gid = order.index(cmap[ord("m")])

    core_bytes, core_glyphs = build_core(font_path, plan.core, pad_gid=last)
    owner: dict[int, int] = {g: -1 for g in core_glyphs}  # -1 は核
    sets: list[set[int]] = []
    for i, chars in enumerate(plan.parts):
        mine = closure(font_path, chars) - set(owner)
        for g in mine:
            owner[g] = i
        sets.append(mine)
    # 別々の部品の字が並んだときだけ現れる字形（ccmp の合字など。例：「#」＋囲みキーキャップ）は、最後の部品に入れる
    stray = closure(font_path, sorted(cmap)) - set(owner)
    if plan.parts and stray:
        for g in stray:
            owner[g] = len(plan.parts) - 1
        sets[-1] |= stray
    parts: list[bytes] = []
    part_info = []
    for i, chars in enumerate(plan.parts):
        name = FAMILY if same_family else f"{FAMILY} Part {i:02d}"
        data = build_part(font_path, sets[i], name, f"NotoSerifJPPart{i:02d}-Regular", keep={m_gid})
        parts.append(data)
        part_info.append(
            {
                "file": f"part-{i:02d}.otf",
                "family": name,
                "chars": len(chars),
                "glyphs": len(sets[i]),
                "bytes": len(data),
                "brotli": brotli_size(data),
                "sha256": hashlib.sha256(data).hexdigest(),
            }
        )
    # 字形番号 → 持ち主（-1 は核、-2 はどこにも無い）
    owners = [owner.get(g, -2) for g in range(len(order))]
    manifest = {
        "font": FAMILY,
        "plan": {"name": plan.name, "note": plan.note},
        "glyph_count": len(order),
        "core": {
            "file": "core-layout.otf",
            "chars": len(plan.core),
            "glyphs": len(core_glyphs),
            "bytes": len(core_bytes),
            "brotli": brotli_size(core_bytes),
            "sha256": hashlib.sha256(core_bytes).hexdigest(),
        },
        "parts": part_info,
        "owner": owners,
    }
    return Result(core_bytes, parts, manifest)


def write(result: Result, out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    (out / "core-layout.otf").write_bytes(result.core)
    for i, data in enumerate(result.parts):
        (out / f"part-{i:02d}.otf").write_bytes(data)
    (out / "manifest.json").write_text(
        json.dumps(result.manifest, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n",
        encoding="utf-8",
    )


# ---------------------------------------------------------------- 青空文庫の文字の頻度


def corpus_counts(corpus: Path, names: list[str] | None = None) -> dict[str, "Counter[int]"]:
    """作品ごとの、字の出現回数（符号位置 → 回数）。"""
    from collections import Counter

    out = {}
    for path in sorted(corpus.glob("*.txt")):
        if names and path.stem not in names:
            continue
        out[path.stem] = Counter(ord(c) for c in path.read_text(encoding="utf-8") if c != "\n")
    return out


def _desubroutinized_sizes(font: TTFont) -> list[int]:
    font["CFF "].cff.desubroutinize()
    cs = font["CFF "].cff.topDictIndex[0].CharStrings
    sizes = []
    for name in font.getGlyphOrder():
        c = cs[name]
        c.compile()
        sizes.append(len(c.bytecode))
    return sizes


def _gsub_edges(font: TTFont) -> dict[str, set[str]]:
    """GSUB の置き換えで、字形から字形へ届く道（文脈の規則は無視する。見積もり用）。"""
    edges: dict[str, set[str]] = {}
    table = font["GSUB"].table
    for lookup in table.LookupList.Lookup:
        for sub in lookup.SubTable:
            if hasattr(sub, "ExtSubTable"):
                sub = sub.ExtSubTable
            if hasattr(sub, "mapping"):
                for k, v in sub.mapping.items():
                    edges.setdefault(k, set()).update(v if isinstance(v, list) else [v])
            if hasattr(sub, "alternates"):
                for k, v in sub.alternates.items():
                    edges.setdefault(k, set()).update(v)
            if hasattr(sub, "ligatures"):
                for k, ligs in sub.ligatures.items():
                    for lig in ligs:
                        edges.setdefault(k, set()).add(lig.LigGlyph)
    return edges


def glyph_bytes(font_path: Path = DEFAULT_FONT) -> dict[int, int]:
    """字（符号位置）ごとの、輪郭の大きさ（バイト）。サブルーチンを展開した CFF の字形データで、
    その字から置き換えで届く字形（縦書き用・異体字など）のうち、ほかの字に数えていないものも含める。"""
    font = load(font_path)
    cmap = font.getBestCmap()
    edges = _gsub_edges(font)
    order = font.getGlyphOrder()
    size = dict(zip(order, _desubroutinized_sizes(font)))
    claimed: set[str] = set()
    cost: dict[int, int] = {}
    for cp in sorted(cmap):
        total, stack = 0, [cmap[cp]]
        while stack:
            g = stack.pop()
            if g in claimed:
                continue
            claimed.add(g)
            total += size.get(g, 0)
            stack.extend(edges.get(g, ()))
        cost[cp] = total
    return cost


def make_plan(
    font_path: Path,
    core: str,
    parts: int,
    order: str,
    balance: str,
    corpus: Path,
    train: list[str],
) -> Plan:
    """分け方を決める。

    core：`jis1`（基本の字 + JIS 第1水準）、`jis1+N`（第1水準に、無い字を頻度順に N 字足す）、`freq:N`（基本の字 + 訓練用の作品で使われる回数の多い漢字 N 字）、
          `base`（基本の字だけ）
    order：残りの並べ方。`code`（符号位置順）、`jis`（第2水準の区点順→それ以外）、`freq`（訓練用の作品で使われる順）
    balance：`count`（字数が同じ）か `bytes`（輪郭の大きさが同じ）
    """
    font = load(font_path)
    cmap = font.getBestCmap()
    have = set(cmap)
    base = base_chars() & have
    counts = corpus_counts(corpus, train)
    freq: dict[int, int] = {}
    for c in counts.values():
        for cp, n in c.items():
            freq[cp] = freq.get(cp, 0) + n
    if core == "jis1":
        core_set = base | ({ord(c) for c in jis_level1()} & have)
    elif core == "base":
        core_set = base
    elif core.startswith("jis1+"):
        l1 = {ord(c) for c in jis_level1()} & have
        extra = sorted(
            (cp for cp in have if is_ideograph(cp) and cp not in l1 and freq.get(cp)),
            key=lambda cp: (-freq[cp], cp),
        )[: int(core.split("+")[1])]
        core_set = base | l1 | set(extra)
    elif core.startswith("freq:"):
        n = int(core.split(":")[1])
        kanji = sorted(
            (cp for cp in have if is_ideograph(cp) and freq.get(cp)),
            key=lambda cp: (-freq[cp], cp),
        )
        core_set = base | set(kanji[:n])
    else:
        raise SystemExit(f"--core が分かりません：{core}")
    rest = sorted(have - core_set)
    if order == "freq":
        rest.sort(key=lambda cp: (-freq.get(cp, 0), cp))
    elif order == "jis":
        l2 = {ord(c): i for i, c in enumerate(jis_level2())}
        rest.sort(key=lambda cp: (0, l2[cp]) if cp in l2 else (1, cp))
    elif order != "code":
        raise SystemExit(f"--order が分かりません：{order}")
    if parts <= 0:
        chunks: list[list[int]] = []
    elif balance == "bytes":
        gb = glyph_bytes(font_path)
        chunks = chunk_by_weight(rest, {cp: max(1, gb.get(cp, 1)) for cp in rest}, parts)
    else:
        chunks = chunk(rest, parts)
    return Plan(
        sorted(core_set),
        chunks,
        name=f"core={core} parts={parts} order={order} balance={balance}",
        note=f"訓練：{','.join(train) or '-'}",
    )


def build_control(font_path: Path, core_unicodes: list[int]) -> bytes:
    """比べるための、核の字だけを持つ普通の部分集合（幅は核の字の分しか持たない）。"""
    font = load(font_path)
    s = subset.Subsetter(_options())
    s.populate(unicodes=core_unicodes)
    s.subset(font)
    return _save(font)
