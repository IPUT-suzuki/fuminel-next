// 試験の道具（suite.mjs と env/）の確かめ。使い方：node --test scripts/browser/
// `needs` を書いた試験が、その機能を持たない環境で「対象外」と数えられ、持つ環境では動くことを見る。
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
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
  assert.match(out, /2件のうち、失敗 0件、対象外 0件（環境 chromium）/)
  assert.doesNotMatch(out, /対象外　/)
})

test('持たない環境では、理由を付けて対象外と数え、失敗にしない', () => {
  const { code, out } = run('safari')
  assert.equal(code, 0, out)
  assert.match(out, /対象外　要る0/)
  assert.match(out, /macOS の Safari に指は無い/)
  assert.match(out, /2件のうち、失敗 0件、対象外 1件（環境 safari）/)
  assert.match(out, /\| 2 \| 1 \| 0 \| 1 \|/)
})

test('同じ機能を持つ環境では、そのまま動く', () => {
  const { code, out } = run('iphone')
  assert.equal(code, 0, out)
  assert.match(out, /対象外 0件（環境 iphone）/)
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
  assert.match(out, /2件のうち、失敗 1件、対象外 1件/)
})
