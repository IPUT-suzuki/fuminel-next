// 開き直しても止まるときに、保存した文章を取り出す画面（#79）。main.js が、アドレスに ?rescue があるときだけ読む。
// 本文を描く部品（gpui）は動かさず、Rust の側（rescue.rs）が読んだ文章を、コピーとファイルで渡す。

const find = (id) => document.getElementById(id)
const NAMELESS = '無題の作品'

/** ファイル名に使えない字を `_` にして、40字で切る。 */
export const fileName = (title) => {
  const safe = title.replace(/[/\\:*?"<>|\u0000-\u001f\u007f-\u009f]/g, '_').trim()
  return `${Array.from(safe).slice(0, 40).join('') || NAMELESS}.txt`
}

/** 今のアドレスから `rescue` を外したもの。ほかの指定は残す。 */
const withoutRescue = () => {
  const pairs = location.search.slice(1).split('&').filter((pair) => pair !== '' && pair.split('=')[0] !== 'rescue')
  return `${location.pathname}${pairs.length ? `?${pairs.join('&')}` : ''}${location.hash}`
}

export const show = (app, worker) => {
  const open = find('rescue-open')
  open.onclick = () => location.assign(withoutRescue())
  app.rescue(worker, (found) => {
    find('loading')?.remove()
    find('rescue').hidden = false
    if (found.text === undefined) return failed(found, open)
    const { title, count, text } = found
    find('rescue-text').textContent = `『${title || NAMELESS}』　全${count.toLocaleString('en-US')}字`
    find('rescue-note').hidden = !text.includes('《')
    const result = find('rescue-result')
    const say = (message) => (result.textContent = message)

    let copying = false
    find('rescue-copy').onclick = () => {
      if (copying) return
      copying = true
      // iPhone は、押した処理の中で頼まないと断る。間に待ちを入れない
      let written
      try {
        written = navigator.clipboard.writeText(text)
      } catch (error) {
        written = Promise.reject(error)
      }
      written
        .then(() => say('コピーしました。'))
        .catch(() => say('コピーできませんでした。「ファイルに書き出す」を試してください。'))
        .finally(() => (copying = false))
    }

    let saving = false
    find('rescue-save').onclick = () => {
      if (saving) return
      saving = true
      // 続けて押しても、ファイルは1つだけ書き出す
      setTimeout(() => (saving = false), 1000)
      const link = document.createElement('a')
      link.href = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }))
      link.download = fileName(title)
      document.body.append(link)
      link.click()
      link.remove()
      setTimeout(() => URL.revokeObjectURL(link.href), 60_000)
      say('ファイルに書き出しました。')
    }
    find('rescue-copy').focus()
  })
}

/** 保存を開けなかったとき。理由は、ふつうに開いたときの窓と同じ文で出す。 */
const failed = ({ heading, message }, open) => {
  find('rescue-title').textContent = heading
  find('rescue-text').textContent = message
  find('rescue-copy').hidden = true
  find('rescue-save').hidden = true
  open.textContent = '開き直す'
  open.classList.remove('outline')
  open.focus()
}
