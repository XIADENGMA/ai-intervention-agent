const assert = require('assert')
const fs = require('fs')
const http = require('http')
const Module = require('module')
const path = require('path')
const vscode = require('vscode')

const EXTENSION_ID = 'xiadengma.ai-intervention-agent'

// What the server puts on its event stream when the configuration file changes: a reason and a hint in
// English, written for the browser page ("reload the page"), whatever language anybody uses.
const SERVER_PAYLOAD = JSON.stringify({
  reason: 'config_file_modified',
  hint: 'Configuration file changed. Reload the page to see the latest values.'
})

function sleep(ms) {
  return new Promise(resolve => setTimeout(resolve, ms))
}

async function waitFor(predicate, message, timeoutMs = 5000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    if (predicate()) return
    await sleep(20)
  }
  assert.fail(typeof message === 'function' ? message() : message)
}

async function freePort() {
  const probe = http.createServer()
  await new Promise(resolve => probe.listen(0, '127.0.0.1', resolve))
  const { port } = probe.address()
  await new Promise(resolve => probe.close(resolve))
  return port
}

// A Web UI that answers what the host asks on start-up and keeps its event stream open, so that the test
// can put events on it.
class FakeWebUi {
  constructor(port) {
    this.port = port
    this.server = null
    this.streams = new Set()
  }

  get url() {
    return `http://127.0.0.1:${this.port}`
  }

  emit(event, data) {
    for (const res of this.streams) res.write(`event: ${event}\ndata: ${data}\n\n`)
  }

  async start() {
    const server = http.createServer((req, res) => {
      const url = new URL(req.url, 'http://127.0.0.1')
      res.on('error', () => {})
      if (url.pathname === '/api/events') {
        res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' })
        res.write(': connected\n\n')
        this.streams.add(res)
        req.on('close', () => this.streams.delete(res))
        return
      }
      res.writeHead(200, { 'Content-Type': 'application/json' })
      if (url.pathname === '/api/tasks') {
        res.end(JSON.stringify({ success: true, tasks: [], stats: { total: 0, pending: 0, active: 0, completed: 0 } }))
      } else if (url.pathname === '/api/get-notification-config') {
        res.end(JSON.stringify({ status: 'success', config: { enabled: false } }))
      } else {
        res.end('{}')
      }
    })
    await new Promise((resolve, reject) => {
      server.once('error', reject)
      server.listen(this.port, '127.0.0.1', () => {
        server.off('error', reject)
        resolve()
      })
    })
    this.server = server
  }

  async stop() {
    const server = this.server
    this.server = null
    if (!server) return
    for (const res of this.streams) res.destroy()
    this.streams.clear()
    await new Promise(resolve => {
      server.close(() => resolve())
      server.closeAllConnections()
    })
  }
}

// A second activation of the compiled dist/extension.js (the one VS Code activated cannot be activated
// again) with the VS Code surfaces it talks to replaced by recorders: setStatusBarMessage keeps what the
// host says and for how long, and the provider answers the language question the way the real one does,
// a moment later and through the callback the host gave it. What the server's language is, and whether
// the provider can find out, is set per test.
function freshHost(serverUrl, vscodeLanguage) {
  const ext = vscode.extensions.getExtension(EXTENSION_ID)
  assert.ok(ext, `Extension not found: ${EXTENSION_ID}`)
  const file = path.join(ext.extensionPath, 'dist', 'extension.js')
  const disposable = { dispose() {} }
  const host = { messages: [], serverLanguage: null, languageSyncFails: false, languageSyncs: 0 }

  class QuietProvider {
    constructor(...args) {
      // After the extension URI, the output channel, the server URL, the version and the visibility,
      // statistics and task-id callbacks comes the one the provider calls when it learns the language.
      this.onLanguageChanged = args[7]
    }

    dispatchNewTaskNotification() {
      return Promise.resolve()
    }

    syncServerLanguage() {
      host.languageSyncs += 1
      if (host.languageSyncFails) return Promise.reject(new Error('the server did not answer'))
      return sleep(25).then(() => {
        if (host.serverLanguage && typeof this.onLanguageChanged === 'function') {
          this.onLanguageChanged(host.serverLanguage)
        }
      })
    }

    updateServerUrl() {}

    onWindowFocusChanged() {}

    dispose() {}
  }

  const env = new Proxy(vscode.env, {
    get: (target, name) => (name === 'language' ? vscodeLanguage : Reflect.get(target, name))
  })
  const fakeVscode = {
    l10n: vscode.l10n,
    env,
    StatusBarAlignment: vscode.StatusBarAlignment,
    window: {
      state: { focused: true },
      createOutputChannel: () => ({
        name: 'host-config-changed-message',
        append() {},
        appendLine() {},
        clear() {},
        show() {},
        hide() {},
        dispose() {}
      }),
      createStatusBarItem: () => ({ text: '', tooltip: '', show() {}, hide() {}, dispose() {} }),
      onDidChangeWindowState: () => disposable,
      registerWebviewViewProvider: () => disposable,
      setStatusBarMessage: (text, timeout) => {
        host.messages.push({ text, timeout })
        return disposable
      }
    },
    workspace: {
      getConfiguration: () => ({
        get: (key, fallback) => (key === 'serverUrl' ? serverUrl : key === 'logLevel' ? 'error' : fallback)
      }),
      onDidChangeConfiguration: () => disposable
    },
    commands: {
      registerCommand: () => disposable,
      executeCommand: async () => undefined
    }
  }

  const mod = new Module(file, module)
  mod.filename = file
  mod.paths = Module._nodeModulePaths(path.dirname(file))
  const load = mod.require.bind(mod)
  mod.require = id =>
    id === 'vscode' ? fakeVscode : id === './webview' ? { WebviewProvider: QuietProvider } : load(id)
  mod._compile(fs.readFileSync(file, 'utf8'), file)

  const context = {
    subscriptions: [],
    extensionPath: ext.extensionPath,
    extensionUri: ext.extensionUri,
    extension: { packageJSON: { version: '0.0.0' } }
  }
  host.activate = () => mod.exports.activate(context)
  host.deactivate = () => mod.exports.deactivate()
  host.extensionPath = ext.extensionPath
  return host
}

function localeOf(extensionPath, name) {
  return JSON.parse(fs.readFileSync(path.join(extensionPath, 'locales', `${name}.json`), 'utf8'))
}

// Starts a host against a fake Web UI, waits until its event stream is open and its language has been
// asked for once (the host does that when the stream opens), and hands both to the scenario.
async function withOpenStream(vscodeLanguage, scenario, setUp = () => {}) {
  const web = new FakeWebUi(await freePort())
  await web.start()
  const host = freshHost(web.url, vscodeLanguage)
  setUp(host)
  try {
    await host.activate()
    await waitFor(() => web.streams.size > 0, 'the host never opened the event stream')
    await waitFor(() => host.languageSyncs >= 1, 'the host never asked for the language of the server')
    await scenario(host, web)
  } finally {
    host.deactivate()
    await web.stop()
  }
}

const SYNC = '$(sync) '

suite('Host: a changed configuration file is announced in the language of the host (R1077)', function () {
  this.timeout(30000)

  const cases = [
    ['en', 'en'],
    ['zh-CN', 'zh-cn'],
    ['zh-TW', 'zh-tw']
  ]

  for (const [name, vscodeLanguage] of cases) {
    test(`the status bar says in ${name} that the configuration file changed, for six seconds`, async () => {
      await withOpenStream(vscodeLanguage, async (host, web) => {
        const expected = localeOf(host.extensionPath, name).statusBar.configChanged
        assert.ok(
          typeof expected === 'string' && expected.length > 0,
          `locales/${name}.json has no statusBar.configChanged`
        )
        web.emit('config_changed', SERVER_PAYLOAD)
        await waitFor(() => host.messages.length >= 1, 'the host said nothing about the changed configuration file')
        // Nothing else follows from the same event.
        await sleep(150)
        assert.deepStrictEqual(host.messages, [{ text: `${SYNC}${expected}`, timeout: 6000 }])
        assert.ok(!host.messages[0].text.includes('Reload the page'), 'the hint written for the browser page is shown')
      })
    })
  }

  test('the three languages say it in three different ways', () => {
    const extensionPath = vscode.extensions.getExtension(EXTENSION_ID).extensionPath
    const said = cases.map(([name]) => localeOf(extensionPath, name).statusBar.configChanged)
    assert.strictEqual(new Set(said).size, 3, JSON.stringify(said))
    assert.ok(/[\u4e00-\u9fff]/.test(said[1]) && /[\u4e00-\u9fff]/.test(said[2]), 'a Chinese locale in English')
  })

  test('the hint the server sends is not what the status bar shows', async () => {
    await withOpenStream('zh-cn', async (host, web) => {
      web.emit('config_changed', JSON.stringify({ reason: 'config_file_modified', hint: 'A hint nobody translated' }))
      await waitFor(() => host.messages.length >= 1, 'the host said nothing about the changed configuration file')
      assert.ok(!host.messages[0].text.includes('A hint nobody translated'), JSON.stringify(host.messages))
      assert.ok(/[\u4e00-\u9fff]/.test(host.messages[0].text), JSON.stringify(host.messages))
    })
  })

  test('an event without a readable body is announced all the same', async () => {
    await withOpenStream('zh-tw', async (host, web) => {
      const expected = localeOf(host.extensionPath, 'zh-TW').statusBar.configChanged
      web.emit('config_changed', 'this is not json')
      await waitFor(() => host.messages.length >= 1, 'the host said nothing about the changed configuration file')
      assert.deepStrictEqual(host.messages, [{ text: `${SYNC}${expected}`, timeout: 6000 }])
    })
  })

  test('the message is in the language the change left the host with, not the one it had before', async () => {
    // VS Code is in English; the file now says zh-TW (the change that was announced is the language).
    await withOpenStream('en', async (host, web) => {
      const expected = localeOf(host.extensionPath, 'zh-TW').statusBar.configChanged
      const before = host.languageSyncs
      host.serverLanguage = 'zh-TW'
      web.emit('config_changed', SERVER_PAYLOAD)
      await waitFor(() => host.messages.length >= 1, 'the host said nothing about the changed configuration file')
      assert.ok(host.languageSyncs > before, 'the host did not ask for the language again after the change')
      assert.deepStrictEqual(host.messages, [{ text: `${SYNC}${expected}`, timeout: 6000 }])
    })
  })

  test('the message is shown when the language of the server cannot be found out', async () => {
    await withOpenStream('zh-cn', async (host, web) => {
      const expected = localeOf(host.extensionPath, 'zh-CN').statusBar.configChanged
      host.languageSyncFails = true
      web.emit('config_changed', SERVER_PAYLOAD)
      await waitFor(() => host.messages.length >= 1, 'the host said nothing when the language could not be found out')
      assert.deepStrictEqual(host.messages, [{ text: `${SYNC}${expected}`, timeout: 6000 }])
    })
  })

  test('every event is announced once', async () => {
    await withOpenStream('en', async (host, web) => {
      web.emit('config_changed', SERVER_PAYLOAD)
      await waitFor(() => host.messages.length >= 1, 'the first event was not announced')
      web.emit('config_changed', SERVER_PAYLOAD)
      await waitFor(() => host.messages.length >= 2, 'the second event was not announced')
      await sleep(150)
      assert.strictEqual(host.messages.length, 2, JSON.stringify(host.messages))
    })
  })
})
