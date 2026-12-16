// 結果を、読める文字にする。画面（main.js）と bench.mjs が同じものを使う。
import { formatBytes, formatTime, GROUPS, PLAN, SEND_TARGET_BYTES } from './plan.js'

const n = (value) => value.toLocaleString('ja-JP')

function row(item, result) {
  if (!result || result.error) return `| ${item.label} | 測れなかった | | | ${result?.error ?? ''} |`
  const times = `${result.batches}組 × ${n(result.iters)}回`
  return `| ${item.label} | ${formatTime(result.median)} | ${formatTime(result.p95)} | ${times} | ${item.target} |`
}

export function sendSizes(facts) {
  const s = facts.recordSealed
  const ok = s.max <= SEND_TARGET_BYTES
  return { median: s.median, p95: s.p95, max: s.max, ok }
}

/** 貼り付けて送れる、Markdown の文字。 */
export function textReport(report, { when = new Date() } = {}) {
  const { facts, environment: env } = report
  const lines = []
  lines.push('# 速さの測定（#34）', '')
  lines.push(`- 測った日時：${when.toISOString()}`)
  lines.push(`- 機種の手がかり：${env.userAgent}`)
  lines.push(`- 論理コア数：${env.hardwareConcurrency}${env.deviceMemory ? ` ／ メモリ：${env.deviceMemory}GB 以上` : ''} ／ 時計の刻み：${env.clockStepMs.toFixed(3)} ミリ秒`)
  if (report.note) lines.push(`- 条件：${report.note}`)
  lines.push(
    `- 作品：${n(facts.letters)}字、${n(facts.paragraphs)}段落、${facts.scenes}場面、ルビ${n(facts.rubies)}個、記録${n(facts.records)}件（まとめのあとに${n(facts.tail)}件）`,
    `- まとめ：${facts.snapshotParts}部分、圧縮して${formatBytes(facts.snapshotPacked)}、暗号にして${formatBytes(facts.snapshotSealed)}`,
    `- プログラムの読み込みと初期化：${report.loadMs.toFixed(0)}ミリ秒 ／ 作品を作る（測定には入れない）：${(report.buildMs / 1000).toFixed(1)}秒`,
    '',
  )
  for (const group of GROUPS) {
    lines.push(`## ${group.title}`, '', '| 項目 | 中央 | 95% | 回数 | 目標 |', '|---|---|---|---|---|')
    for (const item of PLAN.filter((item) => item.group === group.id)) {
      lines.push(row(item, report.results.find((r) => r.id === item.id)))
    }
    lines.push('')
  }
  const s = facts.recordSealed
  lines.push(
    '## 5秒ぶん書き続けたときに送る大きさ',
    '',
    '| 項目 | 中央 | 95% | 最大 | 目標 |',
    '|---|---|---|---|---|',
    `| 記録1件（暗号にした大きさ） | ${formatBytes(s.median)} | ${formatBytes(s.p95)} | ${formatBytes(s.max)} | ${formatBytes(SEND_TARGET_BYTES)} 以内 |`,
    `| 記録1件の中身（暗号にする前） | ${formatBytes(facts.recordBody.median)} | ${formatBytes(facts.recordBody.p95)} | ${formatBytes(facts.recordBody.max)} | 参考値 |`,
    '',
    '95% は、1組（まとめて回した数回ぶん）の平均を小さい順に並べた95%の所。1回ごとの95%ではない。',
  )
  if (report.problems?.length) lines.push('', '## 問題', ...report.problems.map((p) => `- ${p}`))
  return lines.join('\n')
}
