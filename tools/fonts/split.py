#!/usr/bin/env python3
"""Noto Serif JP を、先に読む分（核）と、後から読む分（部品）に分ける。

使い方：
    .venv/bin/python split.py                       # 既定の分け方で out/default/ に作る
    .venv/bin/python split.py --core freq:3000 --parts 16 --order freq --out out/freq16
    .venv/bin/python split.py --control             # 比べる用の core-only.otf も作る

何度動かしても、同じ入力と同じ fonttools の版なら同じバイト列になる。
"""

import argparse
from pathlib import Path

import fontsplit as fs


def main() -> None:
    here = Path(__file__).resolve().parent
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    ap.add_argument("--font", type=Path, default=fs.DEFAULT_FONT)
    ap.add_argument("--out", type=Path, default=here / "out/default")
    ap.add_argument("--core", default="jis1", help="jis1 | base | freq:N（既定 jis1）")
    ap.add_argument("--parts", type=int, default=8, help="残りを分ける数（既定 8）")
    ap.add_argument("--order", default="code", help="code | jis | freq（既定 code）")
    ap.add_argument("--balance", default="bytes", help="count | bytes（既定 bytes）")
    ap.add_argument("--corpus", type=Path, default=here / "corpus")
    ap.add_argument("--train", default="kokoro,wagahai", help="頻度を数える作品（corpus/NAME.txt）")
    ap.add_argument("--same-family", action="store_true", help="部品に核と同じ書体名を付ける（gpui の選び方の実験用）")
    ap.add_argument("--control", action="store_true", help="比べる用に core-only.otf も作る")
    args = ap.parse_args()

    train = [t for t in args.train.split(",") if t]
    plan = fs.make_plan(
        args.font, args.core, args.parts, args.order, args.balance, args.corpus, train
    )
    result = fs.build(args.font, plan, same_family=args.same_family)
    fs.write(result, args.out)
    if args.control:
        (args.out / "core-only.otf").write_bytes(fs.build_control(args.font, plan.core))
    m = result.manifest
    print(f"{plan.name}")
    c = m["core"]
    print(f"核  {c['chars']:>5}字 {c['glyphs']:>5}字形 {c['bytes']:>8}B  brotli {c['brotli']:>8}B")
    for i, p in enumerate(m["parts"]):
        print(f"{i:02d}  {p['chars']:>5}字 {p['glyphs']:>5}字形 {p['bytes']:>8}B  brotli {p['brotli']:>8}B")
    total = c["brotli"] + sum(p["brotli"] for p in m["parts"])
    print(f"合計 brotli {total}B  → {args.out}")


if __name__ == "__main__":
    main()
