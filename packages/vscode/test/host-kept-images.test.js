const assert = require('assert')
const path = require('path')
const vscode = require('vscode')

function getExtension() {
  const ext = vscode.extensions.getExtension('xiadengma.ai-intervention-agent')
  assert.ok(ext, 'Extension not found: xiadengma.ai-intervention-agent')
  return ext
}

function webviewModule() {
  return require(path.join(getExtension().extensionPath, 'dist', 'webview.js'))
}

function makeProvider() {
  const ext = getExtension()
  const { WebviewProvider } = webviewModule()
  const output = {
    name: 'kept-images-test',
    append() {},
    appendLine() {},
    clear() {},
    show() {},
    hide() {},
    dispose() {}
  }
  return new WebviewProvider(vscode.Uri.file(ext.extensionPath), output, 'http://127.0.0.1:1', '0.0.0')
}

// A panel page: what the host posts to it, and what it posts to the host.
function makePage() {
  const handlers = []
  const posted = []
  const view = {
    visible: true,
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
        handlers.push(callback)
        const disposable = { dispose() {} }
        if (disposables) disposables.push(disposable)
        return disposable
      }
    },
    onDidChangeVisibility() {
      return { dispose() {} }
    },
    onDidDispose() {
      return { dispose() {} }
    }
  }
  return {
    view,
    posted,
    send(message) {
      handlers.forEach(callback => callback(message))
    },
    restored() {
      return posted.filter(message => message && message.type === 'restoreImages')
    }
  }
}

const png = tag => 'data:image/png;base64,' + Buffer.from('image ' + tag).toString('base64')

suite('Images kept by the host for a recreated panel (R980)', () => {
  test('a new page is handed back what it kept, and nothing when nothing was kept', async () => {
    const provider = makeProvider()
    try {
      const first = makePage()
      await provider.resolveWebviewView(first.view)
      first.send({ type: 'ready' })
      assert.deepStrictEqual(first.restored(), [{ type: 'restoreImages', images: {} }])

      const images = { t1: [{ name: 'a.png', data: png('a') }], t2: [{ name: 'b.png', data: png('b') }] }
      first.send({ type: 'keepImages', images })

      const second = makePage()
      await provider.resolveWebviewView(second.view)
      assert.deepStrictEqual(second.restored(), [], 'nothing before the new page is ready')
      second.send({ type: 'ready' })
      assert.deepStrictEqual(second.restored(), [{ type: 'restoreImages', images }])
    } finally {
      provider.dispose()
    }
  })

  test('the latest snapshot replaces the previous one, so an answered task is dropped', async () => {
    const provider = makeProvider()
    try {
      const first = makePage()
      await provider.resolveWebviewView(first.view)
      first.send({ type: 'ready' })
      first.send({ type: 'keepImages', images: { t1: [{ name: 'a.png', data: png('a') }] } })
      first.send({ type: 'keepImages', images: {} })

      const second = makePage()
      await provider.resolveWebviewView(second.view)
      second.send({ type: 'ready' })
      assert.deepStrictEqual(second.restored(), [{ type: 'restoreImages', images: {} }])
    } finally {
      provider.dispose()
    }
  })

  test('only images are kept, with a name, and within the limits', () => {
    const { keptImagesFrom } = webviewModule()
    assert.deepStrictEqual(keptImagesFrom(null), {})
    assert.deepStrictEqual(keptImagesFrom([[{ data: png('a') }]]), {})
    assert.deepStrictEqual(
      keptImagesFrom({
        t1: [
          { name: 'a.png', data: png('a') },
          { name: 'page.html', data: 'data:text/html;base64,PGI+' },
          { data: 'https://example.com/x.png' },
          { data: png('b') },
          null,
          'data:image/png;base64,AAAA'
        ],
        t2: 'not a list',
        t3: [{ name: 'c.png', data: 42 }],
        '': [{ data: png('d') }]
      }),
      { t1: [{ name: 'a.png', data: png('a') }, { name: 'image', data: png('b') }] }
    )

    const eleven = Array.from({ length: 11 }, (_, index) => ({ name: index + '.png', data: png(index) }))
    assert.strictEqual(keptImagesFrom({ t1: eleven }).t1.length, 10, 'ten images per task, as the panel takes')

    const many = {}
    for (let index = 0; index < 25; index += 1) many['t' + index] = [{ data: png(index) }]
    assert.strictEqual(Object.keys(keptImagesFrom(many)).length, 20, 'twenty tasks at most')

    const big = 'data:image/png;base64,' + 'A'.repeat(40 * 1024 * 1024)
    const bounded = keptImagesFrom({ t1: [{ data: big }], t2: [{ data: big }], t3: [{ data: png('small') }] })
    assert.deepStrictEqual(Object.keys(bounded), ['t1', 't3'], 'what would pass 64 MB in all is left out')
  })
})
