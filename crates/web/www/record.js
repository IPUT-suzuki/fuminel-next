// アドレスに ?record を付けたときだけ、iPhone などで起きたことを書き留める。#130・#144 のように、実機でしか起きない不具合を、試験で同じ順に流すためのもの。
// 書き留めるのは、指・打鍵・入力・入力欄のフォーカスと inputmode・見えている範囲・クリップボードの頼みと答え・ページの出来事。新しいほうから LIMIT 件を残す。
// 本文・題名・クリップボードの中身・error.message は書かない。打った字は「字」とだけ書き、入力は字数だけにする。どこにも送らない。
// 左下の「記録をコピー」で文字として取り出す。コピーを断られたら、全部を選んだ窓を出す。ボタンと窓の上の操作は、記録せず、アプリにも届けない。

const LIMIT = 3000
const MOVE_GAP = 100
const VERSION = 1

const POINTERS = ['pointerdown', 'pointermove', 'pointerup', 'pointercancel']
const TOUCHES = ['touchstart', 'touchend', 'touchcancel']
const INPUTS = ['beforeinput', 'input', 'compositionstart', 'compositionupdate', 'compositionend']
// 記録はしないが、「どの出来事の処理の中だったか」と、ボタンと窓の上で止める対象には入れるもの
const OTHERS = [
  'touchmove', 'click', 'dblclick', 'contextmenu', 'mousedown', 'mouseup', 'mousemove', 'mouseover', 'mouseout',
  'pointerover', 'pointerout', 'wheel', 'keydown', 'keyup', 'keypress', 'focusin', 'focusout', 'paste', 'copy', 'cut',
]
const ALL = [...new Set([...POINTERS, ...TOUCHES, ...INPUTS, ...OTHERS])]

const number = (value) => (Number.isFinite(value) ? Math.round(value * 10) / 10 : null)
// 文字は数だけ。1つの字が2つに数えられないよう、コードポイントで数える
const count = (text) => (typeof text === 'string' ? [...text].length : 0)
// 決まった名前のキーだけ名前を残し、ほかは何の字か分からないよう「字」にする。キーボードによっては、打った単語がそのまま入るので、形では見分けない
const KEYS = new Set([
  'ArrowDown', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'Home', 'End', 'PageUp', 'PageDown', 'Enter', 'Tab', 'Escape', 'Backspace', 'Delete',
  'Shift', 'Control', 'Alt', 'Meta', 'CapsLock', 'Process', 'Unidentified', 'Dead', 'Convert', 'NonConvert', 'KanaMode', 'KanjiMode',
  'HiraganaKatakana', 'Hiragana', 'Katakana', 'ZenkakuHankaku', 'Zenkaku', 'Hankaku', 'Eisu', 'Alphanumeric',
])
const named = (key) => (KEYS.has(key) ? key : '字')
const kind = (error) => (typeof error?.name === 'string' && /^[A-Za-z]{1,40}$/.test(error.name) ? error.name : 'Error')
const tagOf = (node) => node?.tagName?.toLowerCase() ?? (node === document ? 'document' : 'window')

const browser = () => {
  const agent = navigator.userAgent
  const found = [
    [/EdgA?\/([\d.]+)/, 'Edge'],
    [/CriOS\/([\d.]+)/, 'Chrome'],
    [/FxiOS\/([\d.]+)/, 'Firefox'],
    [/Firefox\/([\d.]+)/, 'Firefox'],
    [/Chrome\/([\d.]+)/, 'Chrome'],
    [/Version\/([\d.]+).*Safari/, 'Safari'],
  ].find(([pattern]) => pattern.test(agent))
  return found ? `${found[1]} ${agent.match(found[0])[1]}` : '不明'
}
const direction = () => {
  try {
    return localStorage.getItem('fuminel-direction') ?? 'none'
  } catch {
    return 'none'
  }
}

const style = (element, values) => {
  for (const [name, value] of Object.entries(values)) element.style[name] = value
}

export const start = () => {
  const events = []
  let dropped = 0
  let startChars = null
  let app = null
  // 「記録をコピー」自身が呼ぶクリップボードは、記録しない
  let quiet = 0
  // 今、どの出来事の処理の中か。いちばん外側のもの
  let outer = ''
  let timer = 0

  const now = () => Math.round(performance.now())
  const add = (entry) => {
    events.push(entry)
    if (events.length > LIMIT) {
      events.shift()
      dropped++
    }
  }
  const log = (name, ...values) => add([now(), name, ...values])

  const header = {
    version: VERSION,
    browser: browser(),
    screen: [innerWidth, innerHeight],
    dpr: devicePixelRatio,
    direction: direction(),
  }
  const dump = () =>
    JSON.stringify({
      ...header,
      startChars,
      endChars: app ? app.text_length() : null,
      limit: LIMIT,
      dropped,
      // 間引いた動きは、離す直前に足すので、時刻の順に並べ直す
      events: events.map((entry, order) => [entry, order]).sort((a, b) => a[0][0] - b[0][0] || a[1] - b[1]).map(([entry]) => entry),
    })

  // --- ボタンと窓 ---
  const ui = document.createElement('div')
  ui.id = 'record-ui'
  const button = document.createElement('button')
  button.type = 'button'
  button.id = 'record-copy'
  button.textContent = '記録をコピー'
  style(button, {
    position: 'fixed',
    left: '0',
    bottom: '0',
    zIndex: '4',
    minWidth: '44px',
    minHeight: '44px',
    margin: '0',
    padding: '0 14px',
    border: '0',
    borderRadius: '0 8px 0 0',
    font: '13px/1.3 system-ui, sans-serif',
    color: '#fff',
    background: 'rgb(0 0 0 / 80%)',
    touchAction: 'manipulation',
    userSelect: 'none',
    webkitUserSelect: 'none',
    webkitTouchCallout: 'none',
  })
  ui.append(button)
  let panel = null
  let field = null
  let label = 0

  const place = () => {
    const seen = window.visualViewport
    const top = seen?.offsetTop ?? 0
    const height = seen?.height ?? innerHeight
    // キーボードに隠れないよう、見えている範囲の左下に置く
    button.style.bottom = `${Math.max(0, innerHeight - top - height)}px`
    if (panel) {
      panel.style.top = `${top + 8}px`
      panel.style.maxHeight = `${Math.max(120, height - 16)}px`
    }
  }

  const close = () => {
    panel?.remove()
    panel = null
    field = null
  }
  const show = (text) => {
    close()
    panel = document.createElement('div')
    panel.id = 'record-window'
    panel.setAttribute('role', 'dialog')
    panel.setAttribute('aria-label', '記録')
    style(panel, {
      position: 'fixed',
      left: '8px',
      right: '8px',
      maxWidth: '640px',
      zIndex: '4',
      overflow: 'auto',
      boxSizing: 'border-box',
      padding: '8px 10px',
      font: '13px/1.45 system-ui, sans-serif',
      color: '#fff',
      background: 'rgb(0 0 0 / 90%)',
      borderRadius: '8px',
    })
    const note = document.createElement('p')
    note.textContent = '自動でコピーできませんでした。下の文字を長押しして、「コピー」を選んでください。'
    note.style.cssText = 'margin: 0 0 6px; font-size: 13px'
    field = document.createElement('textarea')
    field.id = 'record-text'
    field.readOnly = true
    field.value = text
    field.rows = 8
    field.spellcheck = false
    style(field, { display: 'block', width: '100%', boxSizing: 'border-box', font: '16px/1.3 ui-monospace, monospace' })
    const closing = document.createElement('button')
    closing.type = 'button'
    closing.id = 'record-close'
    closing.textContent = '閉じる'
    style(closing, {
      display: 'block',
      minWidth: '88px',
      minHeight: '44px',
      margin: '8px 0 0 auto',
      font: '14px/1.3 system-ui, sans-serif',
    })
    panel.append(note, field, closing)
    ui.append(panel)
    place()
    // 呼び出しを待たず、選んだ状態にする。iPhone の標準のコピーは、選んだ字から出る
    field.focus()
    field.select()
    field.setSelectionRange(0, text.length)
  }

  const copied = () => {
    clearTimeout(label)
    button.textContent = 'コピーしました'
    label = setTimeout(() => (button.textContent = '記録をコピー'), 2000)
  }
  // 押された `click` の中で呼ぶ。ブラウザは、この中の頼みだけを、人が頼んだものと見なす
  const copy = () => {
    const text = dump()
    let asked
    quiet++
    try {
      asked = navigator.clipboard.writeText(text)
    } catch (error) {
      asked = Promise.reject(error)
    } finally {
      quiet--
    }
    Promise.resolve(asked).then(copied, () => show(text))
  }

  // --- 出来事 ---
  const inside = (node) => node instanceof Node && ui.contains(node)

  const moves = new Map()
  const pointer = (event) => {
    const id = event.pointerId
    const entry = [now(), event.type, id, event.pointerType, number(event.clientX), number(event.clientY)]
    if (event.type === 'pointermove') {
      const state = moves.get(id) ?? { last: -Infinity, pending: null }
      if (entry[0] - state.last >= MOVE_GAP) {
        add(entry)
        state.last = entry[0]
        state.pending = null
      } else {
        state.pending = entry
      }
      moves.set(id, state)
      return
    }
    // 離す直前の位置は、間引いたものでも残す
    const state = moves.get(id)
    if (state?.pending) add(state.pending)
    if (event.type === 'pointerdown') moves.set(id, { last: entry[0], pending: null })
    else moves.delete(id)
    add(entry)
  }

  const record = (event) => {
    const { type } = event
    if (POINTERS.includes(type)) return pointer(event)
    if (TOUCHES.includes(type)) {
      for (const touch of event.changedTouches) log(type, touch.identifier, 'touch', number(touch.clientX), number(touch.clientY))
      return
    }
    if (INPUTS.includes(type)) return log(type, event.inputType ?? '', count(event.data))
    if (type === 'click') return log(type, event.pointerId ?? 0, event.pointerType || '-', number(event.clientX), number(event.clientY))
    if (type === 'keydown' || type === 'keyup') return log(type, named(event.key))
    if (type === 'focusin' || type === 'focusout') {
      return log(type, tagOf(event.target), event.target?.getAttribute?.('inputmode') ?? '-')
    }
  }

  const heard = (event) => {
    if (inside(event.target)) {
      // ボタンと窓の上の操作は、記録せず、アプリにも届けない。ここで止めるので、ボタンの働きもここで行う。
      // アプリの聞き手が同じ window にあっても届かないよう、そのあとの聞き手も止める
      event.stopImmediatePropagation()
      if (event.type === 'mousedown' && event.target.closest?.('#record-copy')) {
        // 押しても、キーボードを出している入力欄から、焦点を奪わない
        event.preventDefault()
      }
      if (event.type === 'click') {
        if (event.target.closest?.('#record-copy')) copy()
        else if (event.target.closest?.('#record-close')) close()
      }
      if (event.type === 'keydown' && event.key === 'Escape') close()
      return
    }
    if (!outer) {
      outer = event.type
      clearTimeout(timer)
      timer = setTimeout(() => (outer = ''), 0)
    }
    record(event)
  }
  for (const type of ALL) {
    // 'mousedown' だけは、ボタンの上で preventDefault する
    addEventListener(type, heard, { capture: true, passive: type !== 'mousedown' })
    // 処理が終わったら、「どの出来事の中か」を戻す。止められて届かないときは、setTimeout で戻る
    addEventListener(type, () => {
      if (outer === type) outer = ''
    })
  }

  // --- 入力欄への頼み ---
  const setAttribute = Element.prototype.setAttribute
  Element.prototype.setAttribute = function (name, value) {
    if (String(name).toLowerCase() === 'inputmode' && !inside(this)) log('inputmode', String(value), outer)
    return setAttribute.call(this, name, value)
  }
  const removeAttribute = Element.prototype.removeAttribute
  Element.prototype.removeAttribute = function (name) {
    if (String(name).toLowerCase() === 'inputmode' && !inside(this)) log('inputmode', '-', outer)
    return removeAttribute.call(this, name)
  }
  const mode = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'inputMode')
  if (mode?.set) {
    Object.defineProperty(HTMLElement.prototype, 'inputMode', {
      ...mode,
      set(value) {
        if (!inside(this)) log('inputmode', String(value), outer)
        mode.set.call(this, value)
      },
    })
  }
  const focus = HTMLElement.prototype.focus
  HTMLElement.prototype.focus = function (options) {
    if (!inside(this)) log('focus()', tagOf(this), options?.preventScroll ? 1 : 0, outer)
    return focus.call(this, options)
  }
  const blur = HTMLElement.prototype.blur
  HTMLElement.prototype.blur = function () {
    if (!inside(this)) log('blur()', tagOf(this), outer)
    return blur.call(this)
  }

  // --- クリップボードへの頼みと答え ---
  const clipboard = navigator.clipboard
  const sizeOf = (method, args, answer) => {
    if (method === 'writeText') return count(args[0])
    if (method === 'readText') return count(answer)
    return Array.isArray(answer ?? args[0]) ? (answer ?? args[0]).length : 0
  }
  for (const method of ['writeText', 'write', 'readText', 'read']) {
    const original = clipboard?.[method]
    if (typeof original !== 'function') continue
    const wrapped = function (...args) {
      if (quiet) return original.apply(clipboard, args)
      const at = now()
      const began = performance.now()
      const context = outer
      const active = navigator.userActivation?.isActive ? 1 : 0
      const finish = (answer, error) =>
        add([at, 'clipboard', method, sizeOf(method, args, answer), context, active, Math.round(performance.now() - began), error ? kind(error) : 'ok'])
      let result
      try {
        result = original.apply(clipboard, args)
      } catch (error) {
        finish(undefined, error)
        throw error
      }
      return Promise.resolve(result).then(
        (answer) => (finish(answer), answer),
        (error) => {
          finish(undefined, error)
          throw error
        },
      )
    }
    try {
      Object.defineProperty(clipboard, method, { value: wrapped, configurable: true, writable: true })
    } catch {
      // 書き換えられないブラウザでは、この頼みは記録できない
    }
  }

  // --- 見えている範囲 ---
  const view = (name) => () => {
    const seen = window.visualViewport
    const canvas = document.querySelector('canvas')?.getBoundingClientRect()
    log(
      name,
      number(seen?.offsetTop),
      number(seen?.height),
      number(seen?.scale),
      number(innerHeight),
      number(scrollY),
      number(canvas?.top),
      number(canvas?.height),
    )
    place()
  }
  window.visualViewport?.addEventListener('resize', view('vv-resize'))
  window.visualViewport?.addEventListener('scroll', view('vv-scroll'))
  addEventListener('resize', view('resize'))
  addEventListener('orientationchange', view('orientation'))
  screen.orientation?.addEventListener?.('change', view('orientation'))

  // --- ページ ---
  document.addEventListener('visibilitychange', () => log('page', document.visibilityState))
  addEventListener('pagehide', (event) => log('page', event.persisted ? 'pagehide-cached' : 'pagehide'))
  addEventListener('pageshow', (event) => log('page', event.persisted ? 'pageshow-cached' : 'pageshow'))
  addEventListener('error', (event) => log('error', kind(event.error)))
  addEventListener('unhandledrejection', (event) => log('rejection', kind(event.reason)))

  document.body.append(ui)
  place()
  // iPhone は、見えている範囲の知らせが遅れたり抜けたりする。ボタンの位置は、0.5秒ごとにも合わせる
  setInterval(place, 500)
  if (new URLSearchParams(location.search).has('check')) window.fuminelRecord = dump

  return {
    // 書けるようになったとき。始めた時の字数は、ここで分かる。
    // 画面の処理の中から呼ばれるので、字数は処理が終わってから読む（中で読むと、画面が止まる）
    ready: (opened) => {
      app = opened
      log('page', 'ready')
      setTimeout(() => (startChars = opened.text_length()), 0)
    },
  }
}
