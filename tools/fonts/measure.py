#!/usr/bin/env python3
"""分けたフォントの大きさと、作品を開いたときに読む量を測る。

使い方：.venv/bin/python measure.py（先に corpus.py と split.py）

大きさは、配信と同じ brotli の最大（11）で圧縮したもの。読む量は、測る作品を除いた残りの作品で字を並べ直して
数える。作品自身の字で並べると、その作品の字が初めの部品に集まり、実際より少なく出るため。
"""

import brotli

import corpus
import split


def main() -> None:
    names = (split.OUT / "files.txt").read_text().split()
    sizes = [len(brotli.compress((split.OUT / name).read_bytes(), quality=11)) for name in names]
    core, parts = sizes[0], sizes[1:]
    print(f"核 {core:,}B、部品 {min(parts):,}〜{max(parts):,}B、部品の合計 {sum(parts):,}B")

    rest = set(split.load().getBestCmap()) - split.core_characters()
    texts = {p.stem: p.read_text(encoding="utf-8") for p in (split.HERE / "corpus").glob("*.txt")}
    for name, text in sorted(texts.items()):
        others = corpus.frequent(other for key, other in texts.items() if key != name)
        divided = split.divide(split.arrange(rest, others), split.PARTS)
        part_of = {chr(char): i for i, chars in enumerate(divided) for char in chars}

        def needed(piece: str) -> tuple[int, int]:
            found = {part_of[char] for char in set(piece) if char in part_of}
            return len(found), sum(parts[i] for i in found)

        scenes = [needed(text[i : i + 10_000]) for i in range(0, len(text), 10_000)]
        outside = sum(char in part_of for char in text) / len(text)
        print(
            f"{name}（{len(text):,}字、核に無い字 {outside:.2%}）："
            f"1万字の場面 平均 {sum(n for n, _ in scenes) / len(scenes):.1f}回・"
            f"{sum(size for _, size in scenes) // len(scenes):,}B、"
            f"最大 {max(n for n, _ in scenes)}回・{max(size for _, size in scenes):,}B／"
            f"全部 {needed(text)[0]}回・{needed(text)[1]:,}B"
        )


if __name__ == "__main__":
    main()
