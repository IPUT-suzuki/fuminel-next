// プログラムを版ごとのフォルダ（v/<番号>/）に置いたことで、版を入れ替えている最中に開いても新旧が混ざらないことを確かめる（#84）。
// check.mjs から呼ぶ。
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { slack } from '../../../scripts/browser/suite.mjs'
import { launch, Screen, trackTimers } from './browser.mjs'

const MESSAGE = '読み込めませんでした。つながりを確かめて、開き直してください。'
const NEXT = '0123456789abcdef'
const KEY = 'fuminel-reopened'

/** 配っている版の番号。 */
const current = (server) => readdirSync(join(server.dist, 'v'))[0]

let swapped
/**
 * 版を入れ替えたあとのまねをする、もう1つの dist。番号だけが違い、中身は同じ（symlink）。
 * 入れ替えた先でも画面が開けるので、開き直したあとの様子まで見られる。
 */
const later = (server) => {
  if (swapped) return swapped
  const root = mkdtempSync(join(tmpdir(), 'fuminel-next-'))
  process.on('exit', () => rmSync(root, { recursive: true, force: true }))
  const old = current(server)
  mkdirSync(join(root, 'v', NEXT), { recursive: true })
  for (const name of readdirSync(join(server.dist, 'v', old))) {
    symlinkSync(join(server.dist, 'v', old, name), join(root, 'v', NEXT, name))
  }
  for (const name of ['fonts', 'boot.js']) symlinkSync(join(server.dist, name), join(root, name))
  writeFileSync(join(root, 'index.html'), readFileSync(join(server.dist, 'index.html'), 'utf8').replaceAll(old, NEXT))
  return (swapped = root)
}

export const checkVersion = async ({ check, server, SAMPLE }) => {
  /** 画面を開く。開き直しがあっても終わるまで待ち、主な枠の移りかわった数を数える。 */
  const load = async (context, { init, query = '' } = {}) => {
    const page = await context.newPage()
    await page.addInitScript(trackTimers)
    if (init) await page.addInitScript(init)
    const screen = new Screen(page)
    screen.navigations = 0
    page.on('framenavigated', (frame) => frame === page.mainFrame() && (screen.navigations += 1))
    await page.goto(`${server.url}/?check${query}&work=work`)
    return screen
  }
  const opened = async (screen) => {
    await screen.page.waitForFunction(() => window.fuminel && !document.getElementById('loading'), undefined, { timeout: 20_000 * slack })
    await screen.ready()
  }
  /** 案内が出て、そのあとしばらく、また開き直さないのを待つ。 */
  const told = async (screen) => {
    await screen.page.waitForFunction((text) => document.getElementById('status')?.textContent === text, MESSAGE, { timeout: 15_000 * slack })
    // 案内が出たあと、勝手に開き直さないこと。時間を置いて起きることが、もう残っていないところまで待つ
    await screen.idle('案内が出たあとも、時間を置いて起きることが残っている')
  }
  const lines = (server, from) => server.raw.slice(from).filter((name) => name.startsWith('v/'))
  const versionOf = (name) => name.split('/')[1]

  // 前に書いた文章を、ブラウザに残す。プログラムの控え（ブラウザの普通のキャッシュ）は消し、開くときに頼ませる
  const written = async (open, context) => {
    const writer = await open()
    await writer.paste(SAMPLE)
    await writer.saved()
    await writer.page.close()
    const blank = await context.newPage()
    await (await context.newCDPSession(blank)).send('Network.clearBrowserCache')
    await blank.close()
  }

  // 入口（boot.js、下の試験）と、版のフォルダの中（wasm）の2つだけ。ほかのファイルは、同じ頼み方・同じ入れ替わりの扱いで、頼む先の名前しか違わない（#287）
  for (const file of ['web_bg.wasm']) {
    await check(`配信の版：${file} を頼む前に版が入れ替わっても、自動で1回だけ開き直し、新しい版だけで開く。前に書いた文章が残っている`, async ({ open, context }) => {
      await written(open, context)
      const old = current(server)
      const root = later(server)
      server.reset()
      let at = null
      server.answer = (name) => {
        if (at === null && name === `v/${old}/${file}`) {
          at = server.raw.length
          server.root = root
        }
      }
      const screen = await load(context)
      await opened(screen)
      assert.notEqual(at, null, `${file} を頼んでいない`)
      assert.equal(screen.navigations, 2, '開き直しが1回ではない')
      assert.equal(await screen.text(), SAMPLE)
      // 最後に index.html を頼んだあとは、新しい版のものだけ
      const last = server.raw.lastIndexOf('index.html')
      const after = lines(server, last)
      assert.ok(after.length > 0 && after.every((name) => versionOf(name) === NEXT), `開き直したあとに前の版を頼んだ：${after}`)
      assert.equal(await screen.page.evaluate((key) => sessionStorage.getItem(key), KEY), NEXT)
      return `最後の index.html のあとに頼んだ ${after.length}個、すべて新しい版`
    }, { needs: ['clearCache'] })
  }

  await check('配信の版：index.html が読む boot.js の ?v= が、dist/boot.js の SHA-256 の頭16文字と同じ', async () => {
    const index = readFileSync(join(server.dist, 'index.html'), 'utf8')
    const hash = createHash('sha256').update(readFileSync(join(server.dist, 'boot.js'))).digest('hex').slice(0, 16)
    assert.match(index, new RegExp(`<script src="\\./boot\\.js\\?v=${hash}"`))
  })

  await check('配信の版：boot.js を頼んだ所で版が入れ替わっても、自動で1回だけ開き直し、新しい版だけで開く。前に書いた文章が残っている', async ({ open, context }) => {
    await written(open, context)
    const old = current(server)
    const root = later(server)
    server.reset()
    let at = null
    server.answer = (name) => {
      if (at === null && name === 'boot.js') {
        at = server.raw.length
        server.root = root
      }
    }
    const screen = await load(context)
    await opened(screen)
    assert.notEqual(at, null, 'boot.js を頼んでいない')
    assert.equal(screen.navigations, 2, '開き直しが1回ではない')
    assert.equal(await screen.text(), SAMPLE)
    const after = lines(server, server.raw.lastIndexOf('index.html'))
    assert.ok(after.length > 0 && after.every((name) => versionOf(name) === NEXT), `開き直したあとに前の版を頼んだ：${after}`)
    assert.equal(await screen.page.evaluate((key) => sessionStorage.getItem(key), KEY), NEXT)
    return `旧 ${old}、最後の index.html のあとに頼んだ ${after.length}個、すべて新しい版`
  }, { needs: ['clearCache'] })

  await check('配信の版：入れ替わっていないのに読めないときは、開き直さずに案内を出す。押して開き直しても、また案内を出す', async ({ context }) => {
    server.answer = (name) => (name.endsWith('/web.js') ? 404 : undefined)
    const screen = await load(context)
    await told(screen)
    assert.equal(await screen.page.isVisible('#retry'), true)
    assert.equal(screen.navigations, 1)
    assert.equal(await screen.page.evaluate((key) => sessionStorage.getItem(key), KEY), null)
    await screen.page.click('#retry')
    await told(screen)
    assert.equal(screen.navigations, 2)
  })

  await check('配信の版：画面を作る途中でプログラムが止まったときは、つながりの案内ではなく「画面が止まりました」を出す', async ({ context }) => {
    const source = readFileSync(join(server.dist, 'v', current(server), 'web.js'), 'utf8')
    const broken = source.replace(/export function start\(.*\{/, "$&\nthrow new WebAssembly.RuntimeError('unreachable')")
    assert.notEqual(broken, source)
    server.answer = (name) => (name.endsWith('/web.js') ? broken : undefined)
    const screen = await load(context)
    await screen.page.waitForSelector('#stopped', { state: 'visible', timeout: 15_000 * slack })
    assert.equal(await screen.page.locator('#loading').count(), 0)
    assert.equal(screen.navigations, 1)
  })

  await check('配信の版：開き直した先でも読めず、版がまた違うとき（行き来するとき）も、1回しか開き直さない', async ({ context }) => {
    const old = current(server)
    // index.html を、頼まれるたびに別の版の番号にして返す。どちらの版のプログラムも読めない
    let count = 0
    const index = readFileSync(join(server.dist, 'index.html'), 'utf8')
    server.answer = (name) => {
      if (name === 'index.html') return index.replaceAll(old, count++ % 2 === 0 ? NEXT : old)
      if (name.startsWith('v/')) return 404
    }
    const screen = await load(context)
    await told(screen)
    assert.equal(screen.navigations, 2, `開き直しが ${screen.navigations - 1}回`)
  })

  await check('配信の版：端末に残せない（sessionStorage が使えない）ブラウザでは、版が入れ替わっても自動では開き直さず、案内を出す', async ({ open, context }) => {
    await written(open, context)
    const old = current(server)
    const root = later(server)
    server.reset()
    server.answer = (name) => {
      if (name === `v/${old}/main.js`) server.root = root
    }
    const denied = () => {
      Object.defineProperty(window, 'sessionStorage', {
        get() {
          throw new DOMException('denied', 'SecurityError')
        },
      })
    }
    const screen = await load(context, { init: denied })
    await told(screen)
    assert.equal(screen.navigations, 1)
  }, { needs: ['clearCache'] })

  await check('配信の版：同じ版を2度目に開くとき、頼むのは index.html だけ（boot.js も v/ のファイルも頼まない）', async ({ context, open }) => {
    const first = await open()
    assert.ok(lines(server, 0).length >= 5, `1度目に頼んだ ${lines(server, 0)}`)
    await first.page.close()
    const asked = server.raw.length
    const again = await load(context)
    await opened(again)
    const now = server.raw.slice(asked)
    assert.deepEqual(lines(server, asked), [], '2度目にも v/ のファイルを頼んだ')
    assert.ok(now.includes('index.html'), `入口を頼んでいない：${now}`)
    assert.ok(!now.includes('boot.js'), `boot.js を頼んだ：${now}`)
    assert.equal(again.navigations, 1)
    return `1度目 ${lines(server, 0).length - lines(server, asked).length}個、2度目 0個（頼んだのは ${now.filter((name) => !name.startsWith('fonts/')).join('、')}）`
    // 本物のブラウザと同じに、ディスクに控えを置くブラウザで開く。無痕の窓の控えは小さく、プログラムが入らない
  }, {}, launch)
}
