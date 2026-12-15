// ときどき書けなくなる裏の処理。書き込みは、途中まで書いてから失敗する。
// `?wait=` で始めるのを遅らせ、`?garbage` で開いた中身を壊して渡す。
const query = new URL(location.href).searchParams
const channel = new BroadcastChannel('faults')
let rate = Number(query.get('rate') ?? 0)
let stuck = 0
channel.onmessage = (event) => {
  if (event.data === 'die') throw new Error('試験のために止める')
  if (event.data.stuck) stuck = event.data.stuck
  else rate = event.data
}
if (query.has('garbage')) {
  const post = self.postMessage.bind(self)
  self.postMessage = (message, transfer) => {
    if (message[0] === 'opened' && message[2]) message[2][0] ^= 0xff
    post(message, transfer)
  }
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
  // 次の1回だけ、ディスクが答えないまねをする
  const end = performance.now() + stuck
  while (performance.now() < end);
  stuck = 0
  if (Math.random() < rate) throw new DOMException('試験の失敗', 'InvalidStateError')
  return flush.call(this)
}
await new Promise((done) => setTimeout(done, Number(query.get('wait') ?? 0)))
await import('./worker.js')
