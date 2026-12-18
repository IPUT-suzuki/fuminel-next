// 描く部品（WebGL2）を作れない・失ったときに、画面が panic せず、窓で知らせることを確かめる（#357）。check.mjs から呼ぶ。
//
// CI の Chromium は WebGPU を切って WebGL2 で描く。context は、開く前の台本で包んだ `getContext` と `linkProgram` で失わせる。
// 仕掛けが1度も動かなかったとき（WebGPU で描く環境）は、対象外にする。
import assert from 'node:assert/strict'
import { slack } from '../../../scripts/browser/suite.mjs'
import { direction, ENVS, hand } from './misuse.mjs'

const timeout = 20_000 * slack
const envs = [ENVS[0], ENVS[2]]

const CANNOT = ['画面を描けません', 'このブラウザでは、いま画面を描けません。ほかのタブやアプリを閉じてから開き直すと、描けることがあります。書いた文章は、この端末に残っています。']
const LOST = ['画面を描けなくなりました', '開き直すと、最後に保存した所から続けられます。書いた文章は、この端末に残っています。']
const WORDS = 'あいう'

/**
 * context を失ったあと、仕様どおり `create*` が null を返すようにする。Chromium は失ったあとも texture などの作成に成功することが
 * あり、WebKit（iOS）が null を返して wgpu-hal の unwrap が panic した道（アトラスの texture）が通らないため。
 */
const NULL_AFTER_LOSS = `(() => {
  for (const name of ['createTexture', 'createProgram', 'createShader', 'createBuffer', 'createFramebuffer']) {
    const original = WebGL2RenderingContext.prototype[name]
    WebGL2RenderingContext.prototype[name] = function (...rest) {
      return this.isContextLost() ? null : original.apply(this, rest)
    }
  }
})()`

/** WebGL2 の context を、作ってすぐ失わせる。作り直した canvas の分も失う。動いた回数を `window.lostCount` に残す。 */
const LOSE_AT_CREATION = `${NULL_AFTER_LOSS};(() => {
  window.lostCount = 0
  const seen = new WeakSet()
  const original = HTMLCanvasElement.prototype.getContext
  HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
    const context = original.call(this, kind, ...rest)
    if (kind === 'webgl2' && context && !seen.has(context)) {
      seen.add(context)
      window.lostCount++
      context.getExtension('WEBGL_lose_context')?.loseContext()
    }
    return context
  }
})()`
/** 3回目の link のあとに失わせる（pipeline を作る途中）。`sessionStorage` の印で、このタブでは1度だけ。 */
const LOSE_AT_LINK = `${NULL_AFTER_LOSS};(() => {
  window.lostCount = 0
  let links = 0
  const original = WebGL2RenderingContext.prototype.linkProgram
  WebGL2RenderingContext.prototype.linkProgram = function (...rest) {
    original.apply(this, rest)
    let done = false
    try {
      done = sessionStorage.getItem('graphics-lost-once') !== null
    } catch {}
    if (done || ++links !== 3) return
    try {
      sessionStorage.setItem('graphics-lost-once', '1')
    } catch {}
    window.lostCount++
    this.getExtension('WEBGL_lose_context')?.loseContext()
  }
})()`

const notWebGl = () => Object.assign(new Error('WebGL2 で描いていない'), { outOfScope: '対象外（途中から）：WebGL2 で描いていない' })

export const checkGraphics = async ({ check }) => {
  /** 指（スマホ）かマウス（パソコン）で、画面の部品の真ん中を押す。 */
  const press = async (screen, env, selector) => {
    const box = await screen.page.locator(selector).boundingBox()
    assert.ok(box, `${selector} が見えない`)
    await hand(screen, env).tap(box.x + box.width / 2, box.y + box.height / 2)
  }
  const stoppedWindow = async (screen) => {
    await screen.page.waitForSelector('#stopped:not([hidden])', { timeout })
    return screen.page.evaluate(() => ({
      title: document.getElementById('stopped-title').textContent,
      text: document.getElementById('stopped-text').textContent,
      take: !document.getElementById('take-out').hidden,
      focus: document.activeElement?.id,
    }))
  }
  const panics = (screen) => screen.errors.filter((error) => /panicked/.test(error))
  const tricked = (screen) => screen.page.evaluate(() => window.lostCount ?? 0)
  /** 「開き直す」を押し、画面が作り直されるのを待つ。 */
  const reopen = async (screen, env) => {
    await screen.page.evaluate(() => (window.before = true))
    await press(screen, env, '#reopen')
    await screen.page.waitForFunction(() => !window.before && window.fuminel, undefined, { timeout })
    await screen.ready()
  }

  for (const env of envs) {
    await check(`描画を失う：開く前に WebGL2 を失っていても止まらず、「画面を描けません」を出し、文章を取り出せる・${env.name}`, async ({ open }) => {
      const screen = await open(`${direction(env)};${LOSE_AT_CREATION}`)
      const now = await stoppedWindow(screen)
      if ((await tricked(screen)) === 0) throw notWebGl()
      assert.deepEqual([now.title, now.text, now.take, now.focus], [...CANNOT, true, 'reopen'])
      assert.deepEqual(panics(screen), [])
      // 描く部品を使わない取り出す画面へ移れる
      await press(screen, env, '#take-out')
      await screen.page.waitForSelector('#rescue:not([hidden])', { timeout })
      assert.equal(await screen.page.evaluate(() => location.search), '?check&work=work&rescue')
      assert.equal(await screen.page.locator('canvas').count(), 0)
    }, env.options)

    await check(`描画を失う：書いている途中で失うと「画面を描けなくなりました」を出し、開き直すと、直前に打った字も残っている・${env.name}`, async ({ open }) => {
      const screen = await open(direction(env))
      await screen.commit(WORDS)
      assert.equal(await screen.text(), WORDS)
      const lost = await screen.page.evaluate(() => {
        const context = document.querySelector('canvas')?.getContext('webgl2')
        if (!context) return false
        context.getExtension('WEBGL_lose_context').loseContext()
        return true
      })
      if (!lost) throw notWebGl()
      const now = await stoppedWindow(screen)
      assert.deepEqual([now.title, now.text, now.take, now.focus], [...LOST, true, 'reopen'])
      await reopen(screen, env)
      assert.equal(await screen.page.locator('#stopped:not([hidden])').count(), 0)
      assert.equal(await screen.text(), WORDS)
      assert.deepEqual(panics(screen), [])
    }, env.options)
  }

  await check('描画を失う：描く準備の途中で失っても止まらず、「画面を描けません」を出し、開き直すと描ける', async ({ open }) => {
    const env = envs[0]
    const screen = await open(`${direction(env)};${LOSE_AT_LINK}`)
    const now = await stoppedWindow(screen)
    if ((await tricked(screen)) === 0) throw notWebGl()
    assert.deepEqual([now.title, now.text, now.take, now.focus], [...CANNOT, true, 'reopen'])
    // 窓は開いていて、入力は動き続ける
    await screen.paste(WORDS)
    assert.equal(await screen.text(), WORDS)
    assert.deepEqual(panics(screen), [])
    await reopen(screen, env)
    assert.equal(await screen.page.locator('#stopped:not([hidden])').count(), 0)
    assert.equal(await screen.text(), WORDS)
    await screen.until((now) => now.paints > 0)
    assert.deepEqual(panics(screen), [])
  })
}
