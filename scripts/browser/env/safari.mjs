// 本物の Safari（macOS）を、`safaridriver`（WebDriver）で動かす環境（#248）。
//
// Safari の WebDriver は、1台の機械で同時に1つの session しか持てず、session を閉じると保存した中身も消える。
// そこで `borrow` は session を作り直して何も保存していない状態にし、`launch` の「閉じて開き直す」は、
// 空のタブを1つ残して残りのタブを閉じることでまねる（ブラウザのプロセスは残る。プロセスまで止める確かめは #251）。
//
// 手元（Linux）で道具だけを確かめるときは、`CHECK_WEBDRIVER`（chromedriver などの実行ファイル）と
// `CHECK_WEBDRIVER_CAPS`（session の頼みの JSON）を渡すと、safaridriver の代わりにそれを使う。ブラウザの動きは確かめられない。
import { execFileSync, spawn } from 'node:child_process'
import { createServer } from 'node:net'
import { synthetic } from './synthetic.mjs'
import { webdriver } from './webdriver.mjs'
import { Driver } from './driver.mjs'

const APP = '/Applications/Safari.app'

const quiet = (command, args) => {
  try {
    execFileSync(command, args, { stdio: 'ignore' })
  } catch {
    // 無ければ、それでよい
  }
}

const freePort = () =>
  new Promise((resolve) => {
    const server = createServer().listen(0, '127.0.0.1', () => {
      const { port } = server.address()
      server.close(() => resolve(port))
    })
  })

const custom = process.env.CHECK_WEBDRIVER
const capabilities = () => (process.env.CHECK_WEBDRIVER_CAPS ? JSON.parse(process.env.CHECK_WEBDRIVER_CAPS) : { browserName: 'safari' })

export const safari = ({ scripts }) => {
  let child
  let base
  const stop = () => {
    child?.kill()
    child = undefined
  }
  process.on('exit', () => {
    stop()
    if (!custom) quiet('pkill', ['-x', 'Safari'])
  })

  /** 前の session が閉じずに残ると、次は「already paired with another WebDriver session」で開けない。残りを片付ける。 */
  const clean = () => {
    stop()
    if (custom) return
    quiet('pkill', ['-x', 'Safari'])
    quiet('pkill', ['-x', 'safaridriver'])
  }
  clean()

  const spawnDriver = async () => {
    const port = await freePort()
    base = `http://127.0.0.1:${port}`
    child = custom ? spawn(custom, [`--port=${port}`], { stdio: 'ignore' }) : spawn('safaridriver', ['-p', String(port)], { stdio: 'ignore' })
    child.on('error', (error) => {
      throw error
    })
    for (let tries = 0; tries < 100; tries++) {
      try {
        await fetch(`${base}/status`)
        return
      } catch {
        await new Promise((done) => setTimeout(done, 100))
      }
    }
    throw new Error('safaridriver が起きない')
  }

  /** 新しい session を作る。 */
  const start = async () => {
    for (let attempt = 0; ; attempt++) {
      if (!child) await spawnDriver()
      try {
        return await new Driver(base).start(capabilities())
      } catch (error) {
        // 前の session が残っていたら、片付けて1度だけやり直す
        if (attempt >= 2) throw error
        clean()
        await new Promise((done) => setTimeout(done, 2000))
      }
    }
  }

  // 画面は canvas に描くが、GPU の無い macOS の機械では、WebDriver の写真に写らない（診断：diag-safari.mjs）。手元の別のドライバーでは写る
  const wd = webdriver({ start, synthetic, scripts, paint: Boolean(custom) })
  const unsupported = (what) => () => {
    throw new Error(`未対応：${what}（試験の \`needs\` に書く）`)
  }
  return {
    ...wd,
    quit: async () => {
      await wd.quit()
      stop()
    },
    /** 使うブラウザの版。要約に書く。 */
    version: () => {
      if (custom) return `${custom}（手元の確かめ）`
      const version = execFileSync('defaults', ['read', `${APP}/Contents/Info`, 'CFBundleShortVersionString'], { encoding: 'utf8' }).trim()
      return `Safari ${version}`
    },
    launchScaled: unsupported('拡大率を変えて開く'),
    attach: () => {},
    compose: synthetic.compose,
    commit: synthetic.commit,
    touch: unsupported('指の出来事'),
    /** 合成した変換の試験は、結果にそうと分かるよう、要約に書く。 */
    notes: { 変換と文字: '合成（ページの中で composition と input の出来事を作って送る。ブラウザの変換の仕組みは通らない）' },
    /** 配る側が、`index.html` の頭に差し込む台本。 */
    webdriver: true,
  }
}
