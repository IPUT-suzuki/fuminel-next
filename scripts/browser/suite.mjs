// ブラウザの試験を1件ずつ動かし、結果を集める。crates/web/check と crates/platform-web/check が使う。
import { execFileSync } from 'node:child_process'
import { appendFileSync, readFileSync } from 'node:fs'
import { selected } from './areas.mjs'
import { env, missing } from './env/index.mjs'

/** CI の機械は遅く、ほかの仕事で待たされることもある。速さや待ち時間の上限に掛ける。 */
export const slack = process.env.CI ? 5 : 1

/**
 * 速さの判定（#288）。CI の機械は速さが一定でないので、CI の画面の試験は速さで落とさない。
 * `CHECK_SPEED=1` で動かすと、速さを測る試験だけを、1件ずつ、上限で判定する（`pnpm run bench`）。
 * `CHECK_SPEED=report` は、判定せず数字だけを出す（`SLOW=4` で遅い端末をまねるとき）。
 */
export const speed = process.env.CHECK_SPEED ?? ''

/**
 * 定期の回（schedule）と、main への PR のときだけ動かす試験。`schedule-only.txt` に、1行1つ、試験の名前の一部を書く。
 * `#` から後ろは注釈で、理由の issue 番号を書く。それ以外（dev への PR、手元）では、合う試験を飛ばし、対象外に数える。
 * 手元で動かしたいときは、`CHECK_SCHEDULED=1` を付ける。
 */
export const parseScheduleOnly = (text) =>
  text
    .split('\n')
    .map((line) => ({ part: line.replace(/#.*$/, '').trim(), reason: line.match(/#(.*)$/)?.[1].trim() ?? '' }))
    .filter(({ part }) => part)

export const isScheduled = (env = process.env) =>
  env.CHECK_SCHEDULED === '1' || env.GITHUB_EVENT_NAME === 'schedule' || env.GITHUB_BASE_REF === 'main'

const scheduleOnly = parseScheduleOnly(
  readFileSync(process.env.CHECK_SCHEDULE_ONLY_FILE ?? new URL('./schedule-only.txt', import.meta.url), 'utf8'),
)

/** これより長くかかる試験は、終わらないものとして失敗にする。 */
const LIMIT = 180_000

/**
 * 結果の数。環境が持たない機能の試験は、成功にも失敗にも数えず、対象外に数える。
 * 製品の不具合として issue になっている既知の失敗（`known`）も、別に数える。
 */
export const count = (results) => {
  const skipped = results.filter(({ skipped }) => skipped).length
  const known = results.filter(({ known }) => known).length
  const failed = results.filter(({ ok }) => !ok).length
  return { total: results.length, failed, skipped, known, passed: results.length - failed - skipped - known }
}

/** 既知の失敗の issue 番号ごとの件数。 */
const knownIssues = (results) => {
  const issues = new Map()
  for (const { known } of results) if (known) issues.set(known, (issues.get(known) ?? 0) + 1)
  return issues
}

/** 失敗した試験と理由を最後にまとめて出し、ログの終わりを見れば分かるようにする。 */
export const summarize = (results) => {
  const failed = results.filter(({ ok }) => !ok)
  for (const { file, name, note } of failed) console.log(`失敗　${name}${file ? `（${file}）` : ''}\n　　${note}\n`)
  const { total, skipped, known } = count(results)
  console.log(`${total}件のうち、失敗 ${failed.length}件、対象外 ${skipped}件、既知の失敗 ${known}件（環境 ${env.name}）`)
}

const results = []
/** 使った版など、結果の要約に書くこと。 */
const facts = {}
const hooks = []

/** 使った版などを控える。要約に出る。parallel.mjs から動いているときは、親に知らせる。 */
export const describe = (found) => {
  Object.assign(facts, found)
  process.send?.({ facts: found })
}

/** 終わるときに、環境の後片付け（session を閉じるなど）を待つものを足す。 */
export const onFinish = (hook) => hooks.push(hook)

const os = () => {
  try {
    if (process.platform === 'darwin') return `macOS ${execFileSync('sw_vers', ['-productVersion'], { encoding: 'utf8' }).trim()}`
    return readFileSync('/etc/os-release', 'utf8').match(/^PRETTY_NAME="?([^"\n]+)/m)?.[1]
  } catch {
    return undefined
  }
}

/**
 * 環境・使った版・結果の数を表にして書き出す。GitHub では、仕事の要約（`$GITHUB_STEP_SUMMARY`）になる。
 * `shard` は `何台目/台数`。
 */
export const report = (results, found = facts, shard) => {
  const { total, passed, failed, skipped, known } = count(results)
  const image = [process.env.ImageOS, process.env.ImageVersion].filter(Boolean).join(' ')
  const versions = [
    ['環境', env.name],
    ...(shard ? [['台', shard]] : []),
    ...(image ? [['ランナーの像', image]] : []),
    ['OS', os() ?? process.platform],
    ['Node', process.version],
    ...Object.entries(found),
  ]
  const lines = [
    `### ブラウザの試験（${env.name}${shard ? `、${shard}` : ''}）`,
    '',
    '| 項目 | 内容 |',
    '|---|---|',
    ...versions.map(([key, value]) => `| ${key} | ${value} |`),
    '',
    '| 件 | 成功 | 失敗 | 対象外 | 既知の失敗 |',
    '|---|---|---|---|---|',
    `| ${total} | ${passed} | ${failed} | ${skipped} | ${known} |`,
  ]
  const bad = results.filter(({ ok }) => !ok)
  if (bad.length) lines.push('', '失敗した試験', ...bad.map(({ name }) => `- ${name}`))
  const reasons = new Map()
  for (const { skipped, note } of results) if (skipped) reasons.set(note, (reasons.get(note) ?? 0) + 1)
  if (reasons.size) lines.push('', '対象外', ...[...reasons].map(([reason, number]) => `- ${reason}（${number}件）`))
  // 既知の失敗は、直すべき不具合。対象外とは別に、issue の番号と一緒に出す
  const issues = knownIssues(results)
  if (issues.size) {
    lines.push('', '既知の失敗（製品の不具合として issue になっている。直ったら試験の印を外す）')
    for (const [issue, number] of issues) lines.push(`- ${issue}（${number}件）：${results.filter(({ known }) => known === issue).map(({ name }) => name).join('、')}`)
    if (process.env.GITHUB_ACTIONS) console.log(`::warning::既知の失敗が${known}件ある（${[...issues.keys()].join(' ')}）`)
  }
  const text = `${lines.join('\n')}\n`
  console.log(`\n${text}`)
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${text}\n`)
}

/** parallel.mjs から動いているとき、この試験を引き受けてよいか。 */
const claim = (name, alone) => {
  if (!process.send) return true
  return new Promise((done) => {
    process.once('message', ({ yours }) => done(yours))
    process.send({ claim: name, alone })
  })
}

const within = (running, time) => {
  let timer
  const late = new Promise((_, fail) => {
    timer = setTimeout(() => fail(new Error(`${time / 1000}秒たっても終わらない`)), time)
  })
  return Promise.race([running, late]).finally(() => clearTimeout(timer))
}

/**
 * 試験を1件動かす。引数に渡した文字を名前に含まないものは飛ばす。`run` が返した文は、結果に添える。
 * 速さを測る試験には `alone` を渡す。parallel.mjs が、ほかの試験が終わってから1件ずつ動かす。
 */
export const check = async (name, run, { alone = false, needs = [], known } = {}) => {
  // 既知の失敗の印には、開いている issue の番号と、落ち方の見分けが要る
  const mark = known?.[env.name]
  for (const [where, found] of Object.entries(known ?? {})) {
    if (!/^#\d+$/.test(found?.issue ?? '') || !(found.like instanceof RegExp))
      throw new Error(`既知の失敗の印（${name}・${where}）には、issue の番号（'#123'）と、落ち方の見分け（like：RegExp）が要る`)
  }
  if (process.argv[2] && !name.includes(process.argv[2])) return
  // PR では、変えた領域の試験と通しの試験だけを回す（CHECK_AREAS。scripts/browser/areas.mjs）。名前の引数で選んだときは、領域で絞らない
  if (!process.argv[2] && !selected(name)) return
  // 台に分ける前の、名前の一覧づくり（parallel.mjs）。試験は動かさない
  if (process.env.CHECK_LIST) return process.send?.({ listed: name })
  if (!(await claim(name, alone))) return
  const began = Date.now()
  const result = { name, ok: true }
  try {
    // 環境が持たない機能が要る試験は、黙って飛ばさず、理由を付けて対象外にする
    const lacking = missing(needs)
    const later = isScheduled() ? undefined : scheduleOnly.find(({ part }) => name.includes(part))
    if (later) {
      // 黙って減らさないよう、飛ばした試験は、名前を1行ずつ出す（下の出力）
      result.skipped = true
      result.note = `定期の回だけで動かす（schedule-only.txt）${later.reason ? `：${later.reason}` : ''}`
    } else if (lacking.length) {
      result.skipped = true
      result.note = lacking.join('。')
    } else {
      result.note = await within(run(), LIMIT)
      // 印を付けた試験が通ったら、印を外す合図として落とす（直ったのに印が残るのを防ぐ）
      if (mark) {
        result.ok = false
        result.note = `既知の失敗の印を外す：${mark.issue} の試験が通った。印（known）を外し、issue が直ったか確かめて閉じる`
      }
    }
  } catch (error) {
    // 途中で、環境が確かめられないと分かった試験は、落とさず、理由を付けて対象外にする
    if (typeof error.outOfScope === 'string') {
      result.skipped = true
      result.note = error.outOfScope
    } else {
      result.note = (error.stack ?? String(error)).split('\n').slice(0, 14).join('\n')
      // 印を付けたときと同じ落ち方なら既知の失敗。別の落ち方なら、ふつうの失敗
      if (mark?.like.test(result.note)) {
        result.known = mark.issue
        result.note = `既知の失敗 ${mark.issue}：${result.note}`
      } else result.ok = false
    }
  }
  const time = ((Date.now() - began) / 1000).toFixed(1)
  result.time = Number(time)
  results.push(result)
  console.log(`${result.skipped ? '対象外' : result.known ? '既知の失敗' : result.ok ? '成功' : '失敗'}　${name}（${time}秒）${result.note ? `\n　　${result.note}` : ''}`)
  process.send?.({ result })
}

/** すべての試験のあとに呼ぶ。終わらない試験が残っていても、ここで終える。 */
export const finish = async () => {
  const code = results.every(({ ok }) => ok) ? 0 : 1
  // 環境の後片付け（Safari の session を閉じるなど）。失敗しても、結果は変えない
  await Promise.allSettled(hooks.map((hook) => hook()))
  if (!process.send) {
    summarize(results)
    report(results)
    process.exit(code)
  }
  // 送った結果が届いてから終わる
  process.send({}, () => process.exit(code))
}
