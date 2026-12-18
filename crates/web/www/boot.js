// 読み込み中の画面から、選んだ見た目と明るさにする。はじめての端末では、見た目は「余白」、明るさは OS に合わせる（「明るい」「暗い」を選んだときだけ、その明るさ）。
{
  let theme, look
  try {
    theme = localStorage.getItem('fuminel-theme')
    look = localStorage.getItem('fuminel-look')
  } catch {
    // 端末に残せないブラウザでは、毎回 OS に合わせる
  }
  document.documentElement.dataset.look = ['machine', 'morph', 'cursor', 'margin', 'dot'].includes(look) ? look : 'margin'
  document.documentElement.dataset.theme = theme === 'light' || theme === 'dark' ? theme : matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
}

// index.html だけが、毎回確かめて読まれる。このファイルは ?v=<中身の SHA-256 の頭16文字> 付きで読まれ、2回目からは通信しない（#128）。
// プログラムは版ごとのフォルダ（v/<番号>/）に置いてあり、1回の読み込みでは、index.html が指す1つの版だけを使う（#84）。
// 版の入れ替えの途中は、古い index.html が新しいこのファイルを読むことがある。data-version だけから版を読み、#loading・#status・#retry だけを使うこと
{
  performance.mark('fuminel:boot')
  const version = document.currentScript.dataset.version
  const find = (id) => document.getElementById(id)
  // 開き直したあとで、同じ番号へ続けて開き直さないための印。使えないブラウザでは、自動では開き直さない
  const KEY = 'fuminel-reopened'

  /** 今の index.html の版の番号。読めなければ `null`。キャッシュは使わない。 */
  const latest = async () => {
    try {
      const response = await fetch('./', { cache: 'no-store', signal: AbortSignal.timeout(10_000) })
      return response.ok ? (/data-version="([^"]*)"/.exec(await response.text())?.[1] ?? null) : null
    } catch {
      return null
    }
  }

  /** 版が入れ替わっていたら、画面を開き直す。開き直したときは `true`。 */
  const reopen = async () => {
    const next = await latest()
    if (next === null || next === version) return false
    try {
      if (sessionStorage.getItem(KEY) === next) return false
      sessionStorage.setItem(KEY, next)
    } catch {
      return false
    }
    location.reload()
    return true
  }

  const fail = async (error) => {
    // 読み込んだあとの失敗は、案内を出さない
    if (!find('loading')) throw error
    if (await reopen()) return
    find('status').textContent = '読み込めませんでした。つながりを確かめて、開き直してください。'
    find('retry').hidden = false
    find('retry').onclick = () => location.reload()
    // プログラムが止まったのなら、main.js の見張りが、この案内を「画面が止まりました」に替える
    throw error
  }

  // main.js は画面の部品を引くので、HTML を読み終えてから始める。main.js は index.html の modulepreload で先に読み始めている
  const loaded = document.readyState === 'loading' ? new Promise((resolve) => document.addEventListener('DOMContentLoaded', resolve, { once: true })) : Promise.resolve()
  loaded.then(() => import(`./v/${version}/main.js`)).catch(fail)
}
