// Playwright の Chromium。パソコンとスマホ（画面のまね）を動かす。
import { execFileSync } from 'node:child_process'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const OPTIONS = { viewport: { width: 900, height: 640 }, permissions: ['clipboard-read', 'clipboard-write'] }
const ARGS = [
  '--use-angle=swiftshader',
  '--enable-unsafe-swiftshader',
  '--disable-features=WebGPU',
  // https でも localhost でもないアドレス。名前を手元のサーバーに向けるだけで、外へは開かない
  '--host-resolver-rules=MAP insecure.test 127.0.0.1',
]

/** `playwright` は、試験の側が入れたもの（`import * as playwright from 'playwright'`）。 */
export const chromium = ({ chromium }) => {
  let shared
  /**
   * 1つのブラウザの中の、何も保存していない場所。閉じると、保存したものも消える。
   *
   * ブラウザを起動し直さないので、`launch` の半分の時間で済む。
   */
  const borrow = async (options) => {
    if (!shared?.isConnected()) shared = await chromium.launch({ channel: 'chromium', args: ARGS })
    const context = await shared.newContext({ ...OPTIONS, ...options })
    return { context, close: () => context.close() }
  }

  /** 保存したものがディスクに残るブラウザ。閉じて開き直せる。 */
  const launch = async ({ args = [], ...options } = {}) => {
    const path = await mkdtemp(join(process.env.PROFILE_DIR ?? tmpdir(), 'fuminel-web-'))
    const start = () =>
      chromium.launchPersistentContext(path, { channel: 'chromium', ...OPTIONS, ...options, args: [...ARGS, ...args] })
    let context = await start()
    /** ブラウザを閉じて、同じ端末で開き直す。 */
    const restart = async () => {
      await context.close()
      return (context = await start())
    }
    const close = async () => {
      await context.close()
      await rm(path, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
    }
    return { context, restart, close }
  }

  /**
   * 画面の拡大率を決めて開くブラウザ。
   *
   * Playwright の `deviceScaleFactor` は拡大率を装うだけで、canvas の実寸が変わらず、本物と違う崩れ方をする（#47）。
   * 途中で変えるには、ブラウザの拡大・縮小を使う。ページからは変えられないので、試験のときだけ拡張機能を入れる。
   */
  const launchScaled = async (scale) => {
    const extension = await mkdtemp(join(tmpdir(), 'fuminel-zoom-'))
    const manifest = { manifest_version: 3, name: 'zoom', version: '1', background: { service_worker: 'zoom.js' } }
    await writeFile(join(extension, 'manifest.json'), JSON.stringify(manifest))
    await writeFile(join(extension, 'zoom.js'), '')
    const { context, close } = await launch({
      viewport: null,
      args: [
        `--force-device-scale-factor=${scale}`,
        '--window-size=900,700',
        `--disable-extensions-except=${extension}`,
        `--load-extension=${extension}`,
      ],
    })
    const worker = context.serviceWorkers()[0] ?? (await context.waitForEvent('serviceworker'))
    const zoom = (rate) =>
      worker.evaluate(async (rate) => {
        for (const { id } of await chrome.tabs.query({})) await chrome.tabs.setZoom(id, rate)
      }, rate)
    return {
      context,
      zoom,
      close: async () => {
        await close()
        await rm(extension, { recursive: true, force: true })
      },
    }
  }

  return {
    /** 使うブラウザの版。要約に書く。 */
    version: () => execFileSync(chromium.executablePath(), ['--version'], { encoding: 'utf8' }).trim(),
    borrow,
    launch,
    launchScaled,
    /** 画面ごとに1度。CDP の窓口を開く。 */
    attach: async (screen, context) => {
      screen.cdp = await context.newCDPSession(screen.page)
      // `SLOW=6` で、6分の1の速さの端末をまねる。速い機械では出ない、描き直しの遅れを手元で見る
      if (process.env.SLOW) await screen.cdp.send('Emulation.setCPUThrottlingRate', { rate: Number(process.env.SLOW) })
    },
    /** 変換の途中の文字を入れる。 */
    compose: (screen, text) =>
      screen.cdp.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length }),
    /** 文字を入れる。変換の途中なら確定する。 */
    commit: (screen, text) => screen.cdp.send('Input.insertText', { text }),
    /** 指の出来事を1つ送る。`points` は `[x, y]` か `{ id, x, y }`。`timestamp` は秒。 */
    touch: (screen, type, points, { timestamp } = {}) =>
      screen.cdp.send('Input.dispatchTouchEvent', {
        type,
        touchPoints: points.map((point) => (Array.isArray(point) ? { x: point[0], y: point[1] } : point)),
        ...(timestamp === undefined ? {} : { timestamp }),
      }),
  }
}
