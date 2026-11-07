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

class FakeWebUi {
  constructor(port) {
    this.port = port
    this.server = null
    this.tasks = []
    this.unavailable = false
    this.endStreamAtOnce = false
    this.holdEventsMs = 0
    this.holdTasksMs = 0
    this.holdFirstTasksMs = 0
    this.eventConnects = []
    this.taskRequests = []
    this.panelRequests = 0
    this.inFlight = 0
    this.maxInFlight = 0
    this.streams = new Set()
  }

  get url() {
    return `http://127.0.0.1:${this.port}`
  }

  addTask(id, status = 'pending') {
    this.tasks.push({ task_id: id, status, prompt: '' })
  }

  announce(id) {
    for (const res of this.streams) {
      res.write(`event: task_changed\ndata: ${JSON.stringify({ task_id: id, new_status: 'pending' })}\n\n`)
    }
  }

  async start() {
    const server = http.createServer((req, res) => this._handle(req, res))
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
    for (const res of this.streams) {
      try {
        res.destroy()
      } catch {
        // already gone
      }
    }
    this.streams.clear()
    await new Promise(resolve => {
      server.close(() => resolve())
      server.closeAllConnections()
    })
  }

  _handle(req, res) {
    const url = new URL(req.url, 'http://127.0.0.1')
    res.on('error', () => {})
    // The panel's page is a browser (Mozilla/5.0 ...); the host's own requests carry no such agent.
    // When the panel happens to be open in the test window, its page follows serverUrl too, and its
    // stream and polls are not the host's.
    if (/^Mozilla\//.test(String(req.headers['user-agent'] || ''))) {
      this.panelRequests += 1
      res.writeHead(503, { 'Content-Type': 'application/json' })
      res.end('{"success":false}')
      return
    }
    if (this.unavailable && url.pathname !== '/api/config') {
      if (url.pathname === '/api/events') this.eventConnects.push(Date.now())
      if (url.pathname === '/api/tasks') this.taskRequests.push({ at: Date.now(), endedAt: Date.now() })
      res.writeHead(503, { 'Content-Type': 'application/json' })
      res.end('{"success":false}')
      return
    }
    if (url.pathname === '/api/events') {
      const open = () => {
        this.eventConnects.push(Date.now())
        res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' })
        if (this.endStreamAtOnce) {
          res.end(': connected\n\n')
          return
        }
        res.write(': connected\n\n')
        this.streams.add(res)
        req.on('close', () => this.streams.delete(res))
      }
      if (this.holdEventsMs > 0) setTimeout(open, this.holdEventsMs)
      else open()
      return
    }
    if (url.pathname === '/api/tasks') {
      const record = { at: Date.now(), endedAt: 0 }
      this.taskRequests.push(record)
      this.inFlight += 1
      this.maxInFlight = Math.max(this.maxInFlight, this.inFlight)
      res.once('close', () => {
        this.inFlight -= 1
        record.endedAt = Date.now()
      })
      const answer = () => {
        if (res.destroyed) return
        const count = status => this.tasks.filter(task => task.status === status).length
        res.writeHead(200, { 'Content-Type': 'application/json' })
        res.end(
          JSON.stringify({
            success: true,
            tasks: this.tasks,
            stats: {
              total: this.tasks.length,
              pending: count('pending'),
              active: count('active'),
              completed: count('completed')
            }
          })
        )
      }
      const holdMs = this.taskRequests.length === 1 && this.holdFirstTasksMs > 0 ? this.holdFirstTasksMs : this.holdTasksMs
      if (holdMs > 0) setTimeout(answer, holdMs)
      else answer()
      return
    }
    if (url.pathname === '/api/config') {
      res.writeHead(200, { 'Content-Type': 'application/json' })
      res.end(JSON.stringify({ language: 'en' }))
      return
    }
    if (url.pathname === '/api/get-notification-config') {
      // The extension VS Code activated dispatches for real since R927; switched off here, it
      // shows no banner on the machine that runs the tests.
      res.writeHead(200, { 'Content-Type': 'application/json' })
      res.end(JSON.stringify({ status: 'success', config: { enabled: false } }))
      return
    }
    res.writeHead(404, { 'Content-Type': 'application/json' })
    res.end('{}')
  }
}

// The extension VS Code activated cannot be activated again, and what it dispatches goes to the
// real notification centre. A second activation of the same compiled dist/extension.js, with the
// VS Code surfaces it talks to replaced by recorders, shows what the host decides; its timers,
// fetch and http are the real ones of this extension host. Its panel starts as not shown (R927):
// showPanel / hidePanel play the panel reporting its visibility.
function freshHost(serverUrl) {
  const ext = vscode.extensions.getExtension(EXTENSION_ID)
  assert.ok(ext, `Extension not found: ${EXTENSION_ID}`)
  const file = path.join(ext.extensionPath, 'dist', 'extension.js')
  const host = { serverUrl, lines: [], dispatched: [], provider: null, configListeners: [] }
  const disposable = { dispose() {} }

  class RecordingProvider {
    constructor(_extensionUri, _outputChannel, url, _version, onVisibilityChanged, _onStats, onTaskIdsFromWebview) {
      this.url = url
      this.onVisibilityChanged = onVisibilityChanged
      this.onTaskIdsFromWebview = onTaskIdsFromWebview
      host.provider = this
    }

    dispatchNewTaskNotification(tasks) {
      host.dispatched.push(tasks.map(task => task.id))
      return Promise.resolve()
    }

    syncServerLanguage() {
      return Promise.resolve()
    }

    updateServerUrl(url) {
      this.url = url
    }

    onWindowFocusChanged() {}

    dispose() {}
  }

  const fakeVscode = {
    l10n: vscode.l10n,
    env: vscode.env,
    StatusBarAlignment: vscode.StatusBarAlignment,
    window: {
      state: { focused: true },
      createOutputChannel: () => ({
        name: 'host-first-question',
        append() {},
        appendLine: line => host.lines.push(line),
        clear() {},
        show() {},
        hide() {},
        dispose() {}
      }),
      createStatusBarItem: () => ({ text: '', tooltip: '', show() {}, hide() {}, dispose() {} }),
      onDidChangeWindowState: () => disposable,
      registerWebviewViewProvider: () => disposable,
      setStatusBarMessage: () => disposable
    },
    workspace: {
      getConfiguration: () => ({
        get: (key, fallback) => (key === 'serverUrl' ? host.serverUrl : key === 'logLevel' ? 'debug' : fallback)
      }),
      onDidChangeConfiguration: listener => {
        host.configListeners.push(listener)
        return disposable
      }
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
    id === 'vscode' ? fakeVscode : id === './webview' ? { WebviewProvider: RecordingProvider } : load(id)
  mod._compile(fs.readFileSync(file, 'utf8'), file)

  const context = {
    subscriptions: [],
    extensionPath: ext.extensionPath,
    extensionUri: ext.extensionUri,
    extension: { packageJSON: { version: '0.0.0' } }
  }
  host.activate = () => mod.exports.activate(context)
  host.deactivate = () => mod.exports.deactivate()
  host.hidePanel = () => host.provider.onVisibilityChanged(false)
  host.showPanel = () => host.provider.onVisibilityChanged(true)
  host.changeServerUrl = url => {
    host.serverUrl = url
    for (const listener of host.configListeners) {
      listener({ affectsConfiguration: key => key === 'ai-intervention-agent.serverUrl' })
    }
  }
  host.events = (name, from = 0) => host.lines.slice(from).filter(line => line.includes(`event=${name} `))
  host.failedAttempts = (from = 0) =>
    host.lines
      .slice(from)
      .filter(
        line => (line.includes('event=server.poll ') && line.includes('ok=false')) || line.includes('event=sse.disconnected ')
      )
  return host
}

async function withFreshHost(serverUrl, servers, body) {
  const host = freshHost(serverUrl)
  try {
    await host.activate()
    await body(host)
  } finally {
    host.deactivate()
    for (const server of servers) await server.stop()
  }
}

async function withServerUrl(url, body) {
  const ext = vscode.extensions.getExtension(EXTENSION_ID)
  assert.ok(ext, `Extension not found: ${EXTENSION_ID}`)
  const cfg = vscode.workspace.getConfiguration('ai-intervention-agent')
  const inspected = cfg.inspect('serverUrl')
  const previous = inspected ? inspected.globalValue : undefined
  await ext.activate()
  // A panel that is open in the test window makes the host poll at the pace of a visible panel;
  // closing the side bar disposes its page.
  await vscode.commands.executeCommand('workbench.action.closeSidebar')
  await sleep(300)
  try {
    await cfg.update('serverUrl', url, vscode.ConfigurationTarget.Global)
    await body()
  } finally {
    await cfg.update('serverUrl', previous, vscode.ConfigurationTarget.Global)
  }
}

function describeTraffic(web) {
  const first = web.eventConnects[0] || web.taskRequests.map(r => r.at)[0] || Date.now()
  return (
    `streams opened at ${web.eventConnects.map(at => at - first).join(', ')} ms; ` +
    `task list read at ${web.taskRequests.map(r => r.at - first).join(', ')} ms; ` +
    `requests from the panel's page: ${web.panelRequests}`
  )
}

suite('Host: the first question after the Web UI starts (R925, fresh activation)', function () {
  this.timeout(30000)

  test('a question asked while the Web UI was down is announced as soon as the Web UI answers', async () => {
    const web = new FakeWebUi(await freePort())
    await withFreshHost(web.url, [web], async host => {
      host.hidePanel()
      await waitFor(() => host.failedAttempts().length >= 1, 'the host never tried the address while nothing listened')
      web.addTask('first-question')
      await web.start()
      await waitFor(
        () => host.dispatched.length >= 1,
        () => `the first question was never announced (${describeTraffic(web)})`,
        4000
      )
      assert.deepStrictEqual(host.dispatched, [['first-question']])
      assert.ok(
        host.events('ext.tracking_initialized').some(line => line.includes('afterOutage=true')),
        'the log does not say that tracking started after an outage'
      )

      const reads = web.taskRequests.length
      web.announce('first-question')
      await waitFor(() => web.taskRequests.length > reads, 'the host did not read the list again after an event')
      await sleep(200)
      assert.deepStrictEqual(host.dispatched, [['first-question']], 'the same question was announced twice')
    })
  })

  test('a question that was already open while the Web UI was up at activation is not announced, the next one is', async () => {
    const web = new FakeWebUi(await freePort())
    web.addTask('already-open')
    await web.start()
    await withFreshHost(web.url, [web], async host => {
      host.hidePanel()
      await waitFor(
        () => host.events('ext.tracking_initialized').length >= 1 && web.streams.size >= 1,
        'the host never read the task list and opened its stream'
      )
      await sleep(300)
      assert.deepStrictEqual(host.dispatched, [], 'a task that was open before the host started was announced')
      assert.ok(
        !host.events('ext.tracking_initialized').some(line => line.includes('afterOutage=true')),
        'the log claims an outage that did not happen'
      )

      web.addTask('asked-later')
      web.announce('asked-later')
      await waitFor(() => host.dispatched.length >= 1, 'a question asked after the start was not announced', 3000)
      assert.deepStrictEqual(host.dispatched, [['asked-later']])
    })
  })

  test('a question that was already answered when the host first saw it is not announced, the next open one is (R1011)', async () => {
    const web = new FakeWebUi(await freePort())
    web.addTask('already-open')
    await web.start()
    await withFreshHost(web.url, [web], async host => {
      host.hidePanel()
      await waitFor(
        () => host.events('ext.tracking_initialized').length >= 1 && web.streams.size >= 1,
        'the host never read the task list and opened its stream'
      )

      const reads = web.taskRequests.length
      web.addTask('answered-elsewhere', 'completed')
      web.announce('answered-elsewhere')
      await waitFor(() => web.taskRequests.length > reads, 'the host did not read the list again after an event')
      await sleep(300)
      assert.deepStrictEqual(host.dispatched, [], 'a question that was already answered was announced')

      web.addTask('asked-later')
      web.announce('asked-later')
      await waitFor(() => host.dispatched.length >= 1, 'a question asked after that was not announced', 3000)
      assert.deepStrictEqual(host.dispatched, [['asked-later']])
    })
  })

  test('after an outage, finished tasks are not announced; open and active ones are', async () => {
    const web = new FakeWebUi(await freePort())
    await withFreshHost(web.url, [web], async host => {
      host.hidePanel()
      await waitFor(() => host.failedAttempts().length >= 1, 'the host never tried the address while nothing listened')
      web.addTask('open-question')
      web.addTask('answered-meanwhile', 'completed')
      web.addTask('being-answered', 'active')
      await web.start()
      await waitFor(
        () => host.dispatched.length >= 1,
        () => `nothing was announced (${describeTraffic(web)})`,
        4000
      )
      await sleep(200)
      assert.deepStrictEqual(host.dispatched, [['open-question', 'being-answered']])
    })
  })

  test('the panel in view still decides: after an outage the host stays quiet while it is visible', async () => {
    const web = new FakeWebUi(await freePort())
    await withFreshHost(web.url, [web], async host => {
      host.showPanel()
      await waitFor(() => host.failedAttempts().length >= 1, 'the host never tried the address while nothing listened')
      web.addTask('seen-in-panel')
      await web.start()
      await waitFor(
        () => host.events('ext.skip_dispatch_webview_visible').some(line => line.includes('seen-in-panel')),
        () => `the host never treated the question as new (${describeTraffic(web)})`,
        4000
      )
      assert.deepStrictEqual(host.dispatched, [], 'the host announced a task while the panel was in view')

      host.hidePanel()
      web.addTask('asked-while-hidden')
      web.announce('asked-while-hidden')
      await waitFor(() => host.dispatched.length >= 1, 'a question asked with the panel hidden was not announced', 3000)
      assert.deepStrictEqual(host.dispatched, [['asked-while-hidden']])
    })
  })

  test('a panel that was never opened in the window does not keep the host quiet (R927)', async () => {
    const web = new FakeWebUi(await freePort())
    await withFreshHost(web.url, [web], async host => {
      await waitFor(() => host.failedAttempts().length >= 1, 'the host never tried the address while nothing listened')
      web.addTask('first-without-the-panel')
      await web.start()
      await waitFor(
        () => host.dispatched.length >= 1,
        () => `the first question was never announced (${describeTraffic(web)})`,
        4000
      )
      web.addTask('later-without-the-panel')
      web.announce('later-without-the-panel')
      await waitFor(() => host.dispatched.length >= 2, 'a later question was not announced', 3000)
      assert.deepStrictEqual(host.dispatched, [['first-without-the-panel'], ['later-without-the-panel']])
      assert.deepStrictEqual(host.events('ext.skip_dispatch_webview_visible'), [])
    })
  })

  test('a serverUrl change starts over: a new address that answers at once is read as it stands', async () => {
    const down = new FakeWebUi(await freePort())
    const web = new FakeWebUi(await freePort())
    web.addTask('open-at-new-address')
    await web.start()
    await withFreshHost(down.url, [down, web], async host => {
      host.hidePanel()
      await waitFor(() => host.failedAttempts().length >= 1, 'the host never tried the first address')
      host.changeServerUrl(web.url)
      await waitFor(
        () => host.events('ext.tracking_initialized').length >= 1 && web.streams.size >= 1,
        'the host never read the new address'
      )
      await sleep(300)
      assert.deepStrictEqual(
        host.dispatched,
        [],
        'the outage of the old address made the open task of the new one count as new'
      )

      web.addTask('asked-later')
      web.announce('asked-later')
      await waitFor(() => host.dispatched.length >= 1, 'a question asked after the change was not announced', 3000)
      assert.deepStrictEqual(host.dispatched, [['asked-later']])
    })
  })

  test('a serverUrl change to an address that is down: its first answer announces what is open there', async () => {
    const first = new FakeWebUi(await freePort())
    const second = new FakeWebUi(await freePort())
    await first.start()
    await withFreshHost(first.url, [first, second], async host => {
      host.hidePanel()
      await waitFor(() => host.events('ext.tracking_initialized').length >= 1, 'the host never read the first address')
      const from = host.lines.length
      host.changeServerUrl(second.url)
      await waitFor(() => host.failedAttempts(from).length >= 1, 'the host never tried the new address')
      second.addTask('asked-at-new-address')
      await second.start()
      await waitFor(
        () => host.dispatched.length >= 1,
        () => `the question at the new address was never announced (${describeTraffic(second)})`,
        4000
      )
      assert.deepStrictEqual(host.dispatched, [['asked-at-new-address']])
    })
  })

  test('a serverUrl change while the old address is still thinking: its late failure does not count against the new one', async () => {
    const slow = new FakeWebUi(await freePort())
    slow.holdTasksMs = 5000
    await slow.start()
    const web = new FakeWebUi(await freePort())
    web.addTask('open-at-new-address')
    await web.start()
    await withFreshHost(slow.url, [slow, web], async host => {
      host.hidePanel()
      await waitFor(() => slow.inFlight >= 1, 'no poll was running at the old address')
      host.changeServerUrl(web.url)
      await waitFor(
        () => host.events('ext.tracking_initialized').length >= 1 && web.streams.size >= 1,
        'the host never read the new address'
      )
      await sleep(300)
      assert.deepStrictEqual(host.dispatched, [], 'the abandoned request to the old address counted as an outage')
    })
  })

  test('a task list that did not answer in time at the start counts as down: its first answer announces what is open', async () => {
    const web = new FakeWebUi(await freePort())
    web.addTask('open-while-slow')
    web.holdEventsMs = 100
    web.holdFirstTasksMs = 2000
    await web.start()
    await withFreshHost(web.url, [web], async host => {
      host.hidePanel()
      await waitFor(() => host.failedAttempts().length >= 1, 'the host never gave up on the slow answer', 4000)
      await waitFor(
        () => host.dispatched.length >= 1,
        () => `the open task was not announced (${describeTraffic(web)})`,
        3000
      )
      assert.deepStrictEqual(host.dispatched, [['open-while-slow']])
    })
  })

  test('a serverUrl change while a poll is running: the refused stream at the new address is enough to count it as down', async () => {
    const first = new FakeWebUi(await freePort())
    first.holdEventsMs = 100
    first.holdTasksMs = 1200
    await first.start()
    const second = new FakeWebUi(await freePort())
    await withFreshHost(first.url, [first, second], async host => {
      host.hidePanel()
      await waitFor(() => host.events('ext.tracking_initialized').length >= 1, 'the host never read the first address', 4000)
      await waitFor(() => first.inFlight >= 1, 'no poll was running at the first address', 2000)
      const from = host.lines.length
      host.changeServerUrl(second.url)
      await waitFor(() => host.events('sse.disconnected', from).length >= 1, 'the stream at the new address was not refused')
      second.addTask('asked-at-new-address')
      await second.start()
      await waitFor(
        () => host.dispatched.length >= 1,
        () => `the question at the new address was never announced (${describeTraffic(second)})`,
        4000
      )
      assert.deepStrictEqual(host.dispatched, [['asked-at-new-address']])
    })
  })

  test('after an outage, a question the panel already reported is not announced again', async () => {
    const web = new FakeWebUi(await freePort())
    await withFreshHost(web.url, [web], async host => {
      await waitFor(() => host.failedAttempts().length >= 1, 'the host never tried the address while nothing listened')
      host.provider.onTaskIdsFromWebview(['seen-by-panel'])
      host.hidePanel()
      web.addTask('seen-by-panel')
      web.addTask('not-seen')
      await web.start()
      await waitFor(
        () => host.dispatched.length >= 1,
        () => `nothing was announced (${describeTraffic(web)})`,
        4000
      )
      await sleep(200)
      assert.deepStrictEqual(host.dispatched, [['not-seen']])
    })
  })

  test('a Web UI that answered with an error at the start was not down: what it lists afterwards counts as already there', async () => {
    const web = new FakeWebUi(await freePort())
    web.unavailable = true
    web.addTask('listed-after-an-error')
    await web.start()
    await withFreshHost(web.url, [web], async host => {
      host.hidePanel()
      await waitFor(
        () => web.taskRequests.length >= 1 && web.eventConnects.length >= 1 && host.failedAttempts().length >= 1,
        'the host never got the error answers'
      )
      web.unavailable = false
      await waitFor(() => host.events('ext.tracking_initialized').length >= 1, 'the host never read the list', 4000)
      await sleep(300)
      assert.deepStrictEqual(host.dispatched, [], 'an error answer was taken for an outage')
    })
  })

  test('a poll that is running when the stream opens is followed by exactly one more, never by two at once', async () => {
    const web = new FakeWebUi(await freePort())
    web.holdEventsMs = 100
    web.holdTasksMs = 400
    await web.start()
    await withFreshHost(web.url, [web], async () => {
      await waitFor(
        () => web.taskRequests.length >= 2,
        () => `the poll that the opening stream asked for never came (${describeTraffic(web)})`,
        3000
      )
      await sleep(1200)
      const [first, second] = web.taskRequests
      assert.ok(web.eventConnects[0] < first.endedAt, 'the stream did not open while the first poll was running')
      assert.strictEqual(web.taskRequests.length, 2, describeTraffic(web))
      assert.strictEqual(web.maxInFlight, 1, 'two polls were running at the same time')
      assert.ok(second.at >= first.endedAt, 'the second poll started before the first had ended')
      assert.ok(second.at - first.endedAt < 300, `the second poll came ${second.at - first.endedAt} ms after the first`)
    })
  })

  test('after the Web UI went away for a while, the host is back within about five seconds of its return', async () => {
    const web = new FakeWebUi(await freePort())
    await web.start()
    await withFreshHost(web.url, [web], async host => {
      host.hidePanel()
      await waitFor(
        () => host.events('ext.tracking_initialized').length >= 1 && web.streams.size >= 1,
        'the host never connected'
      )
      await sleep(300)
      await web.stop()
      // the stream ends here; the host tries again after 1, 2 and 4 s, then every 5 s
      await sleep(7500)
      web.addTask('asked-after-restart')
      await web.start()
      const backAt = Date.now()
      await waitFor(
        () => host.dispatched.length >= 1,
        () => `the question was not announced within 7 s of the restart (${describeTraffic(web)})`,
        7000
      )
      const tookMs = Date.now() - backAt
      assert.deepStrictEqual(host.dispatched, [['asked-after-restart']])
      assert.ok(tookMs <= 6000, `the host needed ${tookMs} ms after the Web UI was back`)
    })
  })
})

suite('Host: the stream and the poll (R925, the extension VS Code activated)', function () {
  this.timeout(30000)

  test('the task list is read as soon as the stream opens, not at the next scheduled poll', async () => {
    const web = new FakeWebUi(await freePort())
    web.unavailable = true
    web.addTask('waiting-before-the-stream')
    await web.start()
    try {
      await withServerUrl(web.url, async () => {
        await waitFor(
          () => web.eventConnects.length >= 1 && web.taskRequests.length >= 1,
          'the host never tried the new address'
        )
        web.unavailable = false
        const switchedAt = Date.now()
        await waitFor(
          () => web.eventConnects.some(at => at >= switchedAt) && web.streams.size >= 1,
          'the host never opened its stream again',
          4000
        )
        const openedAt = web.eventConnects.find(at => at >= switchedAt)
        await waitFor(
          () => web.taskRequests.some(request => request.at >= openedAt),
          () => `the task list was not read after the stream opened (${describeTraffic(web)})`,
          2500
        )
        const readAt = web.taskRequests.find(request => request.at >= openedAt).at
        assert.ok(readAt - openedAt < 1000, `the list was read ${readAt - openedAt} ms after the stream opened`)
      })
    } finally {
      await web.stop()
    }
  })

  // A stream the server accepted keeps the R718 cap of 30 s: each such cycle costs a poll, so it
  // is not retried every 5 s like a server that cannot be reached at all.
  test('a stream that is accepted and ended at once backs off 1, 2, 4, 8 s and costs one poll per opening at most', async () => {
    const web = new FakeWebUi(await freePort())
    web.endStreamAtOnce = true
    await web.start()
    try {
      await withServerUrl(web.url, async () => {
        await waitFor(() => web.eventConnects.length >= 1, 'no stream was opened')
        const startedAt = web.eventConnects[0]
        await sleep(16500 - (Date.now() - startedAt))
        const connects = web.eventConnects.filter(at => at - startedAt <= 16500)
        const polls = web.taskRequests.filter(request => request.at - startedAt <= 16500)
        const gaps = connects.slice(1).map((at, i) => at - connects[i])
        const timeline = `gaps ${gaps.join(', ')} ms; ${polls.length} polls; ${describeTraffic(web)}`
        assert.strictEqual(connects.length, 5, timeline)
        for (const [i, expected] of [1000, 2000, 4000, 8000].entries()) {
          assert.ok(gaps[i] >= expected - 100 && gaps[i] <= expected + 700, `gap ${i + 1}: ${timeline}`)
        }
        assert.ok(polls.length <= 2 * connects.length + 2, `the poll ran away: ${timeline}`)
        assert.strictEqual(web.maxInFlight, 1, `two polls were running at the same time: ${timeline}`)
      })
    } finally {
      await web.stop()
    }
  })
})
