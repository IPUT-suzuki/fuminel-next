// 読み込み中の画面から、選んだ明るさにする。はじめての端末では OS に合わせる。
{
  let theme
  try {
    theme = localStorage.getItem('fuminel-theme')
  } catch {
    // 端末に残せないブラウザでは、毎回 OS に合わせる
  }
  document.documentElement.dataset.theme = theme ?? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')
}
