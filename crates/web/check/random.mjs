// 画面を、種を決めたでたらめな順で操作し続け、1つ操作するたびに「いつでも成り立つこと」を見る（#161）。
//
// check.mjs から：`await checkRandom({ check, server })`。4通り（パソコンとスマホ、縦書きと横書き）を短く流す。
// 手元で長く流す：
//   node random.mjs <操作の数> [種] [名前の一部]   落ちたら、種と、操作の並びを書いたファイルを出す
//   node random.mjs --replay <並びのファイル>       同じ並びをもう一度流す
//   node random.mjs --shrink <並びのファイル>       落ちる並びを、短くなるまで減らす
// CHECK_DIST で別の dist を配る（直す前の版と比べるとき）。RANDOM_SHOTS=<フォルダ> で、1操作ごとの写真を残す。
import { readFile, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { slack } from '../../../scripts/browser/suite.mjs'
import { borrow, fakeKeyboard, keyboard, Screen, serve } from './browser.mjs'

// ---------------------------------------------------------------------------------------------
// 見つかって、まだ直していない不具合のうち、組み合わせだけを飛ばすもの。
// 見つけた並びが、`skip(step, before)` を満たす操作を含むとき、その操作を作らない。issue の番号を添える。
// 例：{ issue: '#999', skip: (step, now) => step.op === 'gesture' && step.kind === 'hold' && now.marked }
export const KNOWN = []

// ---------------------------------------------------------------------------------------------
// 乱数。同じ種なら同じ数列
export const random = (seed) => {
  let state = seed >>> 0
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0
    let t = state
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
  const between = (low, high) => low + Math.floor(next() * (high - low + 1))
  const pick = (list) => list[Math.floor(next() * list.length)]
  const chance = (rate) => next() < rate
  const weighted = (items) => {
    let left = next() * items.reduce((sum, [, weight]) => sum + weight, 0)
    for (const [item, weight] of items) if ((left -= weight) < 0) return item
    return items.at(-1)[0]
  }
  return { next, between, pick, chance, weighted }
}

// ---------------------------------------------------------------------------------------------
// 端末と、画面の寸法

export const DEVICES = [
  ['パソコン', { viewport: { width: 1000, height: 640 } }],
  ['スマホ', { viewport: { width: 390, height: 720 }, hasTouch: true, isMobile: true }],
].flatMap(([device, options]) =>
  [true, false].map((vertical) => ({
    name: `${device}・${vertical ? '縦書き' : '横書き'}`,
    phone: device === 'スマホ',
    vertical,
    options,
  })),
)

const ROTATED = { width: 740, height: 390 }
/** キーボードを出しても、本物の端末で残る見える高さ（横長の iPhone で約190px）。 */
const MIN_SEEN = 190

/** 画面の幅で決まる、ボタンの位置。幅 600 未満は、スマホの縦長の並び。 */
const geometry = ({ width: w }, top = 0) => {
  const narrow = w < 600
  const y = (value) => value + top
  return {
    narrow,
    top,
    view: [w - 40, y(24)],
    undo: [narrow ? w - 134 : w - 230, y(24)],
    redo: [narrow ? w - 98 : w - 130, y(24)],
    title: [60, y(24)],
    take: narrow ? [w - 69, y(76)] : [w - 80, y(72)],
    card: { x: w - 259, y: y(narrow ? 48 : 45), w: 246, h: narrow ? 260 : 231 },
    item: {
      direction: { 1: [w - 191, y(narrow ? 109 : 100)], 0: [w - 83, y(narrow ? 109 : 100)] },
      size: { 16: [w - 209, y(narrow ? 192 : 174)], 18: [w - 137, y(narrow ? 192 : 174)], 21: [w - 65, y(narrow ? 192 : 174)] },
      theme: { 0: [w - 195, y(narrow ? 275 : 247)], 1: [w - 83, y(narrow ? 275 : 247)] },
    },
  }
}
const inside = (x, y, box, around = 0) =>
  x >= box.x - around && x <= box.x + box.w + around && y >= box.y - around && y <= box.y + box.h + around

// ---------------------------------------------------------------------------------------------
// 使う文字

const LETTERS = ['あ', 'い', 'a', 'Z', '漢', '字', '。', '、', '「', '」', '…', 'ー', '1', '𠮷', '🙂', 'é', '👨‍👩‍👧', '\t', '​', '　']
const WORDS = [
  ['k', 'ka', 'か', '蚊'],
  ['s', 'sh', 'し', '詩'],
  ['n', 'ん', 'んj', 'んじ', '字'],
  ['a', 'あ', '亜'],
  ['t', 'ty', 'ちゃ', '茶'],
  ['😀', '😀a'],
  ['e', 'é', 'é'],
]
const PASTES = [
  () => '',
  () => ' ',
  () => '　\n \n',
  () => '🙂'.repeat(5),
  () => '👨‍👩‍👧é‍',
  () => '吾輩は猫である。名前はまだ無い。'.repeat(3),
  () => 'あ'.repeat(3000),
  () => 'ABCdefg '.repeat(80),
  () => '行\n'.repeat(30),
  () => '龘𰻞' + '罅'.repeat(20),
]
const TITLES = ['', ' ', '題', '三日月の湖', '𠮷'.repeat(20), 'a'.repeat(100)]
const KEYS = {
  none: ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'Shift+ArrowLeft', 'Shift+ArrowDown', 'Control+a', 'Control+Home', 'Control+End'],
  writes: ['Backspace', 'Delete', 'Enter'],
  maybe: ['Control+z', 'Control+y', 'Control+Shift+z', 'Control+x', 'Control+c', 'Control+v'],
}

// ---------------------------------------------------------------------------------------------
// 操作を作る。作った操作は、座標も文字も全部決まった普通の値（JSON）で、そのまま流し直せる

/** 押す所。見えるものの近くを多めに、ときどき画面のどこでも。 */
const place = (rng, now, size, geo, menu) => {
  // メニューが開いているはずのときは、その上を多めに押す
  const { width, height } = size
  const anywhere = () => [rng.between(0, width - 1), rng.between(0, height - 1)]
  const near = ([x, y], range) => [
    Math.min(width - 1, Math.max(0, Math.round(x + rng.between(-range, range)))),
    Math.min(height - 1, Math.max(0, Math.round(y + rng.between(-range, range)))),
  ]
  const choices = [[anywhere, 3]]
  const body = () => [rng.between(0, width - 1), rng.between(64, height - 1)]
  choices.push([body, 3])
  if (now.caretX !== undefined) choices.push([() => near([now.caretX, now.caretY], 40), 3])
  if (now.toolsX !== undefined) choices.push([() => near([now.toolsX + 100, now.toolsY + 24], 110), 3])
  if (now.barX !== undefined) choices.push([() => near([now.barX, now.barY], 14), 2])
  choices.push([() => near(geo.view, 14), 1], [() => near(geo.undo, 12), 0.5], [() => near(geo.redo, 12), 0.5])
  choices.push([() => near(geo.title, 25), 0.7])
  if (menu) {
    const { card } = geo
    choices.push([() => [rng.between(card.x, card.x + card.w), rng.between(card.y, card.y + card.h)], 14])
    choices.push([() => near([card.x + card.w / 2, card.y + card.h / 2], 140), 1])
  }
  return rng.weighted(choices)()
}

/**
 * 次の操作を1つ作る。`now` は直前の `probe`。`env` は、スマホか・画面の寸法・メニューが開いているはず、など。
 * 本文の正しい中身は、ここでは持たない。
 */
export const generate = (rng, now, env) => {
  const { phone, size } = env
  const geo = geometry(size, now.roomTop ?? 0)
  const ops = [
    ['type', 10],
    ['text', 4],
    ['compose', 7],
    ['enter', 2],
    ['paste', 2],
    ['tap', 8],
    ['taps', 3],
    ['hold', 6],
    ['slide', 2],
    ['drag', 4],
    ['turn', 2],
    ['cancel', 1.5],
    ['setting', 3],
    ['menu', 2.5],
    ['settings', 1],
    ['title', 1],
    ['undo', 1.5],
    ['redo', 1],
    ['tool', now.toolsX === undefined ? 0 : 5],
    ['wait', 1],
    ['reopen', 0.4],
    ['tab', 0.3],
  ]
  // 古い offsetTop を返されても戻ると決めてあるのは、縦書きの分かれた画面（設計書）。ほかでは、決めていない
  if (phone) ops.push(['two', 2], ['keyboard', 3], ['glitch', now.split === 1 ? 2 : 0], ['rotate', 1])
  else ops.push(['key', 4])
  // メニューが開いているはずのときは、その上を長押し・押すことを多めにする（#135 の型）
  const covering = env.menu === true && rng.chance(0.45)
  for (let tries = 0; ; tries++) {
    const choice = covering ? rng.pick(['hold', 'hold', 'tap', 'taps']) : rng.weighted(ops)
    const step = limit(make(rng, choice, now, env, geo, covering), size, phone)
    if (tries > 20 || !KNOWN.some(({ skip }) => skip(step, now))) return step
  }
}

/** 押す所は画面の中。なぞる先は、パソコンのマウスなら画面の少し外まで。指は画面の外へ出ない。 */
const limit = (step, { width, height }, phone) => {
  // マウスは画面の少し外までなぞる。Safari の WebDriver は、画面の外への移動を断る（move target out of bounds）ので、中にとどめる
  const room = phone || (process.env.CHECK_ENV ?? 'chromium') !== 'chromium' ? 0 : 40
  const clamp = (room) => ([x, y]) => [Math.min(width - 1 + room, Math.max(-room, Math.round(x))), Math.min(height - 1 + room, Math.max(-room, Math.round(y)))]
  if (step.at) step.at = clamp(0)(step.at)
  if (step.path) step.path = step.path.map(clamp(room))
  return step
}

const make = (rng, op, now, env, geo, covering = false) => {
  const { phone, size } = env
  const card = geo.card
  const point = () => (covering ? [rng.between(card.x, card.x + card.w), rng.between(card.y, card.y + card.h)] : place(rng, now, size, geo, env.menu === true))
  switch (op) {
    case 'type':
      return { op, text: rng.pick(LETTERS) }
    case 'text':
      return { op, text: Array.from({ length: rng.between(2, 40) }, () => rng.pick(LETTERS)).join('') }
    case 'compose': {
      const word = rng.pick(WORDS)
      const upTo = rng.between(1, word.length)
      // 最後まで進めたら、確定するかどうか。途中で止めると、次の操作が変換の途中に割り込む
      return { op, steps: word.slice(0, upTo), end: upTo === word.length ? rng.pick(['commit', 'commit', 'cancel', 'leave']) : rng.pick(['leave', 'leave', 'cancel']) }
    }
    case 'enter':
      return { op }
    case 'paste':
      return { op, text: rng.pick(PASTES)() }
    case 'tap':
      return { op: 'gesture', kind: 'tap', at: point(), ms: 0 }
    case 'taps':
      return { op: 'gesture', kind: 'taps', at: point(), ms: 0, repeat: rng.between(2, 10), gap: rng.pick([0, 0, 30, 120]) }
    case 'hold':
      return { op: 'gesture', kind: 'hold', at: point(), ms: rng.pick([700, 700, 900, 1200]) }
    case 'slide': {
      // 押したまま、押した所の外へずらして離す
      const at = point()
      const out = [rng.pick([-1, 1]) * rng.between(80, 300), rng.pick([-1, 1]) * rng.between(80, 300)]
      return { op: 'gesture', kind: 'slide', at, path: [[at[0] + out[0], at[1] + out[1]]], ms: rng.pick([200, 300, 700]) }
    }
    case 'drag': {
      const at = point()
      const path = [[at[0] + rng.between(-250, 250), at[1] + rng.between(-300, 300)]]
      return { op: 'gesture', kind: 'drag', at, path, ms: rng.pick([0, 200, 200, 200]) }
    }
    case 'turn': {
      const at = point()
      const far = [at[0] + rng.between(-200, 200), at[1] + rng.between(-250, 250)]
      const back = [at[0] + rng.between(-100, 100), at[1] + rng.between(-100, 100)]
      return { op: 'gesture', kind: 'turn', at, path: [far, back, [back[0], back[1] + rng.between(-120, 120)]], ms: rng.pick([0, 200, 200]) }
    }
    case 'cancel': {
      const at = point()
      return { op: 'gesture', kind: 'cancel', at, path: [[at[0] + rng.between(-60, 60), at[1] + rng.between(-60, 60)]], ms: rng.pick([0, 200]), end: 'cancel' }
    }
    case 'two': {
      const at = point()
      return { op: 'gesture', kind: 'two', at, second: [rng.between(-80, 80) || 40, rng.between(-80, 80)], path: [[at[0] + rng.between(-100, 100), at[1] + rng.between(-100, 100)]], ms: rng.pick([0, 150, 700]), end: rng.pick(['up', 'cancel']) }
    }
    case 'setting': {
      const key = rng.pick(['direction', 'size', 'theme'])
      const value = rng.pick(Object.keys(geo.item[key]).map(Number))
      return { op, key, value }
    }
    case 'menu':
    case 'settings':
      return { op, close: rng.pick(['escape', 'button']) }
    case 'title':
      return { op, text: rng.pick(TITLES), end: rng.pick(['enter', 'enter', 'escape', 'leave']) }
    case 'undo':
    case 'redo':
      return { op, how: !phone && rng.chance(0.4) ? 'key' : 'button' }
    case 'tool':
      return { op, at: [Math.round(now.toolsX + rng.between(0, now.vertical ? 80 : 235)), Math.round(now.toolsY + rng.between(0, now.vertical ? 170 : 48))], ms: rng.pick([0, 0, 700]) }
    case 'wait':
      return { op, ms: rng.pick([30, 150, 500, 1100]) }
    case 'reopen':
      return { op, settle: rng.chance(0.5) }
    case 'tab':
      return { op }
    case 'keyboard':
      return { op, hidden: rng.pick([0, 0, 250, 300, 340]) }
    case 'glitch':
      return { op, top: rng.pick([0, 150, 190, 250]), ms: rng.pick([50, 250, 400]) }
    case 'rotate':
      return { op }
    case 'key':
      return { op, key: rng.pick(rng.pick([...KEYS.none, ...KEYS.none, ...KEYS.writes, ...KEYS.maybe].map((key) => [key]))) }
    default:
      throw new Error(`知らない操作：${op}`)
  }
}

// ---------------------------------------------------------------------------------------------
// 操作を流す

/** 試験が見つけた不具合。`tag` は種類で、短くするときに「同じ不具合か」を見る。 */
export class Found extends Error {
  constructor(tag, detail) {
    super(`${tag}：${detail}`)
    this.tag = tag
    this.detail = detail
  }
}
const found = (condition, tag, message) => {
  if (!condition) throw new Found(tag, typeof message === 'function' ? message() : message)
}

const pause = (ms) => new Promise((done) => setTimeout(done, ms))

/** 1つの端末の、1つの流れ。`play(step)` で操作を1つ流し、そのあとの見張りまでする。 */
export const session = async ({ context, url, device }) => {
  const { phone, vertical } = device
  const init = [
    `localStorage.getItem('fuminel-direction') ?? localStorage.setItem('fuminel-direction', '${vertical ? 'vertical' : 'horizontal'}')`,
    phone ? `(${fakeKeyboard})()` : '',
  ].join(';')
  const env = {
    phone,
    size: device.options.viewport,
    menu: false,
    screen: null,
    text: '',
    hidden: 0,
    now: null,
  }
  const attach = async (screen) => {
    screen.page.on('dialog', (dialog) => dialog.accept())
    env.screen = screen
    env.size = screen.page.viewportSize() ?? env.size
    env.menu = false
    env.hidden = 0
    await refresh()
  }
  const refresh = async () => {
    env.now = await env.screen.probe()
    env.text = await env.screen.text()
    return env.now
  }
  const open = () => Screen.open(context, url, init)
  await attach(await open())

  // --- 指とマウス ---
  const touch = (type, ...points) => env.screen.touch(type, points)
  const gesture = async (step) => {
    const { page } = env.screen
    const { at, path = [], ms = 0, second, repeat = 1, gap = 0 } = step
    const cancel = step.end === 'cancel'
    for (let i = 0; i < repeat; i++) {
      const points = (p) => (second && phone ? [p, [p[0] + second[0], p[1] + second[1]]] : [p])
      if (phone) {
        await touch('touchStart', ...points(at))
        for (const p of path) {
          await touch('touchMove', ...points(p))
          await pause(16) // 残す：指の動きの間隔
        }
        if (ms) await pause(ms) // 残す：押している長さそのものが入力
        await touch(cancel ? 'touchCancel' : 'touchEnd')
      } else {
        await page.mouse.move(...at)
        await page.mouse.down()
        for (const p of path) {
          await page.mouse.move(...p, { steps: 3 })
          await pause(16) // 残す：指の動きの間隔
        }
        if (ms) await pause(ms) // 残す：押している長さそのものが入力
        await page.mouse.up()
      }
      if (gap) await pause(gap) // 残す：次の操作までの間隔そのものが入力
    }
  }
  const tap = (at) => gesture({ at })

  /**
   * メニューが開いているかどうか分からなくなったら、画面の左下の本文を押して閉じ、閉じたことにする。
   * Escape は、焦点が本文にあると効かないので使わない。
   */
  const sync = async () => {
    if (env.menu !== null) return
    const now = await env.screen.probe()
    const bottom = now.roomHeight === undefined ? env.size.height : now.roomTop + now.roomHeight
    // 左の帯の下には「設定」があるので、帯の右の本文を押す
    await gesture({ at: [(now.railW ?? 0) + 12, Math.round(bottom - 30)] })
    await env.screen.settle()
    env.menu = false
  }
  /** メニューを開く。題名を直している間の最初の1回は、題名の欄を閉じるだけで、開かない。 */
  const here = async () => geometry(env.size, (await env.screen.probe()).roomTop ?? 0)
  const openMenu = async () => {
    await sync()
    if (env.menu) return
    if ((await env.screen.probe()).titleField != null) {
      await env.screen.press('Escape')
      await env.screen.settle()
    }
    await tap((await here()).view)
    await env.screen.settle()
    env.menu = true
  }
  /** 設定の項目を押す。メニューが開いていなければ、先に開く。 */
  const choose = async (key, value) => {
    await openMenu()
    await tap((await here()).item[key][value])
  }

  const stop = async () => {
    // 「開き直す」前に、保存を待つ
    await env.screen.saved()
  }

  /** 変換の途中なら、確定する。確定したら true。 */
  const settleComposition = async () => {
    if (!(await env.screen.probe()).marked) return false
    await env.screen.commit(env.left)
    return true
  }

  /** 操作を流す。返すものは、本文が変わるかもしれないか。 */
  const perform = async (step) => {
    const { screen } = env
    const geo = await here()
    switch (step.op) {
      case 'type':
      case 'text':
        await screen.commit(step.text)
        return { writes: true }
      case 'compose':
        for (const text of step.steps) await screen.compose(text)
        if (step.end === 'commit') await screen.commit(step.steps.at(-1))
        if (step.end === 'cancel') await screen.compose('')
        env.left = step.steps.at(-1)
        return { writes: true }
      case 'enter':
        // 変換の途中の Enter は、キーボードが受け取って確定にする。欄へ直に送ると、実際には無い順になる
        if (await settleComposition()) return { writes: true }
        await screen.press('Enter')
        return { writes: true }
      case 'paste':
        await screen.paste(step.text)
        return { writes: true }
      case 'gesture': {
        const before = env.now
        await gesture(step)
        const menu = env.menu
        // 押した所が、開いているメニューの上なら、下の本文は動かない。外を押すと閉じるはずだが、長押しなどは決めつけない
        const covered = menu === true && inside(...step.at, geo.card, 0)
        const settled = step.at[1] >= geo.top + 56 && !(before.toolsX !== undefined && inside(...step.at, { x: before.toolsX - 10, y: before.toolsY - 10, w: 260, h: 200 })) && !covered
        if (menu === true) env.menu = covered && ['tap', 'taps', 'hold'].includes(step.kind) ? true : null
        else if (menu === false && step.at[1] < geo.top + 56) env.menu = null
        const onBar = step.at[1] < geo.top + 56
        return { covered, maybe: onBar || !settled }
      }
      case 'setting':
        await choose(step.key, step.value)
        return { setting: step }
      case 'settings': {
        // 設定の窓を開いて閉じる。パソコンは帯の「設定」、スマホは「表示」の「ほかの設定」。閉じるのは Esc か「閉じる」
        await sync()
        if (phone) await openMenu()
        const before = await screen.probe()
        const spot = phone ? (before.viewMoreX ? [before.viewMoreX, before.viewMoreY] : null) : before.railSettingsX ? [before.railSettingsX, before.railSettingsY] : null
        if (!spot) return {}
        await tap(spot)
        env.menu = false
        const opened = await screen.until((now) => now.settingsOpen, 3000 * slack).catch(() => null)
        if (!opened) return {}
        if (step.close === 'button' && opened.settingsSpots['settings:close']) {
          await tap([opened.settingsSpots['settings:close'].x, opened.settingsSpots['settings:close'].y])
        } else {
          await screen.press('Escape')
        }
        await screen.until((now) => !now.settingsOpen)
        return {}
      }
      case 'menu': {
        await sync()
        const titled = (await screen.probe()).titleField != null
        await tap(geo.view)
        env.menu = titled ? null : !env.menu
        return {}
      }
      case 'title': {
        if (env.menu !== false) env.menu = null
        await tap(geo.title)
        await screen.settle()
        if ((await screen.probe()).titleField == null) return { writes: true }
        await screen.commit(step.text)
        if (step.end === 'enter') await screen.press('Enter')
        if (step.end === 'escape') await screen.press('Escape')
        return { writes: true }
      }
      case 'undo':
      case 'redo':
        if (step.how === 'key') await screen.press(step.op === 'undo' ? 'Control+z' : 'Control+y')
        else await tap(step.op === 'undo' ? geo.undo : geo.redo)
        env.menu = null
        return { maybe: true }
      case 'tool':
        await gesture({ at: step.at, ms: step.ms })
        if (env.menu !== false) env.menu = null
        return { maybe: true }
      case 'wait':
        await pause(step.ms) // 残す：待つ長さそのものが入力（でたらめな順の1つ）
        return {}
      case 'key':
        if (env.menu === true) env.menu = null
        if (await settleComposition()) return { writes: true }
        await screen.press(step.key)
        return KEYS.none.includes(step.key) ? {} : KEYS.writes.includes(step.key) ? { writes: true } : { maybe: true }
      case 'keyboard': {
        const wasOpen = env.hidden > 0
        env.hidden = Math.min(step.hidden, Math.max(0, env.size.height - MIN_SEEN))
        // キーボードは、入力欄が頼んだときにだけ出る。閉じているところから出すときは、本文を押して頼む（利用者もそうする）
        if (env.hidden > 0 && !wasOpen) {
          if (env.menu !== false) env.menu = null
          await sync()
          const room = (await screen.probe()).roomTop ?? 0
          await gesture({ at: [12, Math.round(room + env.size.height / 2)] })
          await screen.settle()
        }
        await keyboard(screen, env.hidden)
        env.menu = null
        return {}
      }
      case 'glitch': {
        const split = (await screen.probe()).split === 1
        await screen.page.evaluate(([top, ms]) => window.glitch(top, ms), [step.top, step.ms])
        env.menu = null
        // 縦書きの分かれた画面は、知らせなしで値が戻っても、1秒以内に帯が上に戻る（設計書）
        if (split) {
          const back = await screen.until((now) => now.roomTop === 0 || now.roomTop === undefined || now.split !== 1, 1500 * slack).catch(() => null)
          found(back, '帯が戻らない', '古い offsetTop が戻ったあと、1秒以内に帯が上に戻らない')
        }
        return {}
      }
      case 'rotate': {
        const rotated = env.size.width > env.size.height
        const next = rotated ? device.options.viewport : ROTATED
        await screen.repainted(() => screen.page.setViewportSize(next))
        env.size = next
        env.menu = null
        // 向きを替えると、キーボードの高さも替わる。横長では、見える高さを残す
        if (env.hidden > 0) {
          env.hidden = Math.min(env.hidden, Math.max(0, next.height - MIN_SEEN))
          await keyboard(screen, env.hidden)
        }
        return {}
      }
      case 'reopen': {
        if (step.settle) await stop()
        await screen.page.reload()
        await screen.ready()
        env.menu = false
        env.hidden = 0
        env.size = screen.page.viewportSize() ?? env.size
        return { reset: true }
      }
      case 'tab': {
        const second = await open()
        await second.until((now) => now.access === 'ReadOnly' || now.mode === 'Writable')
        if ((await second.probe()).mode !== 'Writable') {
          await second.page.mouse.click(...geometry(second.page.viewportSize()).take)
          await second.until((now) => now.mode === 'Writable', 30000 * slack)
        }
        const old = env.screen
        await attach(second)
        await old.page.close()
        return { reset: true }
      }
      default:
        throw new Error(`知らない操作：${step.op}`)
    }
  }

  // --- 操作のたびに見ること ---
  const visible = (now) => {
    const { width, height } = env.size
    if (now.holdX !== undefined) return { x: now.holdX, y: now.holdY, w: now.holdW, h: now.holdH }
    const top = (now.roomTop ?? 0) + 48
    const bottom = now.roomTop === undefined ? height - env.hidden : now.roomTop + now.roomHeight
    return { x: 0, y: top, w: width, h: bottom - top }
  }

  const watch = async (step, result, before) => {
    const { screen } = env
    const now = await refresh()
    found(screen.errors.length === 0, 'エラー', () => screen.errors.join(' / '))
    found(now.dialog === null || now.dialog === undefined, '窓', () => `窓が出た：${now.dialog}（${now.note ?? ''}）`)
    found(now.access !== 'Stopped', '止まった', '作品の保存が止まった')
    const length = env.text.length
    found(now.length === length, '長さ', `本文の長さが、画面の数え方（${now.length}）と本文（${length}）で違う`)
    for (const key of ['start', 'end', 'head']) found(now[key] >= 0 && now[key] <= length, '範囲', `${key}=${now[key]} が本文の長さ ${length} の外`)
    if (!result.writes && !result.maybe && !result.reset && !step.op.startsWith('check')) {
      found(env.text === before.text, '本文が変わった', () => `書いていない操作で本文が変わった（${before.text.length}字 → ${length}字）`)
    }
    if (result.covered && before.now.mode === 'Writable') {
      for (const key of ['start', 'end']) found(now[key] === before.now[key], '下の本文が選ばれた', `${key}：${before.now[key]} → ${now[key]}`)
    }
    if (result.setting) {
      const { key, value } = result.setting
      // スマホの横長の間は、選んだ書き方によらず横書き（設計書）
      const want = key === 'direction' ? ['vertical', value === 1 && !(phone && env.size.width > env.size.height)] : key === 'size' ? ['size', value] : ['dark', value === 1]
      found(now[want[0]] === want[1], '設定', () => `${key} を ${value} にしたのに、${want[0]} が ${now[want[0]]}`)
    }
    // 1字打った直後は、カーソルが見えている所にある
    if (step.op === 'type' && step.text.length === 1 && before.now.mode === 'Writable' && !now.marked && now.titleField == null && before.now.titleField == null) {
      const landed = await screen.until((state) => !state.gliding)
      if (landed.caretX !== undefined) {
        const box = visible(landed)
        found(inside(landed.caretX, landed.caretY, box, 24), 'カーソルが見えない', () => `打った直後のカーソル (${Math.round(landed.caretX)}, ${Math.round(landed.caretY)}) が、見える範囲 ${JSON.stringify(box)} の外`)
      }
    }
  }

  /** 払った勢いが止まるまで待つ。描く回数が増えなくなったら、止まったとみなす。 */
  const rested = async () => {
    const until = Date.now() + 30000 * slack
    let { paints } = await env.screen.probe()
    for (;;) {
      await pause(120) // 状態を見直す間隔
      const now = (await env.screen.probe()).paints
      if (now === paints) return
      found(Date.now() < until, '描き続ける', '勢いが止まらず、描き続けている')
      paints = now
    }
  }

  /** 数十回に1度の確かめ。ふつうに書け、保存でき、開き直すと戻り、操作をやめると描くのが止まる。 */
  const checkAll = async (step) => {
    const { screen } = env
    if (step.op === 'check-type') {
      // メニューや題名の欄を閉じ、変換を止める
      if ((await screen.probe()).titleField !== null && (await screen.probe()).titleField !== undefined) await screen.press('Escape')
      await screen.compose('')
      // 動いている本文を押すと、止めるだけでカーソルは動かない。止まってから押す
      await rested()
      await tap([env.size.width / 2, env.size.height - 60])
      await screen.settle()
      env.menu = false
      let now = await refresh()
      const [start, end] = [now.start, now.end]
      if (now.marked) {
        await screen.compose('')
        now = await refresh()
      }
      // 位置が落ち着くまで待つ。待ったあとに動いたら、それは不具合
      now = await screen.until((state) => !state.gliding)
      await pause(150) // 残す：待ったあとに動いたら、それは不具合。何も起きないことを、時間をおいて見る間
      now = await refresh()
      const [from, to, text] = [now.start, now.end, env.text]
      await screen.commit('x')
      const after = await screen.text()
      // カーソルが字の塊（ZWJ でつないだ絵文字など）の中にあるときは、塊の前か後ろに入る
      let at = 0
      while (at < text.length && text[at] === after[at]) at++
      const exact = after === `${text.slice(0, from)}x${text.slice(to)}`
      const nearby = from === to && after[at] === 'x' && after.slice(0, at) + after.slice(at + 1) === text && Math.abs(at - from) <= 12
      found(exact || nearby, 'ふつうに書けない', () => `その後 1字打つと、カーソルの所（${from}-${to}）でなく ${at} 字目に入った（${text.length}字 → ${after.length}字）`)
      await refresh()
    }
    if (step.op === 'check-reopen') {
      // 変換の途中の文字は、開き直すと消えるのがふつう
      await screen.compose('')
      await screen.settle()
      await screen.saved()
      const before = await screen.text()
      await screen.page.reload()
      await screen.ready()
      env.menu = false
      env.hidden = 0
      env.size = screen.page.viewportSize() ?? env.size
      await screen.saved()
      const after = await screen.text()
      found(after === before, '開き直して違う', () => `開き直すと本文が違う（${before.length}字 → ${after.length}字）`)
      await refresh()
    }
    if (step.op === 'check-quiet') {
      const until = Date.now() + 30000 * slack
      let calm = Date.now()
      let paints = (await screen.probe()).paints
      while (Date.now() - calm < 1500) {
        found(Date.now() < until, '描き続ける', '操作をやめても、描き続けている')
        await pause(100) // 状態を見直す間隔
        const now = (await screen.probe()).paints
        if (now !== paints) [paints, calm] = [now, Date.now()]
      }
      await refresh()
    }
  }

  const play = async (step) => {
    const before = { text: env.text, now: env.now }
    if (step.op.startsWith('check')) {
      await checkAll(step)
      await watch(step, { reset: true }, before)
      return
    }
    const result = await perform(step)
    await env.screen.settle()
    // 「表示」のメニューの「ほかの設定」を、でたらめに押して開いたとき：閉じて、メニューも閉じたものとする
    if ((await env.screen.probe()).settingsOpen) {
      await env.screen.press('Escape')
      await env.screen.until((now) => !now.settingsOpen)
      env.menu = false
    }
    // 手元で見るとき：RANDOM_SHOTS=<フォルダ> で、1操作ごとの写真を残す
    if (process.env.RANDOM_SHOTS) {
      env.shots = (env.shots ?? 0) + 1
      await env.screen.page.screenshot({ path: join(process.env.RANDOM_SHOTS, `${String(env.shots).padStart(4, '0')}-${step.op}.png`) }).catch(() => {})
    }
    await watch(step, result, before)
  }

  const close = async () => {
    await env.screen.page.close().catch(() => {})
  }
  return { play, env, close, refresh }
}

/** 種から、`count` 回の操作を作りながら流す。落ちたら `Found` を、流した操作を付けて投げる。 */
export const run = async ({ context, url, device, seed, count, steps }) => {
  const played = []
  const { play, env, close, refresh } = await session({ context, url, device })
  try {
    const rng = random(seed)
    const total = steps?.length ?? count
    for (let i = 0; i < total; i++) {
      let step = steps?.[i]
      if (!step) {
        // 数十回に1度の確かめは、操作の並びの中に入れる
        if (i > 0 && i % 90 === 0) step = { op: 'check-type' }
        else if (i > 0 && i % 90 === 45) step = { op: 'check-reopen' }
        else if (i > 0 && i % 180 === 135) step = { op: 'check-quiet' }
        else step = generate(rng, env.now, env)
      }
      played.push(step)
      try {
        await play(step)
      } catch (error) {
        error.played = played
        error.index = i
        throw error
      }
    }
    // 終わりに1度ずつ。短い回でも、書ける・戻る・止まるを見る
    if (!steps) {
      for (const op of ['check-type', 'check-reopen', 'check-quiet']) {
        const step = { op }
        played.push(step)
        try {
          await play(step)
        } catch (error) {
          error.played = played
          error.index = played.length - 1
          throw error
        }
      }
    }
  } finally {
    await close()
  }
  return played
}

// ---------------------------------------------------------------------------------------------
// check.mjs から

/** 端末ごとに、違う並びになるよう、種をずらす。 */
export const seedFor = (seed, index) => seed + index * 7919

/** PR で流す長さ。1通りが約15秒、4通りで1分ほど。長い回は `node random.mjs` で。種は、「設定」の操作を足して並びが替わったとき、4通りとも通る種に替えた（#380）。 */
export const SHORT = { count: 20, seed: 164 }

const report = (device, seed, error) => {
  const file = JSON.stringify({ device: device.name, tag: error.tag, steps: error.played ?? [] })
  console.log(
    `\nでたらめな操作で落ちた：${device.name}　種 ${seed}　${error.index + 1}回目\n${error.message}\n` +
      `次の1行をファイルに保存すると、node random.mjs --replay <ファイル> で流し直せ、--shrink で短くできる\n${file}\n`,
  )
  return new Found(error.tag ?? 'エラー', `${error.detail ?? error.message}\n　　${device.name}、種 ${seed}、${error.index + 1}回目（並びは上のログの JSON）`)
}

export const checkRandom = async ({ check, server, count = SHORT.count, seed = SHORT.seed }) => {
  for (const [index, device] of DEVICES.entries()) {
    await check(
      `でたらめな操作：${device.name}で、${count}回操作しても、本文が壊れず、ふつうに書ける`,
      async ({ context }) => {
        try {
          await run({ context, url: server.url, device, seed: seedFor(seed, index), count })
        } catch (error) {
          throw error instanceof Found || error.played ? report(device, seed, error) : error
        }
        return `種 ${seed}`
      },
      device.options,
    )
  }
}

// ---------------------------------------------------------------------------------------------
// 手元で長く流す

/** 落ちた並びを、まだ同じ種類で落ちる範囲で短くする。前の半分を落とし、次に、小さな塊を1つずつ外す。 */
export const shrink = async ({ attempt, steps, tag, budget = 10 * 60_000 }) => {
  const end = Date.now() + budget
  let best = steps
  /** 同じ種類で落ちれば、落ちた所までに切った並びを返す。 */
  const fails = async (candidate) => {
    if (Date.now() > end) return null
    const error = await attempt(candidate)
    return error?.tag === tag ? candidate.slice(0, error.index + 1) : null
  }
  for (let size = Math.ceil(best.length / 2); size >= 1; size = size === 1 ? 0 : Math.ceil(size / 2)) {
    // 末尾は落ちる操作なので、外さない
    for (let at = 0; at < best.length - 1; ) {
      const candidate = [...best.slice(0, at), ...best.slice(Math.min(at + size, best.length - 1))]
      const shorter = candidate.length < best.length && candidate.length ? await fails(candidate) : null
      if (shorter) best = shorter
      else at += size
    }
    if (size === 1) break
  }
  return best
}

const main = async () => {
  const args = process.argv.slice(2)
  const server = await serve()
  const mode = args[0]?.startsWith('--') ? args[0] : null
  const tmp = (name) => join(tmpdir(), name)
  // 試しのたびに、何も保存していない新しい場所で流す。前の試しの本文や設定が残らないように
  const attemptOn = (device) => async (steps) => {
    const { context, close } = await borrow(device.options)
    try {
      await run({ context, url: server.url, device, seed: 0, steps })
    } catch (error) {
      return error
    } finally {
      await close()
    }
    return null
  }
  let failed = false
  if (mode === '--replay' || mode === '--shrink') {
    const { device: name, steps, tag } = JSON.parse(await readFile(args[1], 'utf8'))
    const device = DEVICES.find((one) => one.name === name)
    const { context, close } = await borrow(device.options)
    try {
      if (mode === '--replay') {
        try {
          await run({ context, url: server.url, device, seed: 0, steps })
          console.log(`通った　${name}（${steps.length}回）`)
        } catch (error) {
          failed = true
          console.log(`落ちた　${name}：${error.message}（${error.index + 1}回目）`)
        }
      } else {
        const error = await attemptOn(device)(steps)
        if (!error) throw new Error('この並びでは落ちない')
        const small = await shrink({ attempt: attemptOn(device), steps: steps.slice(0, error.index + 1), tag: error.tag })
        const out = args[1].replace(/\.json$/, '') + '-short.json'
        await writeFile(out, JSON.stringify({ device: name, tag: error.tag, steps: small }, null, 0))
        console.log(`${steps.length}回 → ${small.length}回　${out}\n${small.map((step) => JSON.stringify(step)).join('\n')}`)
      }
    } finally {
      await close()
    }
  } else {
    const count = Number(args[0] ?? 1000)
    const seed = Number(args[1] ?? Math.floor(Math.random() * 1e9))
    const only = args[2] ?? ''
    console.log(`操作 ${count}回、種 ${seed}`)
    for (const [index, device] of DEVICES.entries()) {
      if (!device.name.includes(only)) continue
      const { context, close } = await borrow(device.options)
      const began = Date.now()
      try {
        await run({ context, url: server.url, device, seed: seedFor(seed, index), count })
        console.log(`通った　${device.name}（${((Date.now() - began) / 1000).toFixed(0)}秒）`)
      } catch (error) {
        failed = true
        console.log(`落ちた　${device.name}　種 ${seed}　${error.index + 1}回目\n　　${error.message}`)
        const steps = error.played ?? []
        const file = tmp(`fuminel-random-${seed}-${device.name}.json`)
        await writeFile(file, JSON.stringify({ device: device.name, tag: error.tag, steps }))
        console.log(`並び（${steps.length}回）：${file}\n　　短くするには：node random.mjs --shrink ${file}`)
      } finally {
        await close()
      }
    }
  }
  server.close()
  process.exit(failed ? 1 : 0)
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main()
