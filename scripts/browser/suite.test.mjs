// 試験の道具（suite.mjs と env/）の確かめ。使い方：node --test scripts/browser/
// `needs` を書いた試験が、その機能を持たない環境で「対象外」と数えられ、持つ環境では動くことを見る。
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const suite = fileURLToPath(new URL('./suite.mjs', import.meta.url))

/** 試験を3件（機能なし・`touch`・`shiftKeys` が要る）動かし、出力を返す。 */
const run = (env, needs = [['touch']]) => {
  const script = `
    import * as suite from ${JSON.stringify(suite)}
    await suite.check('なし', async () => '動いた')
    ${needs.map((need, i) => `await suite.check('要る${i}', async () => '動いた', { needs: ${JSON.stringify(need)} })`).join('\n')}
    suite.finish()
  `
  try {
    const out = execFileSync(process.execPath, ['--input-type=module', '-e', script], {
      env: { ...process.env, CHECK_ENV: env, GITHUB_STEP_SUMMARY: '' },
      encoding: 'utf8',
    })
    return { code: 0, out }
  } catch (error) {
    return { code: error.status, out: `${error.stdout}${error.stderr}` }
  }
}

test('CHECK_ENV が無ければ chromium で、すべて動き、対象外は0件', () => {
  const { code, out } = run('')
  assert.equal(code, 0, out)
  assert.match(out, /2件のうち、失敗 0件、対象外 0件、既知の失敗 0件（環境 chromium）/)
  assert.doesNotMatch(out, /対象外　/)
})

test('持たない環境では、理由を付けて対象外と数え、失敗にしない', () => {
  const { code, out } = run('safari')
  assert.equal(code, 0, out)
  assert.match(out, /対象外　要る0/)
  assert.match(out, /macOS の Safari に指は無い/)
  assert.match(out, /2件のうち、失敗 0件、対象外 1件、既知の失敗 0件（環境 safari）/)
  assert.match(out, /\| 2 \| 1 \| 0 \| 1 \| 0 \|/)
})

test('同じ機能を持つ環境では、そのまま動く', () => {
  const { code, out } = run('iphone')
  assert.equal(code, 0, out)
  assert.match(out, /対象外 0件、既知の失敗 0件（環境 iphone）/)
})

test('足りない機能が複数なら、理由が並ぶ', () => {
  const { out } = run('safari', [['touch', 'phone']])
  assert.match(out, /指は無い。.*パソコンのブラウザ/)
})

test('知らない機能を書いた試験は、失敗になる', () => {
  const { code, out } = run('chromium', [['ゆめ']])
  assert.equal(code, 1, out)
  assert.match(out, /知らない機能：ゆめ/)
})

test('知らない環境では、動かさない', () => {
  const { code, out } = run('ゆめ')
  assert.equal(code, 2, out)
  assert.match(out, /知らない環境/)
})

test('途中で `outOfScope` を付けて投げた試験は、失敗にせず、理由を付けて対象外と数える', () => {
  const script = `
    import * as suite from ${JSON.stringify(suite)}
    await suite.check('途中から', async () => {
      throw Object.assign(new Error('写真は使えない'), { outOfScope: '対象外（途中から）：理由の文' })
    })
    await suite.check('ふつうの失敗', async () => {
      throw new Error('本当の失敗')
    })
    suite.finish()
  `
  let out
  try {
    execFileSync(process.execPath, ['--input-type=module', '-e', script], { env: { ...process.env, GITHUB_STEP_SUMMARY: '' }, encoding: 'utf8' })
  } catch (error) {
    out = `${error.stdout}${error.stderr}`
  }
  assert.match(out, /対象外　途中から[^]*対象外（途中から）：理由の文/)
  assert.match(out, /失敗　ふつうの失敗/)
  assert.match(out, /2件のうち、失敗 1件、対象外 1件、既知の失敗 0件/)
})

/** `known` を付けた試験を動かす。`body` は試験の中身、`known` は印の書き方（JS の式）。 */
const known = (env, body, mark) => {
  const script = `
    import * as suite from ${JSON.stringify(suite)}
    await suite.check('印つき', async () => { ${body} }, { known: ${mark} })
    suite.finish()
  `
  try {
    const out = execFileSync(process.execPath, ['--input-type=module', '-e', script], {
      env: { ...process.env, CHECK_ENV: env, GITHUB_STEP_SUMMARY: '' },
      encoding: 'utf8',
    })
    return { code: 0, out }
  } catch (error) {
    return { code: error.status, out: `${error.stdout}${error.stderr}` }
  }
}
const mark = "{ safari: { issue: '#280', like: /ずれ \\d/ } }"

test('既知の失敗：印と同じ落ち方なら、check は通り、失敗とも対象外とも別に、issue の番号つきで数える', () => {
  const { code, out } = known('safari', "throw new Error('ずれ 1.4')", mark)
  assert.equal(code, 0, out)
  assert.match(out, /既知の失敗　印つき/)
  assert.match(out, /1件のうち、失敗 0件、対象外 0件、既知の失敗 1件（環境 safari）/)
  assert.match(out, /\| 1 \| 0 \| 0 \| 0 \| 1 \|/)
  assert.match(out, /- #280（1件）：印つき/)
})

test('既知の失敗：印を付けた試験が通ったら、印を外す合図として check を落とす', () => {
  const { code, out } = known('safari', "return '動いた'", mark)
  assert.equal(code, 1, out)
  assert.match(out, /失敗　印つき[^]*既知の失敗の印を外す：#280/)
})

test('既知の失敗：印と違う落ち方なら、ふつうの失敗として落とす', () => {
  const { code, out } = known('safari', "throw new Error('別の assert')", mark)
  assert.equal(code, 1, out)
  assert.match(out, /失敗　印つき/)
  assert.match(out, /失敗 1件、対象外 0件、既知の失敗 0件/)
})

test('既知の失敗：印は環境ごと。ほかの環境では、ふつうに落ちる', () => {
  const { code, out } = known('chromium', "throw new Error('ずれ 1.4')", mark)
  assert.equal(code, 1, out)
  assert.match(out, /失敗 1件、対象外 0件、既知の失敗 0件/)
})

test('既知の失敗：issue の番号が無い印は作れない', () => {
  const { code, out } = known('safari', "return 1", "{ safari: { like: /ずれ/ } }")
  assert.notEqual(code, 0, out)
  assert.match(out, /issue の番号/)
})

/** `schedule-only.txt` の代わりの一覧で、揺れる試験とふつうの試験を動かし、出力を返す。`extra` は付ける環境変数。 */
const runScheduled = (extra) => {
  const dir = mkdtempSync(join(tmpdir(), 'schedule-only-'))
  const list = join(dir, 'list.txt')
  writeFileSync(list, '# 注釈の行\n\n揺れる # #999 理由\n')
  const script = `
    import * as suite from ${JSON.stringify(suite)}
    await suite.check('揺れる試験', async () => '動いた')
    await suite.check('ふつうの試験', async () => '動いた')
    suite.finish()
  `
  const base = { ...process.env, CHECK_ENV: '', GITHUB_STEP_SUMMARY: '', CHECK_SCHEDULE_ONLY_FILE: list }
  for (const name of ['CHECK_SCHEDULED', 'GITHUB_EVENT_NAME', 'GITHUB_BASE_REF']) delete base[name]
  try {
    return execFileSync(process.execPath, ['--input-type=module', '-e', script], { env: { ...base, ...extra }, encoding: 'utf8' })
  } finally {
    rmSync(dir, { recursive: true })
  }
}

test('定期の回の一覧にある試験は、PR と手元では対象外にし、名前と理由を1行ずつ出す', () => {
  for (const extra of [{}, { GITHUB_EVENT_NAME: 'pull_request', GITHUB_BASE_REF: 'dev' }]) {
    const out = runScheduled(extra)
    assert.match(out, /対象外　揺れる試験/)
    assert.match(out, /定期の回だけで動かす.*#999 理由/)
    assert.match(out, /成功　ふつうの試験/)
    assert.match(out, /2件のうち、失敗 0件、対象外 1件/)
  }
})

test('定期の回・main への PR・手元の指定では、一覧にある試験も動かす', () => {
  for (const extra of [{ GITHUB_EVENT_NAME: 'schedule' }, { GITHUB_BASE_REF: 'main' }, { CHECK_SCHEDULED: '1' }]) {
    const out = runScheduled(extra)
    assert.match(out, /成功　揺れる試験/)
    assert.match(out, /2件のうち、失敗 0件、対象外 0件/)
  }
})
