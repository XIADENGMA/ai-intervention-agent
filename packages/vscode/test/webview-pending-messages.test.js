const assert = require('assert')
const path = require('path')
const vscode = require('vscode')

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms))

function getExtension() {
  const ext = vscode.extensions.getExtension('xiadengma.ai-intervention-agent')
  assert.ok(ext, 'Extension not found: xiadengma.ai-intervention-agent')
  return ext
}

function makeProvider(onVisibilityChanged) {
  const ext = getExtension()
  const { WebviewProvider } = require(path.join(ext.extensionPath, 'dist', 'webview.js'))
  const output = {
    name: 'pending-messages-test',
    append() {},
    appendLine() {},
    clear() {},
    show() {},
    hide() {},
    dispose() {}
  }
  return new WebviewProvider(
    vscode.Uri.file(ext.extensionPath),
    output,
    'http://127.0.0.1:1',
    '0.0.0',
    onVisibilityChanged
  )
}

// A view whose page records what it is sent, can report ready and can be closed, the way VS Code closes a
// view when it is moved to another container or the container is torn down.
function makePage(visible) {
  const handlers = { message: [], visibility: [], dispose: [] }
  const posted = []
  const view = {
    visible,
    webview: {
      options: {},
      html: '',
      cspSource: 'vscode-resource:',
      asWebviewUri: uri => uri,
      postMessage: async message => {
        posted.push(message)
        return true
      },
      onDidReceiveMessage(callback, _thisArg, disposables) {
        handlers.message.push(callback)
        const disposable = { dispose() {} }
        if (disposables) disposables.push(disposable)
        return disposable
      }
    },
    onDidChangeVisibility(callback) {
      handlers.visibility.push(callback)
      return { dispose() {} }
    },
    onDidDispose(callback) {
      handlers.dispose.push(callback)
      return { dispose() {} }
    }
  }
  return {
    view,
    posted,
    reportReady() {
      handlers.message.forEach(callback => callback({ type: 'ready' }))
    },
    close() {
      handlers.dispose.forEach(callback => callback())
    }
  }
}

const switchesTo = posted => posted.filter(message => message && message.type === 'switchToTask')
const deepLink = taskId => ({ type: 'switchToTask', taskId })

// The provider calls the visibility callback while it takes a view and from dispose(); the callback of the
// extension reacts to it, and so may queue messages for the view it was told about.
async function withProvider(body, whenVisibilityChanges) {
  let provider = null
  provider = makeProvider(visible => {
    if (whenVisibilityChanges) whenVisibilityChanges(provider, visible)
  })
  try {
    return await body(provider)
  } finally {
    provider.dispose()
  }
}

suite('Webview pending messages (VS Code)', () => {
  test('a message queued for a page that was closed before it reported ready is not sent to the next page', async () => {
    await withProvider(async provider => {
      const first = makePage(true)
      await provider.resolveWebviewView(first.view)
      provider._sendMessage(deepLink('task-of-the-closed-page'))
      first.close()

      const second = makePage(true)
      await provider.resolveWebviewView(second.view)
      second.reportReady()
      await sleep(50)

      assert.deepStrictEqual(switchesTo(first.posted), [], 'the closed page is not posted to')
      assert.deepStrictEqual(
        switchesTo(second.posted),
        [],
        'what was meant for the page that went away is not delivered to the one that replaces it'
      )
    })
  })

  test('a message queued for a page that is replaced without a close is not sent to the next page', async () => {
    await withProvider(async provider => {
      const first = makePage(true)
      await provider.resolveWebviewView(first.view)
      provider._sendMessage(deepLink('task-of-the-replaced-page'))

      const second = makePage(true)
      await provider.resolveWebviewView(second.view)
      second.reportReady()
      await sleep(50)

      assert.deepStrictEqual(switchesTo(first.posted), [], 'the replaced page is not posted to')
      assert.deepStrictEqual(switchesTo(second.posted), [], 'the page that takes over starts with nothing queued')
    })
  })

  test('a closed page leaves nothing queued', async () => {
    await withProvider(async provider => {
      const page = makePage(true)
      await provider.resolveWebviewView(page.view)
      provider._sendMessage(deepLink('task-of-the-closed-page'))
      assert.strictEqual(provider._pendingMessages.length, 1, 'the message waits for the page to report ready')

      page.close()

      assert.deepStrictEqual(provider._pendingMessages, [], 'nothing is kept for a page that is gone')
    })
  })

  test('a message queued for the page that is there is sent when it reports ready, once', async () => {
    await withProvider(async provider => {
      const page = makePage(true)
      await provider.resolveWebviewView(page.view)
      provider._sendMessage(deepLink('task-of-this-page'))
      await sleep(50)
      assert.deepStrictEqual(switchesTo(page.posted), [], 'nothing is posted to a page that cannot receive it yet')

      page.reportReady()
      await sleep(50)
      assert.deepStrictEqual(switchesTo(page.posted), [deepLink('task-of-this-page')])

      page.reportReady()
      await sleep(50)
      assert.strictEqual(switchesTo(page.posted).length, 1, 'a second ready does not send it again')
    })
  })

  test('what is queued while the provider takes the next page is sent to that page and nothing of the earlier one', async () => {
    let shown = 0
    await withProvider(
      async provider => {
        const first = makePage(true)
        await provider.resolveWebviewView(first.view)
        first.close()

        const second = makePage(true)
        await provider.resolveWebviewView(second.view)
        second.reportReady()
        await sleep(50)

        assert.deepStrictEqual(switchesTo(second.posted), [deepLink('task-queued-as-page-2-was-taken')])
      },
      (provider, visible) => {
        if (!visible) return
        shown += 1
        provider._sendMessage(deepLink(`task-queued-as-page-${shown}-was-taken`))
      }
    )
  })

  test('a message queued before the page is reloaded for another server is not sent to the reloaded page', async () => {
    await withProvider(async provider => {
      const page = makePage(true)
      await provider.resolveWebviewView(page.view)
      provider._sendMessage(deepLink('task-before-the-reload'))
      provider.updateServerUrl('http://127.0.0.1:2')
      provider._sendMessage(deepLink('task-after-the-reload'))
      page.reportReady()
      await sleep(50)

      assert.deepStrictEqual(switchesTo(page.posted), [deepLink('task-after-the-reload')])
    })
  })

  test('a message queued for the next page after the first one closed is sent to it, once', async () => {
    await withProvider(async provider => {
      const first = makePage(true)
      await provider.resolveWebviewView(first.view)
      provider._sendMessage(deepLink('task-of-the-closed-page'))
      first.close()

      const second = makePage(true)
      await provider.resolveWebviewView(second.view)
      provider._sendMessage(deepLink('task-of-the-next-page'))
      second.reportReady()
      await sleep(50)

      assert.deepStrictEqual(switchesTo(second.posted), [deepLink('task-of-the-next-page')])
    })
  })
})
