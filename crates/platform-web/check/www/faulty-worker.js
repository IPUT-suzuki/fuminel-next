// ときどき書けなくなる裏の処理。書き込みは、途中まで書いてから失敗する。
const channel = new BroadcastChannel('faults')
let rate = Number(new URL(location.href).searchParams.get('rate') ?? 0)
channel.onmessage = (event) => {
  if (event.data === 'die') throw new Error('試験のために止める')
  rate = event.data
}
const handle = FileSystemSyncAccessHandle.prototype
const { write, flush } = handle
handle.write = function (bytes, options) {
  const random = Math.random()
  if (random >= rate) return write.call(this, bytes, options)
  const part = write.call(this, bytes.slice(0, bytes.length / 2), options)
  if (random < rate / 2) return part
  throw new DOMException('試験の失敗', 'QuotaExceededError')
}
handle.flush = function () {
  if (Math.random() < rate) throw new DOMException('試験の失敗', 'InvalidStateError')
  return flush.call(this)
}
await import('./worker.js')
