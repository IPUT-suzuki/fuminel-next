#!/usr/bin/env python3
"""残りの字の分け方（数と並べ方）と、先に読む分の選び方を、小説に近い文章で比べる。

青空文庫の作品（`corpus.py` で取る）を1つずつ「読む側」にし、残りの4作品で頻度を数えて分け方を決める
（1つ抜き交差検証）。部品の大きさは、字ごとの輪郭の大きさから見積もる（見積もりの係数は、実際に作った
部品との比較で決める。`--calibrate`）。実際に作った部品での確認は split.py。

    .venv/bin/python analyze.py [--out out/analysis.md]
"""

import argparse
import json
import statistics
from collections import Counter
from pathlib import Path

import fontsplit as fs

HERE = Path(__file__).resolve().parent


class Model:
    """字ごとの大きさ、使われる回数、字が入る場所を持ち、読む量を数える。"""

    def __init__(self, font_path: Path, corpus: Path, overhead: float, ratio: float):
        self.font_path = font_path
        font = fs.load(font_path)
        self.have = set(font.getBestCmap())
        self.cost = fs.glyph_bytes(font_path)  # 字 → 輪郭の生のバイト数
        self.counts = fs.corpus_counts(corpus)
        self.texts = {
            p.stem: [ord(c) for c in p.read_text(encoding="utf-8") if c != "\n" and ord(c) in self.have]
            for p in sorted(corpus.glob("*.txt"))
        }
        self.overhead = overhead  # 部品1つの、字の数によらない brotli 後のバイト数
        self.ratio = ratio  # 輪郭の生のバイト数 → brotli 後のバイト数

    def brotli(self, chars) -> float:
        return self.overhead + self.ratio * sum(self.cost.get(c, 0) for c in chars)

    def train_freq(self, test: str) -> dict[int, int]:
        freq: Counter = Counter()
        for name, c in self.counts.items():
            if name != test:
                freq.update(c)
        return freq

    # ---- 核の決め方
    def core_set(self, spec: str, freq: dict[int, int]) -> set[int]:
        base = fs.base_chars() & self.have
        l1 = {ord(c) for c in fs.jis_level1()} & self.have
        kanji = lambda: sorted(  # noqa: E731
            (cp for cp in self.have if fs.is_ideograph(cp) and freq.get(cp)), key=lambda cp: (-freq[cp], cp)
        )
        if spec == "jis1":
            return base | l1
        if spec.startswith("freq:"):
            return base | set(kanji()[: int(spec[5:])])
        if spec.startswith("jis1+"):  # 第1水準に、第1水準に無い字を頻度順に足す
            extra = [cp for cp in kanji() if cp not in l1][: int(spec[5:])]
            return base | l1 | set(extra)
        raise ValueError(spec)

    # ---- 残りの分け方
    def split(self, core: set[int], parts: int, order: str, freq: dict[int, int]) -> list[list[int]]:
        rest = sorted(self.have - core)
        if order == "freq":
            rest.sort(key=lambda cp: (-freq.get(cp, 0), cp))
        elif order == "jis":
            l2 = {ord(c): i for i, c in enumerate(fs.jis_level2())}
            rest.sort(key=lambda cp: (0, l2[cp]) if cp in l2 else (1, cp))
        if parts == 1:
            return [rest]
        return fs.chunk_by_weight(rest, {cp: max(1, self.cost.get(cp, 1)) for cp in rest}, parts)


def evaluate(model: Model, test: str, core_spec: str, parts: int, order: str) -> dict:
    freq = model.train_freq(test)
    core = model.core_set(core_spec, freq)
    chunks = model.split(core, parts, order, freq)
    where = {cp: i for i, chunk in enumerate(chunks) for cp in chunk}
    sizes = [model.brotli(chunk) for chunk in chunks]
    text = model.texts[test]
    outside = [c for c in text if c not in core]
    # 読み進めたときに足される量（読んだ部品は端末に残る）
    have_parts: set[int] = set()
    cumulative, marks = [], {1_000, 10_000, 50_000, 100_000, len(text)}
    bytes_loaded = 0.0
    for i, c in enumerate(text, 1):
        p = where.get(c)
        if p is not None and p not in have_parts:
            have_parts.add(p)
            bytes_loaded += sizes[p]
        if i in marks:
            cumulative.append((i, len(have_parts), bytes_loaded))
    # 何も読んでいない端末で、10,000字の場面を開いたとき
    windows = []
    for start in range(0, len(text) - 10_000 + 1, 5_000):
        hit = {where[c] for c in text[start : start + 10_000] if c in where}
        windows.append((len(hit), sum(sizes[p] for p in hit)))
    first = windows or [(len(have_parts), bytes_loaded)]
    return {
        "core_chars": len(core),
        # 核は、輪郭に加えて、全部の字の文字表・幅・GSUB・GPOS（brotli で約100KB）を持つ
        "core_bytes": model.brotli(core) + 100_000,
        "tokens": len(text),
        "outside_tokens": len(outside),
        "outside_distinct": len(set(outside)),
        "distinct": len(set(text)),
        "part_sizes": sizes,
        "all": (len(have_parts), bytes_loaded),
        "cumulative": cumulative,
        "window_requests": statistics.mean(w[0] for w in first),
        "window_bytes": statistics.mean(w[1] for w in first),
        "window_requests_max": max(w[0] for w in first),
        "window_bytes_max": max(w[1] for w in first),
    }


def kb(n: float) -> str:
    return f"{n / 1000:,.0f}"


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--font", type=Path, default=fs.DEFAULT_FONT)
    ap.add_argument("--corpus", type=Path, default=HERE / "corpus")
    ap.add_argument("--out", type=Path, default=HERE / "out/analysis.md")
    ap.add_argument("--overhead", type=float, default=float(__import__("os").environ.get("OVERHEAD", 45000)))
    ap.add_argument("--ratio", type=float, default=float(__import__("os").environ.get("RATIO", 0.68)))
    args = ap.parse_args()
    model = Model(args.font, args.corpus, args.overhead, args.ratio)
    works = list(model.texts)
    lines: list[str] = []
    p = lines.append

    # ---- 1. 先に読む分の選び方
    p("## 先に読む分の選び方（読む作品ごと。頻度は、その作品を除く4作品で数えた）\n")
    p(f"見積もりの係数：部品1つの固定分 {args.overhead:,.0f}B、輪郭1バイトあたり brotli {args.ratio}。")
    p("核＝基本の字（ASCII・かな・記号・全角英数）＋下の漢字。「核の外」は、その作品で核に無い字が出る割合。\n")
    p("| 核の選び方 | 核の字数 | 核の見積もり brotli | " + " | ".join(f"{w} 外(字数％/種類)" for w in works) + " |")
    p("|---|---:|---:|" + "---:|" * len(works))
    for spec in ["jis1", "freq:1500", "freq:2000", "freq:2500", "freq:2965", "freq:3500", "jis1+200", "jis1+500"]:
        row = []
        for w in works:
            r = evaluate(model, w, spec, 16, "freq")
            row.append(f"{100 * r['outside_tokens'] / r['tokens']:.2f}% / {r['outside_distinct']}")
        r0 = evaluate(model, works[0], spec, 16, "freq")
        p(f"| {spec} | {r0['core_chars']:,} | {kb(r0['core_bytes'])}KB | " + " | ".join(row) + " |")

    # ---- 2. 残りの数と並べ方
    for core_spec in ("jis1", "freq:2965"):
        p(f"\n## 残りの分け方（核＝{core_spec}）\n")
        p("読む側の作品ごとの平均。「全部」は作品を最後まで読むまでに足した部品、「10,000字」は、何も持たない端末で")
        p("10,000字の場面を開いたとき（5,000字ずつずらした全部の場面の平均と最大）。\n")
        p("| 並べ方 | 部品の数 | 1つの大きさ（平均） | 全部：回数 | 全部：量 | 10,000字：回数（平均/最大） | 10,000字：量（平均/最大） |")
        p("|---|---:|---:|---:|---:|---:|---:|")
        for order in ("code", "freq"):
            for parts in (1, 2, 4, 8, 16, 32, 64, 128, 256):
                rs = [evaluate(model, w, core_spec, parts, order) for w in works]
                mean = lambda k: statistics.mean(x[k] for x in rs)  # noqa: E731
                sizes = [s for x in rs for s in x["part_sizes"]]
                p(
                    f"| {order} | {parts} | {kb(statistics.mean(sizes))}KB "
                    f"| {statistics.mean(x['all'][0] for x in rs):.1f} | {kb(statistics.mean(x['all'][1] for x in rs))}KB "
                    f"| {mean('window_requests'):.1f} / {statistics.mean(x['window_requests_max'] for x in rs):.0f} "
                    f"| {kb(mean('window_bytes'))}KB / {kb(statistics.mean(x['window_bytes_max'] for x in rs))}KB |"
                )

    # ---- 3. 読み進めたときの足され方
    p("\n## 長い作品を頭から読み進めたときの累計（核＝jis1、頻度順16個）\n")
    p("| 作品 | 読んだ字数 | 足した部品 | 足した量 |")
    p("|---|---:|---:|---:|")
    for w in works:
        r = evaluate(model, w, "jis1", 16, "freq")
        for n, parts, size in r["cumulative"]:
            p(f"| {w} | {n:,} | {parts} | {kb(size)}KB |")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
