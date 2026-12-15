# 試験データの出典

どれも公開されているデータを、この crate の試験で読める形（JSON）に整えたもの。
中身は書き換えていない。件数は、容量を抑えるために絞ってある所がある（下の「絞り方」）。
取得は 2026-12-15。

| ファイル | 出典（commit を固定） | 件数と絞り方 |
|---|---|---|
| `acvp-ml-kem-768.json` | NIST ACVP-Server `gen-val/json-files/ML-KEM-keyGen-FIPS203`・`ML-KEM-encapDecap-FIPS203`（internalProjection）、commit `c719d09ba78c58c8a2083f0967c23fafb2e088bc` | ML-KEM-768 のみ。鍵の生成 25・カプセル化 25・カプセル解除 10・公開鍵の検査 10（すべて） |
| `acvp-ml-dsa-65.json` | NIST ACVP-Server `ML-DSA-keyGen-FIPS204`・`ML-DSA-sigGen-FIPS204`・`ML-DSA-sigVer-FIPS204`（internalProjection）、同 commit | ML-DSA-65 のみ。鍵の生成 25（すべて）・署名 5（外部・純粋・決定的の先頭5件）・確認 15（外部・純粋のすべて） |
| `wycheproof-ml-dsa-65-verify.json` | Project Wycheproof `testvectors_v1/mldsa_65_verify_test.json`、commit `cb2308fa39a7451e03405ef4796d62dc9924d82d` | 210件から、結果と flags の組ごとに先頭1件（valid は4件まで）で34件 |
| `wycheproof-ml-kem-768.json` | 同 `mlkem_768_test.json` | 201件から10件（同じ絞り方） |
| `wycheproof-ml-kem-768-encaps.json` | 同 `mlkem_768_encaps_test.json` | 265件から8件（同じ絞り方）。公開鍵が正しくないものを含む |
| `wycheproof-aes-256-gcm.json` | 同 `aes_gcm_test.json` | 鍵256ビット・nonce 96ビット・検査の値128ビットの66件（すべて） |
| `wycheproof-ed25519.json` | 同 `ed25519_test.json` | 210件（すべて） |
| `wycheproof-x25519.json` | 同 `x25519_test.json` | 518件から66件（同じ絞り方、valid の制限なし） |
| `rfc8032-ed25519.json` | RFC 8032 §7.1 の Ed25519 の試験データ | TEST 1・2・3・SHA(abc)（TEST 1024 は長いので除く） |
| `rfc7748-x25519.json` | RFC 7748 §5.2（入力と出力2件、繰り返し1回と1000回）・§6.1（Alice と Bob の鍵交換） | すべて（100万回の繰り返しは除く） |
| `xwing-draft-06.json` | draft-connolly-cfrg-xwing-kem の `spec/test-vectors.json`、commit `984c2f7a93b8f8d8f8073ebb53f9f4ce50b5babd`（`x-wing` 0.1.1 の試験データと同一であることも確かめた） | 3件（すべて） |
| `bip39-trezor.txt` | trezor/python-mnemonic `vectors.json` の English、commit `b57a5ad77a981e743f4167ab2f7927a55c1e82a8` | 24件（すべて） |

単語の一覧 `../../src/bip39_english.txt` は bitcoin/bips `bip-0039/english.txt`（commit
`c1adae92e056679a24d0849d46a9909e5f3cbf93`）。SHA-256 は
`2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda`（試験で確かめる）。

ライセンス：NIST のデータは米国政府の公開物。Wycheproof は Apache-2.0。RFC の試験データは
IETF Trust の規定に従う。draft の試験データは同リポジトリの規定に従う。BIP-0039 は
パブリックドメイン（BIP-0039 の Copyright 欄）、trezor/python-mnemonic は MIT。
