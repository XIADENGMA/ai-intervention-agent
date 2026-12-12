const assert = require('assert')
const fs = require('fs')
const os = require('os')
const path = require('path')
const vm = require('vm')
const vscode = require('vscode')

const LANGS = ['en', 'zh-CN', 'zh-TW']
const CJK = /[\u3400-\u9fff]/
const MISSING_EXTENSION_DIR = path.join(os.tmpdir(), 'aiia-no-such-extension-dir')

function getExtension() {
  const ext = vscode.extensions.getExtension('xiadengma.ai-intervention-agent')
  assert.ok(ext, 'Extension not found: xiadengma.ai-intervention-agent')
  return ext
}

function makeOutputChannel() {
  return {
    name: 'new-task-notification-test',
    append() {},
    appendLine() {},
    clear() {},
    show() {},
    hide() {},
    dispose() {}
  }
}

function makeProvider(extensionDir) {
  const ext = getExtension()
  const { WebviewProvider } = require(path.join(ext.extensionPath, 'dist', 'webview.js'))
  const provider = new WebviewProvider(
    vscode.Uri.file(extensionDir || ext.extensionPath),
    makeOutputChannel(),
    'http://127.0.0.1:1',
    '0.0.0'
  )
  provider._fetchNotificationConfig = async () => ({ enabled: true, macosNativeEnabled: false })
  const events = []
  provider._dispatchNotificationEvent = event => {
    events.push(event)
  }
  return { provider, events }
}

function webviewTranslator() {
  const ext = getExtension()
  const all = {}
  for (const lang of LANGS) {
    all[lang] = JSON.parse(fs.readFileSync(path.join(ext.extensionPath, 'locales', lang + '.json'), 'utf8'))
  }
  const sandbox = { __AIIA_I18N_LANG: 'en', __AIIA_I18N_LOCALE: all.en, __AIIA_I18N_ALL_LOCALES: all }
  vm.runInNewContext(fs.readFileSync(path.join(ext.extensionPath, 'i18n.js'), 'utf8'), sandbox)
  return (lang, key, params) => {
    sandbox.AIIA_I18N.setLang(lang)
    return sandbox.AIIA_I18N.t(key, params)
  }
}

async function notify(provider, events, tasks) {
  events.length = 0
  await provider.dispatchNewTaskNotification(tasks)
  assert.strictEqual(events.length, 1, 'exactly one notification event must be dispatched')
  return events[0]
}

suite('Host new-task notification language', () => {
  test('English reads naturally for one task, several tasks and a prompt summary', async () => {
    const { provider, events } = makeProvider()
    provider._cachedServerLang = 'en'

    const one = await notify(provider, events, [{ id: 't-1', prompt: '' }])
    assert.strictEqual(one.title, 'AI Intervention Agent')
    assert.strictEqual(one.message, 'New question: t-1')

    const many = await notify(provider, events, [
      { id: 't-1', prompt: '' },
      { id: 't-2', prompt: '' },
      { id: 't-3', prompt: '' }
    ])
    assert.strictEqual(many.message, 'Received 3 new questions')

    const summarised = await notify(provider, events, [{ id: 't-1', prompt: 'Review the\n  diff' }])
    assert.strictEqual(summarised.message, 'Review the diff')

    const summarisedMany = await notify(provider, events, [
      { id: 't-1', prompt: 'Review the diff' },
      { id: 't-2', prompt: 'later' }
    ])
    assert.strictEqual(summarisedMany.message, 'Review the diff (2 questions)')
  })

  test('every supported language renders exactly what the webview renders for the same task set', async () => {
    const { provider, events } = makeProvider()
    const translate = webviewTranslator()
    const english = {}
    for (const lang of LANGS) {
      provider._cachedServerLang = lang

      const one = await notify(provider, events, [{ id: 't-9', prompt: '' }])
      assert.strictEqual(one.title, translate(lang, 'ui.notification.title'), `${lang} title`)
      assert.strictEqual(one.message, translate(lang, 'ui.notification.newTask', { id: 't-9' }), `${lang} one task`)

      const many = await notify(provider, events, [
        { id: 'a', prompt: '' },
        { id: 'b', prompt: '' }
      ])
      assert.strictEqual(many.message, translate(lang, 'ui.notification.newTasks', { count: 2 }), `${lang} two tasks`)

      const withSummary = await notify(provider, events, [
        { id: 'a', prompt: 'summary' },
        { id: 'b', prompt: '' },
        { id: 'c', prompt: '' }
      ])
      assert.strictEqual(
        withSummary.message,
        'summary ' + translate(lang, 'ui.notification.taskCountSuffix', { count: 3 }),
        `${lang} summary with count`
      )

      if (lang === 'en') {
        english.title = one.title
        english.one = one.message
        english.many = many.message
      } else {
        assert.ok(CJK.test(one.title), `${lang} title must be localised`)
        assert.ok(CJK.test(one.message), `${lang} single-task message must be localised`)
        assert.ok(CJK.test(many.message), `${lang} multi-task message must be localised`)
        assert.notStrictEqual(one.title, english.title)
        assert.notStrictEqual(one.message, english.one)
        assert.notStrictEqual(many.message, english.many)
      }
    }
  })

  test('traditional and simplified Chinese stay distinct', async () => {
    const { provider, events } = makeProvider()
    provider._cachedServerLang = 'zh-CN'
    const simplified = await notify(provider, events, [{ id: 'a', prompt: '' }])
    provider._cachedServerLang = 'zh-TW'
    const traditional = await notify(provider, events, [{ id: 'a', prompt: '' }])
    assert.notStrictEqual(simplified.title, traditional.title)
    assert.notStrictEqual(simplified.message, traditional.message)
  })

  test('the language follows the server setting between two notifications', async () => {
    const { provider, events } = makeProvider()
    provider._cachedServerLang = 'en'
    const first = await notify(provider, events, [{ id: 'a', prompt: '' }])
    provider._cachedServerLang = 'zh-CN'
    const second = await notify(provider, events, [{ id: 'a', prompt: '' }])
    assert.strictEqual(first.title, 'AI Intervention Agent')
    assert.ok(CJK.test(second.title))
  })

  test('automatic language follows the VS Code display language, an explicit server language wins', async () => {
    const { provider, events } = makeProvider()
    const translate = webviewTranslator()
    provider._cachedServerLang = null
    for (const [display, expected] of [
      ['en', 'en'],
      ['zh-cn', 'zh-CN'],
      ['zh-tw', 'zh-TW'],
      ['fr', 'en']
    ]) {
      provider._displayLanguage = () => display
      const event = await notify(provider, events, [{ id: 'a', prompt: '' }])
      assert.strictEqual(event.title, translate(expected, 'ui.notification.title'), `display language ${display}`)
    }
    provider._cachedServerLang = 'en'
    provider._displayLanguage = () => 'zh-cn'
    const explicit = await notify(provider, events, [{ id: 'a', prompt: '' }])
    assert.strictEqual(explicit.title, 'AI Intervention Agent')
  })

  test('works before the panel was ever opened (locales are read on demand)', async () => {
    const { provider, events } = makeProvider()
    provider._cachedServerLang = 'zh-TW'
    assert.deepStrictEqual(Object.keys(provider._cachedLocales), [])
    const event = await notify(provider, events, [{ id: 'a', prompt: '' }])
    assert.ok(CJK.test(event.title))
    assert.ok(Object.keys(provider._cachedLocales).includes('zh-TW'))
  })

  test('a missing locale file falls back to English instead of showing raw keys', async () => {
    const { provider, events } = makeProvider(MISSING_EXTENSION_DIR)
    provider._cachedLocales = { en: { ui: { notification: { title: 'Cached title', newTask: 'Cached {{id}}' } } } }
    provider._cachedServerLang = 'zh-CN'
    const event = await notify(provider, events, [{ id: 'a', prompt: '' }])
    assert.strictEqual(event.title, 'Cached title')
    assert.strictEqual(event.message, 'Cached a')
  })

  test('without any locale data the key is shown rather than throwing', async () => {
    const { provider, events } = makeProvider(MISSING_EXTENSION_DIR)
    provider._cachedServerLang = 'en'
    const event = await notify(provider, events, [{ id: 'a', prompt: '' }])
    assert.strictEqual(event.title, 'ui.notification.title')
    assert.strictEqual(event.message, 'ui.notification.newTask')
  })

  test('the dispatched event keeps its routing metadata', async () => {
    const { provider, events } = makeProvider()
    provider._cachedServerLang = 'en'
    const event = await notify(provider, events, [
      { id: 'a', prompt: '' },
      { id: 'b', prompt: '' }
    ])
    assert.strictEqual(event.dedupeKey, 'new_tasks:a|b')
    assert.deepStrictEqual(event.types, ['vscode'])
    assert.strictEqual(event.metadata.kind, 'new_tasks')
    assert.deepStrictEqual(event.metadata.taskIds, ['a', 'b'])
  })
})

// The task list that the panel and the host poll keeps the first 100 characters of a prompt and says
// nothing of the rest, so words that long were probably cut by the sender; the Web UI page ends them in
// an ellipsis. One table for the three clients: a prompt is announced in the same words wherever it is
// announced. Each row is [what it checks, the prompt, the words]; the words are '' when the prompt
// says nothing.
const EMOJI = '\u{1F600}'
const SUMMARY_CASES = [
  ['plain words stay as they are', 'Review the diff', 'Review the diff'],
  ['Markdown markers leave the words (R1127)', '**Review** the `diff`', 'Review the diff'],
  ['white space of every kind is one space', 'line one\r\n\n  line\ttwo\u00a0\u2003end', 'line one line two end'],
  ['99 characters were not cut', 'x'.repeat(99), 'x'.repeat(99)],
  ['100 characters were probably cut by the sender', 'x'.repeat(100), 'x'.repeat(100) + '\u2026'],
  ['101 characters are cut at 100', 'a'.repeat(60) + 'b'.repeat(41), 'a'.repeat(60) + 'b'.repeat(40) + '\u2026'],
  ['300 characters are cut at 100', 'x'.repeat(300), 'x'.repeat(100) + '\u2026'],
  [
    'the cut counts after the white space is collapsed',
    ('ab' + '\n'.repeat(4)).repeat(50),
    'ab '.repeat(50).trim().slice(0, 100) + '\u2026'
  ],
  [
    'words that collapse short but were cut by the sender end in an ellipsis',
    'abc' + '\n'.repeat(90) + 'def' + '\n'.repeat(4),
    'abc def\u2026'
  ],
  [
    'the same words with a little less white space were not cut',
    'abc' + '\n'.repeat(90) + 'def' + '\n'.repeat(3),
    'abc def'
  ],
  ['the length is counted in code points: 99 emoji were not cut', EMOJI.repeat(99), EMOJI.repeat(99)],
  ['a surrogate pair is never split', EMOJI.repeat(101), EMOJI.repeat(100) + '\u2026'],
  ['Chinese is cut by character', '\u786e'.repeat(150), '\u786e'.repeat(100) + '\u2026'],
  ['an empty prompt says nothing', '', ''],
  ['blanks say nothing', ' '.repeat(150), ''],
  ['line breaks cut at 100 say nothing, and no ellipsis stands alone', '\n'.repeat(100), '']
]
// what a task that came without text in its prompt carries
const NOT_TEXT = [undefined, null, 42, {}, ['x']]

function sliceBlock(source, header) {
  const start = source.indexOf(header)
  assert.ok(start >= 0, `${header} was not found`)
  let depth = 0
  for (let i = source.indexOf('{', start); i < source.length; i += 1) {
    if (source[i] === '{') depth += 1
    if (source[i] === '}') {
      depth -= 1
      if (depth === 0) return source.slice(start, i + 1)
    }
  }
  return assert.fail(`${header} is not closed`)
}

suite('Host, panel and page announce a prompt in the same words', () => {
  test('the extension host summarizes prompts the same way as the task list', async () => {
    const { provider, events } = makeProvider()
    provider._cachedServerLang = 'en'
    for (const [name, prompt, words] of SUMMARY_CASES) {
      const event = await notify(provider, events, [{ id: 't-1', prompt }])
      assert.strictEqual(event.message, words || 'New question: t-1', name)
    }
  })

  test('the host names a request whose prompt is not text', async () => {
    const { provider, events } = makeProvider()
    provider._cachedServerLang = 'en'
    for (const prompt of NOT_TEXT) {
      const event = await notify(provider, events, [{ id: 't-1', prompt }])
      assert.strictEqual(event.message, 'New question: t-1', String(prompt))
    }
  })

  test('the host says the words of the first of several requests, and how many there are', async () => {
    const { provider, events } = makeProvider()
    provider._cachedServerLang = 'en'
    const event = await notify(provider, events, [
      { id: 't-1', prompt: 'x'.repeat(100) },
      { id: 't-2', prompt: 'later' }
    ])
    assert.strictEqual(event.message, 'x'.repeat(100) + '\u2026 (2 questions)')
  })

  test('the panel omits the prompt when strip-markdown did not load', async () => {
    const posted = []
    const extPath = getExtension().extensionPath
    const sandbox = { __AIIA_VSCODE_API: { postMessage: message => posted.push(message) } }
    vm.runInNewContext(fs.readFileSync(path.join(extPath, 'webview-notify-core.js'), 'utf8'), sandbox)
    await sandbox.AIIAWebviewNotifyCore.showNewTaskNotification([{ id: 't-1', prompt: '**Bold** `x`' }])
    const events = posted.filter(message => message.type === 'notify')
    assert.strictEqual(events.length, 1)
    assert.strictEqual(events[0].event.message, 'ui.notification.newTask')
    assert.ok(!String(events[0].event.message).includes('**'), 'raw Markdown must not reach the toast')
  })

  test('the panel summarizes prompts the same way as the task list', async () => {
    const posted = []
    const extPath = getExtension().extensionPath
    const sandbox = { __AIIA_VSCODE_API: { postMessage: message => posted.push(message) } }
    // R1127: panel notify-core expects strip-markdown.js on globalThis first.
    vm.runInNewContext(fs.readFileSync(path.join(extPath, 'strip-markdown.js'), 'utf8'), sandbox)
    vm.runInNewContext(fs.readFileSync(path.join(extPath, 'webview-notify-core.js'), 'utf8'), sandbox)
    for (const [name, prompt, words] of SUMMARY_CASES) {
      posted.length = 0
      await sandbox.AIIAWebviewNotifyCore.showNewTaskNotification([{ id: 't-1', prompt }])
      const events = posted.filter(message => message.type === 'notify')
      assert.strictEqual(events.length, 1, `${name}: exactly one notification is posted`)
      assert.strictEqual(events[0].event.message, words || 'ui.notification.newTask', name)
    }
    for (const prompt of NOT_TEXT) {
      posted.length = 0
      await sandbox.AIIAWebviewNotifyCore.showNewTaskNotification([{ id: 't-1', prompt }])
      const events = posted.filter(message => message.type === 'notify')
      assert.strictEqual(events.length, 1, `${String(prompt)}: exactly one notification is posted`)
      assert.strictEqual(events[0].event.message, 'ui.notification.newTask', String(prompt))
    }
  })

  test('the compiled webview summarizes prompts the same way as the task list', () => {
    // The old page script is gone on the Rust cutover. The shared 100-code-point summary lives in
    // webview.ts (and its dist), which the host and panel already exercise above.
    const extPath = getExtension().extensionPath
    const source = fs.readFileSync(path.join(extPath, 'dist', 'webview.js'), 'utf8')
    const maxMatch = source.match(/NEW_TASK_SUMMARY_MAX_CHARS\s*=\s*(\d+)/)
    assert.ok(maxMatch, 'NEW_TASK_SUMMARY_MAX_CHARS was not found in dist/webview.js')
    const { stripMarkdown } = require(path.join(extPath, 'strip-markdown.js'))
    const page = vm.runInNewContext(
      `const NEW_TASK_SUMMARY_MAX_CHARS = ${maxMatch[1]}; ${sliceBlock(source, 'function summarizeNewTask(')}; summarizeNewTask`,
      { stripMarkdown }
    )
    for (const [name, prompt, words] of SUMMARY_CASES) {
      assert.strictEqual(page(prompt), words, name)
    }
    for (const prompt of NOT_TEXT) {
      assert.strictEqual(page(prompt), '', String(prompt))
    }
  })
})
