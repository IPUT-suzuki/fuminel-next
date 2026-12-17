// 変換の途中の文字と、確定する文字を、ページの中で出来事を作って送る（#248）。
//
// Chromium は CDP（`Input.imeSetComposition`・`Input.insertText`）で、ブラウザの変換の仕組みそのものを動かせる。
// WebDriver にはそれが無いので、ブラウザが変換のとき起こす出来事を、ページの中で順に作って送る。
// アプリの受け口（写しの gpui の `events.rs`）は `event.data` を読み、`isTrusted` を見ていないので、この出来事でもアプリの処理を通る。
// ただし、ブラウザの中の変換の仕組みは通らないので、CDP より弱い確かめである。結果にそうと分かるよう、環境の名前に「合成」と書く。

/** 変換の途中の文字を入れる。空なら、変換を取り消す。 */
function compose(text) {
  const field = ['TEXTAREA', 'INPUT'].includes(document.activeElement?.tagName) ? document.activeElement : document.querySelector('textarea')
  if (!field) throw new Error(`入力欄が無い：${location.href}、${document.readyState}、${document.body?.innerText.slice(0, 120)}`)
  const state = (window.__ime ??= { composing: false, start: 0, end: 0 })
  const input = (type, init) =>
    field.dispatchEvent(new InputEvent(type, { bubbles: true, cancelable: type === 'beforeinput', composed: true, ...init }))
  const composition = (type, data) => field.dispatchEvent(new CompositionEvent(type, { bubbles: true, composed: true, data }))
  // 別の入力欄に替わっていたり、入力欄から焦点が外れていたら、前の変換は終わっている（ブラウザは、外れたときにその字で確定する）
  if (state.composing && (state.field !== field || document.activeElement !== field)) state.composing = false
  if (!state.composing) {
    state.composing = true
    state.field = field
    state.text = ''
    state.start = field.selectionStart
    state.end = field.selectionEnd
    composition('compositionstart', '')
    // ブラウザは、変換の途中に入力欄が外れると、その字で確定して変換を終える
    field.addEventListener(
      'blur',
      () => {
        if (!state.composing || state.field !== field) return
        state.composing = false
        field.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, composed: true, data: state.text }))
      },
      { once: true },
    )
  }
  if (text === '') {
    // 取り消す：途中の文字を消して、変換を終える
    input('beforeinput', { data: null, inputType: 'deleteCompositionText', isComposing: true })
    field.setRangeText('', state.start, state.end, 'end')
    state.end = state.start
    composition('compositionupdate', '')
    input('input', { data: null, inputType: 'deleteCompositionText', isComposing: true })
    state.composing = false
    composition('compositionend', '')
    return
  }
  input('beforeinput', { data: text, inputType: 'insertCompositionText', isComposing: true })
  field.setRangeText(text, state.start, state.end, 'end')
  state.text = text
  state.end = state.start + text.length
  composition('compositionupdate', text)
  input('input', { data: text, inputType: 'insertCompositionText', isComposing: true })
}

/** 文字を入れる。変換の途中なら、その文字で確定する。 */
function commit(text) {
  const field = ['TEXTAREA', 'INPUT'].includes(document.activeElement?.tagName) ? document.activeElement : document.querySelector('textarea')
  if (!field) throw new Error(`入力欄が無い：${location.href}、${document.readyState}、${document.body?.innerText.slice(0, 120)}`)
  const state = (window.__ime ??= { composing: false, start: 0, end: 0 })
  const input = (type, init) =>
    field.dispatchEvent(new InputEvent(type, { bubbles: true, cancelable: type === 'beforeinput', composed: true, ...init }))
  if (state.composing && (state.field !== field || document.activeElement !== field)) state.composing = false
  if (state.composing) {
    input('beforeinput', { data: text, inputType: 'insertFromComposition', isComposing: true })
    field.setRangeText(text, state.start, state.end, 'end')
    state.composing = false
    field.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, composed: true, data: text }))
    input('input', { data: text, inputType: 'insertFromComposition', isComposing: false })
    return
  }
  const accepted = field.dispatchEvent(new InputEvent('beforeinput', { bubbles: true, cancelable: true, composed: true, data: text, inputType: 'insertText' }))
  if (!accepted) return
  field.setRangeText(text, field.selectionStart, field.selectionEnd, 'end')
  input('input', { data: text, inputType: 'insertText', isComposing: false })
}

/**
 * 貼り付けの出来事を送る。中身は、試験用のクリップボード（collect.mjs）のもの。
 * macOS の Safari で貼り付けのキーは Command+V で、Control+V は貼り付けにならない。試験は Control+V と書くので、ここで置き換える。
 */
function paste() {
  const field = ['TEXTAREA', 'INPUT'].includes(document.activeElement?.tagName) ? document.activeElement : document.querySelector('textarea')
  if (!field) throw new Error(`入力欄が無い：${location.href}、${document.readyState}、${document.body?.innerText.slice(0, 120)}`)
  const data = new DataTransfer()
  const text = window.__clipboard?.text ?? ''
  if (text) data.setData('text/plain', text)
  field.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
}

/** WebDriver のキーに無いもの（メニューキーなど）の、キーの出来事を送る。 */
function key([name, phases]) {
  const found = { ContextMenu: { code: 'ContextMenu', keyCode: 93 } }[name]
  const target = document.activeElement ?? document.body
  for (const type of phases) {
    const init = { key: name, code: found.code, keyCode: found.keyCode, which: found.keyCode, bubbles: true, cancelable: true, composed: true }
    target.dispatchEvent(new KeyboardEvent(type === 'down' ? 'keydown' : 'keyup', init))
  }
}

export const synthetic = {
  key: (page, name, phases) => page.evaluate(key, [name, phases]),
  paste: (page) => page.evaluate(paste),
  compose: (screen, text) => screen.page.evaluate(compose, text),
  commit: (screen, text) => screen.page.evaluate(commit, text),
}
