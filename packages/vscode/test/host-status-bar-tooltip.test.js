const assert = require('assert')
const fs = require('fs')
const http = require('http')
const Module = require('module')
const path = require('path')
const vscode = require('vscode')

const EXTENSION_ID = 'xiadengma.ai-intervention-agent'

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

// A Web UI that only answers what the host asks for the status bar: one active and two pending
// tasks, nothing else. Its stream stays open and silent.
class FakeWebUi {
  constructor(port) {
    this.port = port
    this.server = null
    this.streams = new Set()
  }

  get url() {
    return `http://127.0.0.1:${this.port}`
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
        res.end(
          JSON.stringify({
            success: true,
            tasks: [],
            stats: { total: 3, pending: 2, active: 1, completed: 0 }
          })
        )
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

// A second activation of the compiled dist/extension.js (the one VS Code activated cannot be
// activated again), with the VS Code surfaces it talks to replaced by recorders. The status bar
// item keeps what the host writes into it; the language is the one this VS Code would report.
function freshHost(serverUrl, vscodeLanguage) {
  const ext = vscode.extensions.getExtension(EXTENSION_ID)
  assert.ok(ext, `Extension not found: ${EXTENSION_ID}`)
  const file = path.join(ext.extensionPath, 'dist', 'extension.js')
  const disposable = { dispose() {} }
  const host = { statusBar: null }

  class QuietProvider {
    dispatchNewTaskNotification() {
      return Promise.resolve()
    }

    syncServerLanguage() {
      return Promise.resolve()
    }

    updateServerUrl() {}

    onWindowFocusChanged() {}

    dispose() {}
  }

  const language = new Proxy(vscode.env, {
    get: (target, name) => (name === 'language' ? vscodeLanguage : Reflect.get(target, name))
  })
  const fakeVscode = {
    l10n: vscode.l10n,
    env: language,
    StatusBarAlignment: vscode.StatusBarAlignment,
    window: {
      state: { focused: true },
      createOutputChannel: () => ({
        name: 'host-status-bar-tooltip',
        append() {},
        appendLine() {},
        clear() {},
        show() {},
        hide() {},
        dispose() {}
      }),
      createStatusBarItem: () => {
        host.statusBar = { text: '', tooltip: '', show() {}, hide() {}, dispose() {} }
        return host.statusBar
      },
      onDidChangeWindowState: () => disposable,
      registerWebviewViewProvider: () => disposable,
      setStatusBarMessage: () => disposable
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

// What the tooltip says about the tasks is a sentence of the language of the window, like the rest of
// it: the labels of the three counts come from the locale file, not from the code. The punctuation
// that goes with a label is the language's own (R1068): a Chinese window keeps the full-width colon
// and brackets, English gets "Tasks: ..." and "(Connected)".
suite('Host: the status bar tooltip speaks the language of the window (R1055, R1068)', function () {
  this.timeout(30000)

  const cases = [
    ['en', 'en', { colon: ': ', open: ' (', close: ')' }],
    ['zh-CN', 'zh-cn', { colon: '：', open: '（', close: '）' }],
    ['zh-TW', 'zh-tw', { colon: '：', open: '（', close: '）' }]
  ]

  for (const [name, vscodeLanguage, punctuation] of cases) {
    test(`the counts of the tasks are labelled in ${name}`, async () => {
      const web = new FakeWebUi(await freePort())
      await web.start()
      const host = freshHost(web.url, vscodeLanguage)
      try {
        await host.activate()
        const status = localeOf(host.extensionPath, name).statusBar
        for (const key of ['active', 'pending', 'total']) {
          assert.ok(
            typeof status[key] === 'string' && status[key].length > 0,
            `locales/${name}.json has no statusBar.${key}`
          )
        }
        const tasksLine = `${status.tasks}${punctuation.colon}${status.active} 1  ${status.pending} 2  ${status.total} 3`
        // The first tooltip is written before the first answer and says nothing about the tasks.
        await waitFor(
          () => host.statusBar && host.statusBar.tooltip.split('\n').includes(tasksLine),
          () => `the tooltip never showed the counts: ${JSON.stringify(host.statusBar && host.statusBar.tooltip)}`
        )
        const lines = host.statusBar.tooltip.split('\n')
        assert.strictEqual(
          lines[0],
          `AI Intervention Agent${punctuation.open}${status.connected}${punctuation.close}`,
          `the first line of the tooltip is not the state in the punctuation of ${name}: ${JSON.stringify(lines)}`
        )
        assert.strictEqual(
          lines[1],
          tasksLine,
          `the tasks line of the tooltip is not made of the labels of ${name}: ${JSON.stringify(lines)}`
        )
        if (name === 'en') {
          assert.ok(!/[（）：]/.test(host.statusBar.tooltip), 'full-width punctuation in an English tooltip')
        } else {
          assert.ok(!/Active|Pending|Total/.test(host.statusBar.tooltip), 'English labels in a Chinese tooltip')
        }
      } finally {
        host.deactivate()
        await web.stop()
      }
    })

    test(`the reason of a failed poll is written in the punctuation of ${name}`, async () => {
      // Nothing listens on this port: the first poll is refused and the tooltip says why.
      const host = freshHost(`http://127.0.0.1:${await freePort()}`, vscodeLanguage)
      try {
        await host.activate()
        const status = localeOf(host.extensionPath, name).statusBar
        const reason = `${status.reason}${punctuation.colon}`
        await waitFor(
          () => host.statusBar && host.statusBar.tooltip.split('\n').some(line => line.startsWith(reason)),
          () => `the tooltip never gave a reason: ${JSON.stringify(host.statusBar && host.statusBar.tooltip)}`
        )
        const lines = host.statusBar.tooltip.split('\n')
        assert.strictEqual(
          lines[0],
          `AI Intervention Agent${punctuation.open}${status.disconnected}${punctuation.close}`,
          `the first line of the tooltip is not the state in the punctuation of ${name}: ${JSON.stringify(lines)}`
        )
        assert.strictEqual(lines[1], `${status.tasks}${punctuation.colon}--`, JSON.stringify(lines))
        if (name === 'en') {
          assert.ok(!/[（）：]/.test(host.statusBar.tooltip), 'full-width punctuation in an English tooltip')
        }
      } finally {
        host.deactivate()
      }
    })
  }
})
