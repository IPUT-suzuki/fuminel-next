// W3C WebDriver の窓口。`fetch` で safaridriver などへ直接頼む（#248）。

export class Driver {
  constructor(base) {
    this.base = base
    this.id = undefined
  }

  async call(method, path, body) {
    const response = await fetch(`${this.base}${path}`, {
      method,
      headers: { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    })
    const text = await response.text()
    let json
    try {
      json = JSON.parse(text)
    } catch {
      throw new Error(`WebDriver の答えが読めない：${method} ${path}（${response.status}）${text.slice(0, 200)}`)
    }
    const { value } = json
    if (value && typeof value === 'object' && typeof value.error === 'string') {
      const error = new Error(`${value.error}：${value.message}（${method} ${path}）`)
      error.code = value.error
      throw error
    }
    return value
  }

  /** この session への頼み。 */
  session(method, path, body) {
    return this.call(method, `/session/${this.id}${path}`, body)
  }

  async start(capabilities) {
    const value = await this.call('POST', '/session', { capabilities: { alwaysMatch: capabilities } })
    this.id = value.sessionId
    this.capabilities = value.capabilities
    await this.session('POST', '/timeouts', { script: 600_000, pageLoad: 120_000, implicit: 0 })
    return this
  }

  async end() {
    if (!this.id) return
    const id = this.id
    this.id = undefined
    await this.call('DELETE', `/session/${id}`).catch(() => {})
  }
}

