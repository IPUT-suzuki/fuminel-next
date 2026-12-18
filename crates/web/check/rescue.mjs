// 開き直しても同じ所で止まるとき、保存した文章を取り出せることを確かめる（#79）。check.mjs から呼ぶ。
//
// 必ず止まる作品は、init script で作る。本文に決まった言葉があり、保存も済んでいれば、`fuminel.crash()` を呼ぶ。
// 開き直すたびに同じ script が動くので、何度開いても止まる。
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { slack } from '../../../scripts/browser/suite.mjs'
import { eventually, steady } from './browser.mjs'
import { BLANK, choose, direction, ENVS, hand, toolSpot } from './misuse.mjs'

const WORD = 'ここで止まる'
/** 本文に WORD があり、保存も済んでいれば止まる。`no-crash` を立てると止まらない（「作品を開く」を確かめるとき）。 */
const CRASHING = `(() => {
  const timer = setInterval(() => {
    const app = window.fuminel
    try {
      if (sessionStorage.getItem('no-crash')) return
    } catch {}
    if (!app || !app.text()?.includes('${WORD}') || !JSON.parse(app.probe()).saved) return
    clearInterval(timer)
    app.crash()
  }, 30)
})()`
/** ブラウザが `localStorage` を使わせないまね。 */
const NO_STORAGE = `Object.defineProperty(window, 'localStorage', { get() { throw new DOMException('denied', 'SecurityError') } })`

const FIRST = ['画面が止まりました', '開き直すと、最後に保存した所から続けられます。止まる直前の数秒に書いた文章は、残っていないことがあります。']
const AGAIN = ['画面がまた止まりました', '開き直しても止まるときは、書いた文章を取り出せます。文章は、最後に保存した所まで、この端末に残っています。']
const COPIED = 'コピーしました。'
const REFUSED = 'コピーできませんでした。「ファイルに書き出す」を試してください。'
const WRITTEN = 'ファイルに書き出しました。'
const NOTE = 'ルビと傍点は、《　》を使った書き方で入っています。'

/** 空行・改行・絵文字・珍しい漢字を含む本文。「吾輩」にルビと傍点を付け、最後に WORD を足して止める。 */
const BODY = '　吾輩は猫である。\n吾輩は猫である。\n\n絵文字😀と👨‍👩‍👧と𠮷野家。\n最後の行。'
/** 上の本文の「吾輩」にルビ、「猫」に傍点を付けたとき、取り出される本文（カクヨムの書き方）。 */
const MARKED = BODY.replace('吾輩は猫', '｜吾輩《わがはい》は《《猫》》')
/** 取り出す文章：題名があれば、題名と空行のあとに本文、終わりに改行1つ。 */
const exported = (title, body) => `${title ? `${title}\n\n` : ''}${body}\n`

const timeout = 20_000 * slack
const envs = [ENVS[0], ENVS[2]]
const inline = (count) => count.toLocaleString('en-US')

export const checkRescue = async ({ check, server }) => {
  /** 指（スマホ）かマウス（パソコン）で、画面の部品の真ん中を押す。返事は待たない。 */
  const press = async (screen, env, selector) => {
    const box = await screen.page.locator(selector).boundingBox()
    assert.ok(box, `${selector} が見えない`)
    await hand(screen, env).tap(box.x + box.width / 2, box.y + box.height / 2)
  }
  const center = async (screen, selector) => {
    const box = await screen.page.locator(selector).boundingBox()
    return [box.x + box.width / 2, box.y + box.height / 2]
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
  /** 「開き直す」を押し、画面が作り直されるのを待つ。 */
  const reload = async (screen, env) => {
    await screen.page.evaluate(() => (window.before = true))
    await press(screen, env, '#reopen')
    await screen.page.waitForFunction(() => !window.before, undefined, { timeout })
  }
  const clipboard = async (screen) => {
    await screen.page.bringToFront()
    return screen.page.evaluate(() => navigator.clipboard.readText())
  }
  const result = (screen) => screen.page.textContent('#rescue-result')
  /** 端末に保存した全部のファイルの、名前・大きさ・更新時刻。 */
  const files = (screen) =>
    screen.page.evaluate(async () => {
      const out = []
      const walk = async (directory, path) => {
        for await (const [name, handle] of directory.entries()) {
          if (handle.kind === 'directory') await walk(handle, `${path}${name}/`)
          else {
            const file = await handle.getFile()
            out.push(`${path}${name} ${file.size} ${file.lastModified}`)
          }
        }
      }
      await walk(await navigator.storage.getDirectory(), '')
      return out.sort()
    })
  /** 書き出しのボタンを押して、できたファイルの名前と中身。 */
  const download = async (screen, env) => {
    const [saved] = await Promise.all([screen.page.waitForEvent('download', { timeout }), press(screen, env, '#rescue-save')])
    return { name: saved.suggestedFilename(), bytes: await readFile(await saved.path()) }
  }

  /** 最初の「吾輩」にルビ「わがはい」、最初の「猫」に傍点を付ける。指（スマホ）でも、道具は同じ所を押す。 */
  const markup = async (screen, env) => {
    const tap = hand(screen, env).tap
    await tap(...toolSpot(await choose(screen, env, true), env, 0))
    await screen.until((now) => now.toolsX !== undefined)
    await screen.commit('わがはい')
    await screen.press('Enter')
    assert.equal((await screen.probe()).marks, '吾輩《わがはい》')
    await screen.quiet(500)
    const next = env.vertical ? 'ArrowDown' : 'ArrowRight'
    await screen.press('Control+Home', ...Array(4).fill(next), `Shift+${next}`)
    await tap(...toolSpot(await screen.until((now) => now.toolsX !== undefined), env, 1))
    assert.equal((await screen.until((now) => now.marks.includes('《《'))).marks, '吾輩《わがはい》、《《猫》》')
    await screen.press('Escape')
  }

  /**
   * 作品を書き、止まる所まで進める。`stops` 回目の止まった窓で、取り出しの画面へ行く。
   * 返す `screen` は、止まった2度目の窓を開いている。`marked` なら、先に「吾輩」にルビと傍点を付ける。
   */
  const reach = async ({ open, env, title = '', body = BODY, init = '', before, window, marked = true }) => {
    const screen = await open(`${direction(env)};${init};${CRASHING}`)
    await screen.paste(body)
    if (title) {
      await screen.openWorkTitle(env.phone)
      await screen.commit(title)
      await screen.press('Enter')
      await screen.until((now) => !now.workRename)
      await screen.closeSide(env.phone)
      // スマホは、面を閉じても本文にフォーカスは戻らない。本文を押して書ける状態にする
      if (env.phone) await hand(screen, env).tap(...BLANK)
    }
    if (marked) await markup(screen, env)
    await screen.saved()
    const { count } = await screen.probe()
    await screen.press('Control+End')
    await before?.(screen)
    await screen.commit(WORD)
    const first = await stoppedWindow(screen)
    await window?.first?.(first, screen)
    await reload(screen, env)
    const second = await stoppedWindow(screen)
    await window?.second?.(second, screen)
    return { screen, expected: exported(title, (marked ? MARKED : body) + WORD), count: count + WORD.length, title }
  }
  /** 止まった窓から、取り出しの画面を開く。 */
  const take = async (screen, env) => {
    const mark = server.asked.length
    await press(screen, env, '#take-out')
    await screen.page.waitForSelector('#rescue:not([hidden])', { timeout })
    return mark
  }

  for (const env of envs) {
    await check(`止まったとき：開き直しても止まる作品から、「文章を取り出す」「全文をコピー」で、書いた文と同じ文章が取れる（ルビ・傍点・改行・絵文字）・${env.name}`, async ({ open }) => {
      const { screen, expected, count } = await reach({
        open,
        env,
        title: '霧笛',
        window: {
          first: (now) => {
            // 1度目は、今までの窓のまま
            assert.deepEqual([now.title, now.text, now.take, now.focus], [...FIRST, false, 'reopen'])
          },
          second: (now) => {
            assert.deepEqual([now.title, now.text, now.take, now.focus], [...AGAIN, true, 'reopen'])
          },
        },
      })
      const errors = screen.errors.length
      const mark = await take(screen, env)
      assert.equal(await screen.page.evaluate(() => location.search), '?check&work=work&rescue')
      assert.equal(await screen.page.locator('#loading').count(), 0)
      assert.equal(await screen.page.textContent('#rescue-title'), '文章を取り出す')
      assert.equal(await screen.page.textContent('#rescue-text'), `『霧笛』　全${inline(count)}字`)
      assert.equal(await screen.page.textContent('#rescue-note'), NOTE)
      assert.equal(await screen.page.isVisible('#rescue-note'), true)
      assert.equal(await result(screen), '')
      assert.equal(await screen.page.evaluate(() => document.activeElement?.id), 'rescue-copy')
      // 本文を描く部品は動かさず、本文のフォントも読まない
      assert.equal(await screen.page.locator('canvas').count(), 0)
      assert.deepEqual(server.asked.slice(mark).filter((name) => name.startsWith('fonts/')), [])
      await press(screen, env, '#rescue-copy')
      await screen.page.waitForFunction(() => document.getElementById('rescue-result').textContent !== '', undefined, { timeout })
      assert.equal(await result(screen), COPIED)
      assert.equal(await clipboard(screen), expected)
      assert.deepEqual(screen.errors.slice(errors), [])
      // 見ているのは、保存した文章だけ。ボタンの大きさは、指で押せる大きさ
      for (const id of ['rescue-copy', 'rescue-save', 'rescue-open']) {
        const box = await screen.page.locator(`#${id}`).boundingBox()
        assert.ok(box.height >= (env.phone ? 44 : 34) - 0.5, `${id} が低い（${box.height}）`)
      }
      return `全${count}字、${expected.length}字をコピー`
    }, env.options)

    // ファイルの中身は、押す道具で変わらない。パソコンだけ（#287）
    for (const [title, name] of env.phone ? [] : [['霧笛/の夜', '霧笛_の夜.txt'], ['', '無題の作品.txt']]) {
      await check(`止まったとき：「ファイルに書き出す」で、${title ? '題名に / があっても' : '題名が空でも'}、UTF-8（BOM なし）のファイルが取れる・${env.name}`, async ({ open }) => {
        const { screen, expected, count } = await reach({ open, env, title })
        await take(screen, env)
        assert.equal(await screen.page.textContent('#rescue-text'), `『${title || '無題の作品'}』　全${inline(count)}字`)
        const saved = await download(screen, env)
        assert.equal(saved.name, name)
        assert.equal(saved.bytes.toString('hex'), Buffer.from(expected, 'utf8').toString('hex'), '中身が、書いた文と違う')
        assert.notDeepEqual([...saved.bytes.subarray(0, 3)], [0xef, 0xbb, 0xbf], 'BOM がある')
        assert.equal(await result(screen), WRITTEN)
      }, env.options)
    }

    await check(`止まったとき：取り出しても、保存した記録は1つも増えず、「作品を開く」でふつうに開いて書ける・${env.name}`, async ({ open }) => {
      const { screen } = await reach({ open, env, title: '霧笛' })
      // 止まった画面の裏の処理が、本棚への写しを書き終えるまで待ってから、記録を控える
      await steady(() => files(screen), 1500, '本棚への写しが書き終わらない。保存先の中身')
      const before = await files(screen)
      await take(screen, env)
      await press(screen, env, '#rescue-copy')
      await screen.page.waitForFunction(() => document.getElementById('rescue-result').textContent !== '', undefined, { timeout })
      await download(screen, env)
      await wait(1500 * slack) // 残す：何も起きないことを、時間をおいて見る間。取り出すだけで、保存した記録が増えない・変わらないこと
      assert.deepEqual(await files(screen), before, '取り出すだけで、保存した記録が変わった')
      // 止まる仕掛けを外し、「作品を開く」でふつうに開く
      await screen.page.evaluate(() => sessionStorage.setItem('no-crash', '1'))
      await press(screen, env, '#rescue-open')
      await screen.page.waitForFunction(() => window.fuminel && !document.getElementById('loading'), undefined, { timeout })
      await screen.ready()
      assert.equal(await screen.page.evaluate(() => location.search), '?check&work=work')
      assert.equal(await screen.page.locator('#rescue:not([hidden])').count(), 0)
      assert.equal(await screen.text(), `${BODY}${WORD}`)
      await screen.press('Control+End')
      await screen.commit('続き')
      const shown = await screen.text()
      assert.equal(
        shown,
        `${BODY}${WORD}続き`,
        `「作品を開く」のあと、打った字が本文に入っていない（画面の文の終わり ${JSON.stringify(shown.slice(-8))}）：${JSON.stringify(
          await screen.page.evaluate(() => {
            const field = document.querySelector('textarea')
            return { active: document.activeElement?.tagName, focus: document.hasFocus(), selection: field && [field.selectionStart, field.selectionEnd], tail: field?.value.slice(-8), url: location.search, mode: window.fuminel?.probe && JSON.parse(window.fuminel.probe()).mode }
          }),
        )}`,
      )
      await screen.saved()
      await screen.page.reload()
      await screen.ready()
      assert.equal(await screen.text(), `${BODY}${WORD}続き`)
      assert.equal((await screen.probe()).title, '霧笛')
    }, {
      ...env.options,
      // 同じタブで別のページへ移ると、Safari は前のページを残し、前のページの書く権利が放されず、読むだけで開く（#281）
      known: { safari: { issue: '#281', like: /打った字が本文に入っていない[^\n]*"mode":"ReadOnly"/ } },
    })
  }

  await check('止まったとき：ファイル名は、使えない字を _ にし、40字で切り、題名が空なら「無題の作品」にする', async ({ open }) => {
    const screen = await open()
    const version = readdirSync(join(server.dist, 'v'))[0]
    const names = await screen.page.evaluate(async (version) => {
      const { fileName } = await import(`/v/${version}/rescue.js`)
      return ['a/b\\c:d*e?f"g<h>i|j', '霧笛\u0000の\u001f夜\u007f', 'あ'.repeat(50), '😀'.repeat(45), '', '   ', '.', ' 題 '].map(fileName)
    }, version)
    assert.deepEqual(names, [
      'a_b_c_d_e_f_g_h_i_j.txt',
      '霧笛_の_夜_.txt',
      `${'あ'.repeat(40)}.txt`,
      `${'😀'.repeat(40)}.txt`,
      '無題の作品.txt',
      '無題の作品.txt',
      '..txt',
      '題.txt',
    ])
  })

  // 続けて止まったかは、同じ作品が10分以内に止まったかで決まる
  const cases = [
    ['記録が無いとき', undefined, false],
    ['11分前の同じ作品の記録があるとき', { work: 'work', ago: 11 * 60_000 }, false],
    ['ほかの作品の記録があるとき', { work: 'other', ago: 1000 }, false],
    ['壊れた記録があるとき', 'こわれた', false],
    ['9分前の同じ作品の記録があるとき', { work: 'work', ago: 9 * 60_000 }, true],
  ]
  for (const [name, record, again] of cases) {
    await check(`止まったとき：${name}は、${again ? '「文章を取り出す」を出す' : '今までの窓を出し、「文章を取り出す」は出さない'}`, async ({ open }) => {
      const env = ENVS[0]
      const seed = (screen) =>
        screen.page.evaluate((record) => {
          if (record === undefined) return
          const value = typeof record === 'string' ? record : JSON.stringify({ work: record.work, at: Date.now() - record.ago })
          localStorage.setItem('fuminel-stopped', value)
        }, record)
      const screen = await open(`${direction(env)};${CRASHING}`)
      await screen.paste(BODY)
      await screen.saved()
      await screen.press('Control+End')
      await seed(screen)
      await screen.commit(WORD)
      const now = await stoppedWindow(screen)
      assert.deepEqual([now.title, now.text, now.take], [...(again ? AGAIN : FIRST), again])
      // 止まったことは、作品の名前と時刻で残す
      const kept = JSON.parse(await screen.page.evaluate(() => localStorage.getItem('fuminel-stopped')))
      assert.equal(kept.work, 'work')
      assert.ok(Math.abs(Date.now() - kept.at) < 60_000)
    })
  }

  await check('止まったとき：取り出しの画面のボタンを10回続けて押しても、コピーは正しく、ファイルは1つだけ出る。押したまま外へずらすと、何もしない', async ({ open }) => {
    const env = ENVS[0]
    const { screen, expected } = await reach({ open, env, title: '霧笛' })
    await take(screen, env)
    let downloads = 0
    screen.page.on('download', () => (downloads += 1))
    const mouse = hand(screen, env)
    // 押したまま外へずらして離す
    for (const id of ['rescue-copy', 'rescue-save']) {
      const [x, y] = await center(screen, `#${id}`)
      await screen.page.mouse.move(x, y)
      await screen.page.mouse.down()
      await screen.page.mouse.move(x, y + 200)
      await screen.page.mouse.up()
    }
    await wait(400) // 残す：何も起きないことを、時間をおいて見る間。押したまま外へずらして離しても、効かないこと
    assert.equal(await result(screen), '')
    assert.equal(downloads, 0)
    await mouse.mash(await center(screen, '#rescue-copy'), 10)
    await screen.page.waitForFunction(() => document.getElementById('rescue-result').textContent !== '', undefined, { timeout })
    await eventually(() => result(screen), (text) => text === COPIED, '10回押しても、「コピーしました」に替わらない')
    await eventually(() => clipboard(screen), (text) => text === expected, '10回押しても、クリップボードに取り出した文が入らない')
    await mouse.mash(await center(screen, '#rescue-save'), 10)
    await eventually(() => downloads, (count) => count >= 1, '10回押しても、ファイルができない')
    await wait(1500 * slack) // 残す：2つ目のファイルができないこと。時間が過ぎても増えないのを確かめる間
    assert.equal(downloads, 1, `ファイルが ${downloads}個できた`)
    assert.equal(await result(screen), WRITTEN)
    // そのあとも、ふつうに押せる
    await mouse.tap(...(await center(screen, '#rescue-copy')))
    await eventually(() => result(screen), (text) => text === COPIED, 'そのあとの押しで、「コピーしました」に替わらない')
  })

  for (const [name, refuse] of [
    ['コピーを断られたら', () => Object.defineProperty(navigator.clipboard, 'writeText', { value: () => Promise.reject(new DOMException('denied', 'NotAllowedError')) })],
    ['クリップボードが使えないブラウザでは', () => Object.defineProperty(navigator, 'clipboard', { value: undefined })],
  ]) {
    await check(`止まったとき：${name}、「ファイルに書き出す」を試すよう知らせ、書き出しはできる`, async ({ open }) => {
      const env = ENVS[0]
      const { screen, expected } = await reach({ open, env, title: '霧笛' })
      await take(screen, env)
      await screen.page.evaluate(refuse)
      await press(screen, env, '#rescue-copy')
      await screen.page.waitForFunction(() => document.getElementById('rescue-result').textContent !== '', undefined, { timeout })
      assert.equal(await result(screen), REFUSED)
      const saved = await download(screen, env)
      assert.equal(saved.bytes.toString('utf8'), expected)
      assert.equal(await result(screen), WRITTEN)
    })
  }

  await check('止まったとき：localStorage が使えないブラウザでは、1度目から「文章を取り出す」を出し、取り出せる', async ({ open }) => {
    const env = ENVS[0]
    const { screen, expected } = await reach({
      open,
      env,
      init: NO_STORAGE,
      window: { first: (now) => assert.deepEqual([now.title, now.take], [AGAIN[0], true]) },
    })
    await take(screen, env)
    await press(screen, env, '#rescue-copy')
    await screen.page.waitForFunction(() => document.getElementById('rescue-result').textContent !== '', undefined, { timeout })
    assert.equal(await clipboard(screen), expected)
  })

  await check('止まったとき：ほかのタブが書いている間でも取り出せ、書いているタブには何も起きない', async ({ open }) => {
    const env = ENVS[0]
    const writer = await open(direction(env))
    await writer.paste(`${BODY}${WORD}`)
    await writer.saved()
    // 読むだけで開いたタブが、同じ文章を見て止まる
    const screen = await open(`${direction(env)};${CRASHING}`)
    assert.equal((await stoppedWindow(screen)).title, FIRST[0])
    await reload(screen, env)
    assert.equal((await stoppedWindow(screen)).title, AGAIN[0])
    await take(screen, env)
    await press(screen, env, '#rescue-copy')
    await screen.page.waitForFunction(() => document.getElementById('rescue-result').textContent !== '', undefined, { timeout })
    assert.equal(await result(screen), COPIED)
    assert.equal(await clipboard(screen), exported('', `${BODY}${WORD}`))
    // 書いているタブは、書けるまま。取り出したことで、何も変わらない
    await writer.page.bringToFront()
    assert.equal((await writer.probe()).mode, 'Writable')
    await writer.commit('続き')
    await writer.saved()
    assert.equal(await writer.text(), `${BODY}${WORD}続き`)
    assert.deepEqual(writer.errors, [])
  })

  await check('止まったとき：20万字の作品でも取り出せる', async ({ open }) => {
    const env = ENVS[0]
    const body = '吾輩は猫である。'.repeat(25_000)
    const { screen, expected } = await reach({ open, env, title: '長い', body, marked: false })
    await take(screen, env)
    assert.match(await screen.page.textContent('#rescue-text'), /^『長い』　全200,0\d\d字$/)
    await press(screen, env, '#rescue-copy')
    await screen.page.waitForFunction(() => document.getElementById('rescue-result').textContent !== '', undefined, { timeout })
    assert.equal(await result(screen), COPIED)
    assert.equal((await clipboard(screen)).length, expected.length)
    const saved = await download(screen, env)
    assert.equal(saved.bytes.length, Buffer.byteLength(expected, 'utf8'))
  })
}
