;(function () {

  let vscode = null
  try {
    vscode =
      typeof globalThis !== 'undefined' && globalThis && globalThis.__AIIA_VSCODE_API
        ? globalThis.__AIIA_VSCODE_API
        : null
  } catch (e) {
    vscode = null
  }
  if (!vscode) {
    try {

      vscode = acquireVsCodeApi()
    } catch (e) {
      vscode = null
    }
  }

  function __ncT(key, params) {
    try {
      var i18n =
        (typeof globalThis !== 'undefined' && globalThis.AIIA_I18N) ||
        (typeof window !== 'undefined' && window.AIIA_I18N)
      if (i18n && typeof i18n.t === 'function') return i18n.t(key, params)
    } catch (_e) {

    }
    return key
  }

  const cfgEl = typeof document !== 'undefined' ? document.getElementById('aiia-config') : null
  const SERVER_URL =
    cfgEl && cfgEl.getAttribute('data-server-url') ? String(cfgEl.getAttribute('data-server-url')) : ''

  const SETTINGS_FETCH_TIMEOUT_MS = 2500

  function postMessage(message) {
    try {
      if (vscode && typeof vscode.postMessage === 'function') {
        vscode.postMessage(message)
      }
    } catch (e) {

    }
  }

  function logDebug(message) {
    postMessage({ type: 'log', level: 'debug', message: String(message || '') })
  }

  function postNotificationEvent(event) {
    postMessage({ type: 'notify', event: event || {} })
  }

  let notificationSettings = null
  let lastNotificationSettingsHash = ''

  function computeNotificationSettingsHash(settings) {
    try {
      return JSON.stringify(settings || {})
    } catch (e) {
      return String(Date.now())
    }
  }

  // the options of a Bark push (level, sound, group ...) are read by webview-helpers.js, which the page
  // loads before this script, by the rules of bark_options.py: a value the server cannot use is its default.
  function readBarkOptions(config) {
    try {
      const helpers = typeof globalThis !== 'undefined' ? globalThis.AIIAWebviewHelpers : null
      if (helpers && typeof helpers.readBarkOptions === 'function') {
        return helpers.readBarkOptions(config, 'server')
      }
    } catch (e) {

    }
    return {}
  }

  function normalizeNotificationConfig(cfg) {
    const c = cfg || {}
    const settings = {
      enabled: c.enabled !== false,
      webEnabled: c.web_enabled !== false,
      autoRequestPermission: c.auto_request_permission !== false,

      macosNativeEnabled: c.macos_native_enabled !== false,
      soundEnabled: c.sound_enabled !== false,
      soundMute: !!c.sound_mute,
      soundVolume: typeof c.sound_volume === 'number' ? c.sound_volume : 80,
      mobileOptimized: c.mobile_optimized !== false,
      mobileVibrate: c.mobile_vibrate !== false,
      barkEnabled: !!c.bark_enabled,
      // blank, or only whitespace, is the default (see collectSettingsForm).
      barkUrl: String(c.bark_url || '').trim() || 'https://api.day.app/push',
      barkDeviceKey: c.bark_device_key || '',
      barkIcon: c.bark_icon || '',
      barkAction: c.bark_action || 'none',
      barkUrlTemplate: String(c.bark_url_template || '').trim() || '{base_url}/?task_id={task_id}'
    }
    return Object.assign(settings, readBarkOptions(c))
  }

  function getCachedNotificationSettings() {
    return notificationSettings
  }

  function setCachedNotificationSettings(settings) {
    try {
      notificationSettings = settings || null
      lastNotificationSettingsHash = computeNotificationSettingsHash(notificationSettings)
    } catch (e) {
      notificationSettings = settings || null
      lastNotificationSettingsHash = String(Date.now())
    }
  }

  async function refreshNotificationSettingsFromServer({ force = false, silent = false } = {}) {
    if (!SERVER_URL) {
      return { ok: false, message: __ncT('notify.hint.serverUrlMissing') }
    }

    let controller = null
    let timeoutId = null
    try {
      const fetchOptions = {
        method: 'GET',
        headers: { Accept: 'application/json' },
        cache: 'no-store'
      }
      if (typeof AbortController !== 'undefined') {
        controller = new AbortController()
        fetchOptions.signal = controller.signal
        timeoutId = setTimeout(() => {
          try {
            controller.abort()
          } catch (e) {

          }
        }, SETTINGS_FETCH_TIMEOUT_MS)
      }

      const resp = await fetch(SERVER_URL + '/api/get-notification-config', fetchOptions)
      const data = await resp.json().catch(() => ({}))
      if (!resp.ok || !data || data.status !== 'success') {
        const msg =
          data && data.message
            ? data.message
            : __ncT('notify.hint.loadFailedHttp', { status: resp.status })
        if (!silent) {
          logDebug('[notify-core] ' + msg)
        }
        return { ok: false, message: msg }
      }

      const next = normalizeNotificationConfig(data.config || {})
      const nextHash = computeNotificationSettingsHash(next)
      const changed = !lastNotificationSettingsHash || nextHash !== lastNotificationSettingsHash

      if (force || changed || !notificationSettings) {
        notificationSettings = next
        lastNotificationSettingsHash = nextHash
      }

      return {
        ok: true,
        settings: notificationSettings,
        hash: lastNotificationSettingsHash,
        changed
      }
    } catch (e) {
      const msg =
        e && e.name === 'AbortError'
          ? __ncT('notify.hint.requestTimeout')
          : e && e.message
            ? e.message
            : String(e)
      if (!silent) {
        logDebug('[notify-core] Load failed: ' + msg)
      }
      return { ok: false, message: msg }
    } finally {
      if (timeoutId) clearTimeout(timeoutId)
    }
  }

  // The task list keeps the first 100 characters of a prompt and says nothing of the rest, so words that long
  // were probably cut by the sender and end in an ellipsis, as the words of a longer text are cut here. Counted
  // by code point, so a surrogate pair is never split. The page and the extension host say a prompt the same way.
  // R1127: strip Markdown markers before the cut (keep in sync with strip-markdown.js).
  var NOTIFY_SUMMARY_MAX_LEN = 100
  var NOTIFICATION_MARKDOWN_FENCE =
    /^[ \t]{0,3}(\x60{3,}|~{3,})[^\x60\n]*$(?:\n([\s\S]*?)(?:^[ \t]{0,3}\1[\x60~]*[ \t]*$|(?![\s\S])))?/gm
  var NOTIFICATION_MARKDOWN_HELD = /\\([\\\x60*_{}[\]()#+\-.!~<>|])|(\x60+)([^\x60][\s\S]*?)\2(?!\x60)/g
  var NOTIFICATION_MARKDOWN_RULES = [
    [/^[ \t]{0,3}(?:>[ \t]?)+/gm, ''],
    [/^[ \t]*([-*_])(?:[ \t]*\1){2,}[ \t]*$/gm, ''],
    [/^(?=[^|\n]*\|)(?=[^\n-]*-)[|:\- \t]+$/gm, ''],
    [/^[ \t]*\|(.*)$/gm, function (_all, row) { return row.replace(/\|/g, ' ') }],
    [/^[ \t]{0,3}#{1,6}(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$/gm, '$1'],
    [/^([ \t]*)[-*+][ \t]+(?:\[[ xX]\][ \t]+)?/gm, '$1- '],
    [/!\[([^\]\n]*)\]\((?:(?:[^()\n]|\([^()\n]*\))*\)|[^\n]*(?![\s\S]))/g, '$1'],
    [/\[([^\]\n]+)\]\((?:(?:[^()\n]|\([^()\n]*\))*\)|[^\n]*(?![\s\S]))/g, '$1'],
    [/\[([^\]\n]+)\]\[[^\]\n]*\]/g, '$1'],
    [/<((?:https?|ftp|mailto):[^>\s]+|[^<>\s@]+@[^<>\s@]+\.[^<>\s@]+)>/gi, '$1'],
    [/<br\s*\/?>/gi, '\n'],
    [/<\/?(?:p|div|ul|ol|li|h[1-6]|blockquote|pre|table|thead|tbody|tr|td|th|hr|details|summary)\b[^<>\n]*(?:>|(?![\s\S]))/gi, '\n'],
    [/<\/?(?:a|b|i|u|s|em|strong|del|ins|code|kbd|mark|small|sub|sup|span|img)\b[^<>\n]*(?:>|(?![\s\S]))/gi, ''],
    [/(^|[^\w*])\*\*\*(?=[^\s*])([\s\S]*?[^\s*])\*\*\*(?!\*)/g, '$1$2'],
    [/(^|[^\w*])\*\*(?=[^\s*)\]}.,;:!?\/\\|>=+-])([\s\S]*?[^\s*])\*\*(?!\*)/g, '$1$2'],
    [/(^|\W)__(?=[^\s_)\]}.,;:!?\/\\|>=+-])([\s\S]*?[^\s_])__(?![\w\/(]|\.\w)/g, '$1$2'],
    [/(^|[^\w*])\*(?=[^\s*)\]}.,;:!?\/\\|>=+-])([^*\n]*?[^\s*])\*(?![\w*])/g, '$1$2'],
    [/(^|\W)_(?=[^\s_)\]}.,;:!?\/\\|>=+-])([^_\n]*?[^\s_])_(?!\w)/g, '$1$2'],
    [/~~(?=[^\s~])([\s\S]*?[^\s~])~~/g, '$1'],
    [/(^|[\s\u0080-\uFFFF])\*\*(?=[^\s*_~)\]}.,;:!?\/\\|>=+-])(?![^\n]*\*\*)/g, '$1'],
    [/(^|[\s\u0080-\uFFFF])__(?=[^\s*_~)\]}.,;:!?\/\\|>=+-])(?![^\n]*__)/g, '$1'],
    [/(^|[\s\u0080-\uFFFF])~~(?=[^\s*_~)\]}.,;:!?\/\\|>=+-])(?![^\n]*~~)/g, '$1'],
    [/(^|[\s\u0080-\uFFFF])\*(?=[^\s*_~)\]}.,;:!?\/\\|>=+-])(?![^\n]*\*)/g, '$1'],
    [/[ \t]+(?:\*\*|__|~~)[ \t]*$/, '']
  ]

  function stripMarkdown(raw) {
    if (typeof raw !== 'string') return ''
    try {
      var held = []
      var hold = function (words) { return '\uE000' + (held.push(words) - 1) + '\uE001' }
      var text = raw.replace(/[\uE000\uE001]/g, '').replace(/\r\n?/g, '\n')
      text = text.replace(NOTIFICATION_MARKDOWN_FENCE, function (_all, _fence, code) {
        return hold((code || '').replace(/\n$/, ''))
      })
      text = text.replace(NOTIFICATION_MARKDOWN_HELD, function (_all, escaped, _ticks, code) {
        return hold(escaped || code.trim())
      })
      text = text.replace(/\x60+/g, '')
      for (var i = 0; i < NOTIFICATION_MARKDOWN_RULES.length; i += 1) {
        text = text.replace(NOTIFICATION_MARKDOWN_RULES[i][0], NOTIFICATION_MARKDOWN_RULES[i][1])
      }
      return text.replace(/\uE000(\d+)\uE001/g, function (_all, index) { return held[Number(index)] })
    } catch (_error) {
      return raw
    }
  }

  function truncateSummary(text, maxLen) {
    if (!text || typeof text !== 'string') return ''
    var plain = stripMarkdown(text)
    var s = plain.replace(/\s+/g, ' ').trim()
    if (!s) return ''
    var chars = Array.from(s)
    if (chars.length > maxLen) return chars.slice(0, maxLen).join('') + '…'
    return Array.from(text).length >= maxLen ? s + '…' : s
  }

  async function showNewTaskNotification(taskData) {
    try {
      var sourceItems = Array.isArray(taskData) ? taskData : [taskData]
      var normalized = []
      var ids = []
      for (var i = 0; i < sourceItems.length; i += 1) {
        var item = sourceItems[i]
        if (!item) continue
        var normalizedItem = typeof item === 'string' ? { id: item, prompt: '' } : item
        normalized.push(normalizedItem)
        var id = normalizedItem.id || ''
        if (id) ids.push(id)
      }
      if (normalized.length === 0) return
      if (ids.length === 0) return

      var firstPrompt = (normalized[0] && normalized[0].prompt) || ''
      var summary = truncateSummary(firstPrompt, NOTIFY_SUMMARY_MAX_LEN)
      var msg
      if (summary) {
        msg = ids.length === 1
          ? summary
          : summary + ' ' + __ncT('ui.notification.taskCountSuffix', { count: ids.length })
      } else {
        msg = ids.length === 1
          ? __ncT('ui.notification.newTask', { id: ids[0] })
          : __ncT('ui.notification.newTasks', { count: ids.length })
      }

      logDebug('[notify-core] New task(s) detected: ' + msg)

      // the first list after the server could not be reached is announced before the panel
      // ever read the settings (the read at start-up failed), and the defaults would show a banner
      // the user may have turned off; it waits for the read, which has its own timeout.
      if (!notificationSettings) {
        await refreshNotificationSettingsFromServer({ force: false, silent: true }).catch(function () {})
      } else {
        refreshNotificationSettingsFromServer({ force: false, silent: true }).catch(function () {})
      }

      var settings = notificationSettings || { enabled: true, macosNativeEnabled: true }
      if (settings && settings.enabled === false) {
        logDebug('[notify-core] Notifications disabled (enabled=false), skipping')
        return
      }

      var types = ['vscode']
      if (settings && settings.macosNativeEnabled) {
        types.push('macos_native')
      }
      logDebug('[notify-core] Dispatching notification types=' + types.join(',') + ' macosNativeEnabled=' + !!(settings && settings.macosNativeEnabled))

      postNotificationEvent({
        title: __ncT('ui.notification.title'),
        message: msg,
        trigger: 'immediate',
        types: types,
        metadata: {
          presentation: 'auto',
          severity: 'info',
          timeoutMs: 3000,
          isTest: false,
          kind: 'new_tasks',
          taskIds: ids
        },
        source: 'webview-notify-core',
        dedupeKey: 'new_tasks:' + ids.join('|')
      })
    } catch (e) {

    }
  }

  const api = {
    refreshNotificationSettingsFromServer,
    getCachedNotificationSettings,
    setCachedNotificationSettings,
    showNewTaskNotification
  }

  try {

    globalThis.AIIAWebviewNotifyCore = api
  } catch (e) {
    try {

      window.AIIAWebviewNotifyCore = api
    } catch (_) {

    }
  }
})()
