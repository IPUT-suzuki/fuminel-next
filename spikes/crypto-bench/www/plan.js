// 測るものの一覧と、結果の数え方。画面（main.js）と裏の処理（worker.js）が同じものを読む。
// kind：work は 20万字の作品を使う測定（Bench.run）、crypto は暗号の部品1つ（run）、size は時間ではなく大きさ。

export const GROUPS = [
  { id: 'open', title: '作品を開く', about: '暗号になった作品を読み、木と本文にするまで。' },
  { id: 'receive', title: '届いた記録を当てる', about: '裏の処理で動くので、打鍵は止まらない。参考値。' },
  { id: 'rebuild', title: 'まとめ直す', about: '書いたあと、まとめを作り直して送る準備。参考値。' },
  { id: 'seal', title: '暗号化と復号', about: '記録1件と、まとめ。参考値。' },
  { id: 'keys', title: '鍵の受け渡し・署名・復元コード', about: 'つなぐときや、端末を足すときだけ使う。参考値。' },
]

const reference = '参考値'

export const PLAN = [
  { id: 'open_cloud', group: 'open', kind: 'work', op: 'open_cloud', label: '初めて開く（別の端末から）', note: 'まとめと記録1,000件を復号して、木と本文にする', target: '2回目から書けるまで1秒以内の一部' },
  { id: 'open_device', group: 'open', kind: 'work', op: 'open_device', label: '2回目から開く（端末のファイルから）', note: '復号は要らない。まとめと記録1,000件', target: '2回目から書けるまで1秒以内の一部' },

  { id: 'receive_1', group: 'receive', kind: 'work', op: 'receive_1', label: '記録1件', note: '復号して、当てる', target: reference },
  { id: 'receive_1000', group: 'receive', kind: 'work', op: 'receive_1000', label: '記録1,000件', note: '復号して、当てる', target: reference },
  { id: 'decrypt_1000', group: 'receive', kind: 'work', op: 'decrypt_1000', label: '記録1,000件（復号だけ）', note: '上の内訳', target: reference },

  { id: 'rebuild_all', group: 'rebuild', kind: 'work', op: 'rebuild_all', label: '全部', note: '圧縮と、開き直しての確かめを含む', target: reference },
  { id: 'rebuild_scene', group: 'rebuild', kind: 'work', op: 'rebuild_scene', label: '1場面だけ変わったとき', note: '変わった所だけ作り直す', target: reference },
  { id: 'rebuild_scene_sealed', group: 'rebuild', kind: 'work', op: 'rebuild_scene_sealed', label: '同じく、暗号にするまで', note: '送る形にする', target: reference },
  { id: 'copy_state', group: 'rebuild', kind: 'work', op: 'copy_state', label: '画面を止めて写す部分', note: '状態の複製だけ', target: reference },

  { id: 'seal_record_80', group: 'seal', kind: 'crypto', op: 'seal_record', size: 80, label: '記録1件を暗号にする', note: '日本語 80B → 512B', target: reference },
  { id: 'open_record_80', group: 'seal', kind: 'crypto', op: 'open_record', size: 80, label: '記録1件を復号する', note: '日本語 80B → 512B', target: reference },
  { id: 'seal_record_400', group: 'seal', kind: 'crypto', op: 'seal_record', size: 400, label: '長めの記録を暗号にする', note: '日本語 400B → 512B', target: reference },
  { id: 'open_record_400', group: 'seal', kind: 'crypto', op: 'open_record', size: 400, label: '長めの記録を復号する', note: '日本語 400B → 512B', target: reference },
  { id: 'seal_record_random', group: 'seal', kind: 'crypto', op: 'seal_record_random', size: 512, label: '圧縮できない記録を暗号にする', note: '乱数 512B → 1,024B（最悪）', target: reference },
  { id: 'open_record_random', group: 'seal', kind: 'crypto', op: 'open_record_random', size: 512, label: '圧縮できない記録を復号する', note: '乱数 512B → 1,024B（最悪）', target: reference },
  { id: 'seal_snapshot_all', group: 'seal', kind: 'work', op: 'seal_snapshot_all', label: 'まとめの全部を暗号にする', note: '20万字ぶん', target: reference },
  { id: 'open_snapshot_all', group: 'seal', kind: 'work', op: 'open_snapshot_all', label: 'まとめの全部を復号する', note: '20万字ぶん', target: reference },
  { id: 'seal_snapshot_64k', group: 'seal', kind: 'crypto', op: 'seal_snapshot', size: 65536, label: 'まとめの1部分を暗号にする', note: '日本語 64KB', target: reference },
  { id: 'open_snapshot_64k', group: 'seal', kind: 'crypto', op: 'open_snapshot', size: 65536, label: 'まとめの1部分を復号する', note: '日本語 64KB', target: reference },
  { id: 'seal_snapshot_random', group: 'seal', kind: 'crypto', op: 'seal_snapshot_random', size: 65536, label: '圧縮できない部分を暗号にする', note: '乱数 64KB（最悪）', target: reference },
  { id: 'open_snapshot_random', group: 'seal', kind: 'crypto', op: 'open_snapshot_random', size: 65536, label: '圧縮できない部分を復号する', note: '乱数 64KB（最悪）', target: reference },

  { id: 'wrap_work_key', group: 'keys', kind: 'crypto', op: 'wrap_work_key', size: 0, label: '作品の鍵を主鍵で包む', note: '', target: reference },
  { id: 'unwrap_work_key', group: 'keys', kind: 'crypto', op: 'unwrap_work_key', size: 0, label: '作品の鍵を主鍵で開ける', note: '', target: reference },
  { id: 'kem_keygen', group: 'keys', kind: 'crypto', op: 'kem_keygen', size: 0, label: '受け渡しの鍵を作る', note: 'X-Wing', target: reference },
  { id: 'kem_encapsulate', group: 'keys', kind: 'crypto', op: 'kem_encapsulate', size: 0, label: '鍵を包んで渡す', note: 'X-Wing のカプセル化', target: reference },
  { id: 'kem_decapsulate', group: 'keys', kind: 'crypto', op: 'kem_decapsulate', size: 0, label: '渡された鍵を開ける', note: 'X-Wing のカプセル解除', target: reference },
  { id: 'kem_seal_to', group: 'keys', kind: 'crypto', op: 'kem_seal_to', size: 0, label: '秘密を公開鍵で包む', note: '64B', target: reference },
  { id: 'kem_open_from', group: 'keys', kind: 'crypto', op: 'kem_open_from', size: 0, label: '包まれた秘密を開ける', note: '64B', target: reference },
  { id: 'sign_keygen', group: 'keys', kind: 'crypto', op: 'sign_keygen', size: 0, label: '署名の鍵を作る', note: 'ML-DSA-65 と Ed25519', target: reference },
  { id: 'sign', group: 'keys', kind: 'crypto', op: 'sign', size: 0, label: '署名する', note: '両方', target: reference },
  { id: 'verify', group: 'keys', kind: 'crypto', op: 'verify', size: 0, label: '署名を確かめる', note: '両方', target: reference },
  { id: 'recovery_parse', group: 'keys', kind: 'crypto', op: 'recovery_parse', size: 0, label: '復元コードを読む', note: '24語 → 検査 → 主鍵', target: reference },
  { id: 'recovery_master_key', group: 'keys', kind: 'crypto', op: 'recovery_master_key', size: 0, label: '復元コードから鍵を作る', note: 'HKDF', target: reference },
]

/** 5秒ぶん書き続けたときに送る大きさ。時間ではないので、作品を作った数から出す。 */
export const SEND_TARGET_BYTES = 1024

export const SETTINGS = {
  /** 1組（バッチ）で、これ以上かける。時計の刻みが粗い端末で、1回ぶんの誤差を小さくする */
  batchMs: 15,
  /** 組の数。95% を出せるだけの数 */
  batches: 15,
  /** 1つの測定にかける上限（ミリ秒）。遅い端末で、全体が長くなりすぎないようにする。ただし5組は測る */
  budgetMs: 2000,
  minBatches: 5,
}

/** 小さい順に並べた数の、割合 `rate` の所（最も近い順位）。 */
export function percentile(sorted, rate) {
  return sorted[Math.max(0, Math.ceil(sorted.length * rate) - 1)]
}

/** 組ごとの1回ぶんの時間（マイクロ秒）から、中央・95%・最小・最大を出す。 */
export function summarize(perOp) {
  const sorted = [...perOp].sort((a, b) => a - b)
  return {
    median: percentile(sorted, 0.5),
    p95: percentile(sorted, 0.95),
    min: sorted[0],
    max: sorted.at(-1),
    batches: sorted.length,
  }
}

export function formatTime(us) {
  if (us >= 1e6) return `${(us / 1e6).toFixed(2)} 秒`
  if (us >= 1000) return `${(us / 1000).toFixed(us >= 1e4 ? 1 : 2)} ミリ秒`
  return `${us.toFixed(us >= 100 ? 0 : 1)} マイクロ秒`
}

export function formatBytes(bytes) {
  return bytes >= 1024 * 10 ? `${(bytes / 1024).toFixed(0)}KB` : bytes >= 1024 ? `${(bytes / 1024).toFixed(1)}KB` : `${bytes}B`
}
