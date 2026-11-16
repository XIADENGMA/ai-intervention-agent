(function (root, factory) {
  const api = factory()
  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api
  }
  if (root) {
    root.AIIAWebviewHelpers = api
  }
})(typeof globalThis !== 'undefined' ? globalThis : this, function () {
  function getNavigatorValue(nav, key) {
    if (!nav || typeof nav !== 'object') return ''
    const value = nav[key]
    return typeof value === 'string' ? value : ''
  }

  function detectMacLikePlatform(nav) {
    const uaDataPlatform =
      nav &&
      nav.userAgentData &&
      typeof nav.userAgentData.platform === 'string'
        ? nav.userAgentData.platform
        : ''
    const platform = getNavigatorValue(nav, 'platform')
    const userAgent = getNavigatorValue(nav, 'userAgent')
    const maxTouchPoints =
      nav && Number.isFinite(Number(nav.maxTouchPoints))
        ? Number(nav.maxTouchPoints)
        : 0

    const haystacks = [uaDataPlatform, platform, userAgent]
    for (const value of haystacks) {
      if (!value) continue
      const normalized = value.toLowerCase()
      if (normalized.includes('mac')) return true
      if (/iphone|ipad|ipod/.test(normalized)) return true
    }

    if (platform === 'MacIntel' && maxTouchPoints > 1) return true

    return false
  }

  function buildClipboardFileKey(file) {
    if (!file) return ''
    return [
      file.name || '',
      file.type || '',
      Number.isFinite(Number(file.size)) ? Number(file.size) : '',
      Number.isFinite(Number(file.lastModified)) ? Number(file.lastModified) : ''
    ].join('::')
  }

  function pushUniqueImageFile(target, seenKeys, file) {
    if (!file || !file.type || !String(file.type).startsWith('image/')) return
    const key = buildClipboardFileKey(file)
    if (key && seenKeys.has(key)) return
    if (key) seenKeys.add(key)
    target.push(file)
  }

  function forEachClipboardEntry(collection, callback) {
    if (!collection) return

    const iterator =
      typeof Symbol !== 'undefined' ? collection[Symbol.iterator] : null
    if (typeof iterator === 'function') {
      for (const entry of collection) {
        callback(entry)
      }
      return
    }

    const length = Number(collection.length)
    if (!Number.isFinite(length) || length <= 0) return
    for (let i = 0; i < length; i += 1) {
      callback(collection[i])
    }
  }

  function collectImageFilesFromClipboard(clipboardData) {
    const files = []
    const seenKeys = new Set()
    if (!clipboardData) return files

    forEachClipboardEntry(clipboardData.items, (item) => {
      if (!item || item.kind !== 'file') return
      if (!item.type || !String(item.type).startsWith('image/')) return
      const file = typeof item.getAsFile === 'function' ? item.getAsFile() : null
      pushUniqueImageFile(files, seenKeys, file)
    })

    if (files.length > 0) return files

    forEachClipboardEntry(clipboardData.files, (file) => {
      pushUniqueImageFile(files, seenKeys, file)
    })
    return files
  }

  function parseRgbColor(color) {
    if (!color) return null
    const value = String(color).trim()
    if (!value) return null
    const match = value.match(/^rgba?\(([^)]+)\)$/i)
    if (!match) return null
    const channels = []
    const raw = match[1]
    let start = 0
    for (let i = 0; i <= raw.length && channels.length < 3; i += 1) {
      if (i < raw.length && raw[i] !== ',') continue
      const channel = Number(raw.slice(start, i).trim())
      if (!Number.isFinite(channel)) return null
      channels.push(channel)
      start = i + 1
    }
    if (channels.length < 3) return null
    return { r: channels[0], g: channels[1], b: channels[2] }
  }

  function resolveThemeKind(doc) {
    const body = doc && doc.body
    const html = doc && doc.documentElement
    if (body && body.classList) {
      if (
        body.classList.contains('vscode-light') ||
        body.classList.contains('vscode-high-contrast-light')
      ) {
        return 'light'
      }
      if (
        body.classList.contains('vscode-dark') ||
        body.classList.contains('vscode-high-contrast')
      ) {
        return 'dark'
      }
    }

    if (doc && typeof doc.defaultView !== 'undefined' && body) {
      try {
        const colorScheme = String(doc.defaultView.getComputedStyle(body).colorScheme || '').toLowerCase()
        if (colorScheme.includes('light')) return 'light'
        if (colorScheme.includes('dark')) return 'dark'

        const rgb = parseRgbColor(doc.defaultView.getComputedStyle(body).backgroundColor)
        if (rgb) {
          const luminance = (0.2126 * rgb.r) + (0.7152 * rgb.g) + (0.0722 * rgb.b)
          return luminance < 128 ? 'dark' : 'light'
        }
      } catch (_) {

      }
    }

    if (html && html.getAttribute) {
      const existing = html.getAttribute('data-vscode-theme-kind')
      if (existing === 'light' || existing === 'dark') {
        return existing
      }
    }

    return 'dark'
  }

  function applyThemeKindToDocument(doc) {
    const html = doc && doc.documentElement
    if (!html) return 'dark'

    const themeKind = resolveThemeKind(doc)
    if (typeof html.setAttribute === 'function') {
      html.setAttribute('data-vscode-theme-kind', themeKind)
    }
    return themeKind
  }

  const OPTIONS_HEIGHT_MIN_PX = 96
  const OPTIONS_HEIGHT_STORED_MAX_PX = 4000
  const OPTIONS_HEIGHT_ARROW_STEP_PX = 24
  const OPTIONS_HEIGHT_PAGE_STEP_PX = 96

  function finiteNumberOrNull(value) {
    return typeof value === 'number' && Number.isFinite(value) ? value : null
  }

  function clampOptionsHeight(value, min, max) {
    const n = finiteNumberOrNull(value)
    if (n === null) return null
    const minValue = finiteNumberOrNull(min)
    const maxValue = finiteNumberOrNull(max)
    const lo = minValue === null ? OPTIONS_HEIGHT_MIN_PX : Math.max(0, minValue)
    const hi = maxValue === null ? Math.max(n, lo) : Math.max(maxValue, lo)
    return Math.round(Math.min(Math.max(n, lo), hi))
  }

  function normalizeStoredOptionsHeight(value) {
    const n = finiteNumberOrNull(value)
    if (n === null || n < OPTIONS_HEIGHT_MIN_PX) return null
    return Math.round(Math.min(n, OPTIONS_HEIGHT_STORED_MAX_PX))
  }

  function resolveOptionsHeightKey(key, shiftKey, current, min, max) {
    const unhandled = { handled: false, height: null }
    const now = finiteNumberOrNull(current)
    if (now === null) return unhandled
    const arrowStep = shiftKey ? OPTIONS_HEIGHT_PAGE_STEP_PX : OPTIONS_HEIGHT_ARROW_STEP_PX
    switch (key) {
      case 'ArrowUp':
        return { handled: true, height: clampOptionsHeight(now + arrowStep, min, max) }
      case 'ArrowDown':
        return { handled: true, height: clampOptionsHeight(now - arrowStep, min, max) }
      case 'PageUp':
        return { handled: true, height: clampOptionsHeight(now + OPTIONS_HEIGHT_PAGE_STEP_PX, min, max) }
      case 'PageDown':
        return { handled: true, height: clampOptionsHeight(now - OPTIONS_HEIGHT_PAGE_STEP_PX, min, max) }
      case 'Home':
        return { handled: true, height: clampOptionsHeight(0, min, max) }
      case 'End':
        return { handled: true, height: clampOptionsHeight(Number.MAX_SAFE_INTEGER, min, max) }
      case 'Enter':
        return { handled: true, height: null }
      default:
        return unhandled
    }
  }

  // R1098: the options of a Bark push (alert level, sound, group, history ...).  The Web UI page reads them
  // with the same rules (settings-manager.js, R1097), and both follow bark_options.py: a box shows what the
  // server keeps, and what the server would refuse never leaves the panel (a refused value is a 400 for the
  // whole save, so one wrong box would stop every other setting from being saved).  A reader returns
  // undefined for a value the server would refuse, and the value the server keeps for any other.
  const BARK_LEVELS = ['default', 'active', 'timeSensitive', 'passive', 'critical']
  const BARK_ARCHIVE_MODES = ['default', 'always', 'never']
  const BARK_VOLUME_MIN = 0
  const BARK_VOLUME_MAX = 10
  const BARK_VOLUME_DEFAULT = 5
  const BARK_TTL_MAX = 31536000
  const BARK_LINE_MAX = 100
  const BARK_IMAGE_MAX = 2048
  const BARK_SOUND_PATTERN = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/
  const BARK_NUMBER_PATTERN = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i
  const BARK_TRUE_WORDS = ['1', 'true', 'yes', 'y', 'on']
  const BARK_FALSE_WORDS = ['0', 'false', 'no', 'n', 'off']

  // The white space that Python's split() and strip() know, which bark_options.py uses.  JavaScript's own \s
  // has U+FEFF besides and lacks U+001C to U+001F and U+0085, so a line pasted with one of them would be cut
  // in a different place in the panel and on the server.
  const BARK_SPACE =
    '\\t-\\r\\x1c-\\x20\\x85\\xa0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000'
  const BARK_SPACE_RUN = new RegExp(`[${BARK_SPACE}]+`, 'u')
  const BARK_SPACE_EDGES = new RegExp(`^[${BARK_SPACE}]+|[${BARK_SPACE}]+$`, 'gu')
  const BARK_SPACE_END = new RegExp(`[${BARK_SPACE}]+$`, 'u')
  const BARK_IMAGE_PATTERN = new RegExp(`^https?://[^${BARK_SPACE}]+$`, 'iu')

  function barkText(value) {
    if (typeof value === 'string') return value
    if (typeof value === 'number' && Number.isFinite(value)) return String(value)
    return ''
  }

  function barkStrip(text) {
    return text.replace(BARK_SPACE_EDGES, '')
  }

  function barkNumber(value) {
    const text = barkStrip(barkText(value))
    if (!BARK_NUMBER_PATTERN.test(text)) return null
    const number = Number(text)
    return Number.isFinite(number) ? number : null
  }

  function barkChoice(choices) {
    return (value) => {
      const folded = barkStrip(barkText(value)).toLowerCase()
      if (folded === '') return choices[0]
      return choices.find((choice) => choice.toLowerCase() === folded)
    }
  }

  // true and 1 mean "always", false and 0 mean "never" (what a hand-written file may say).
  function barkArchive(value) {
    if (typeof value === 'boolean') return value ? 'always' : 'never'
    const folded = barkStrip(barkText(value)).toLowerCase()
    if (folded === '') return BARK_ARCHIVE_MODES[0]
    if (BARK_ARCHIVE_MODES.includes(folded)) return folded
    if (BARK_TRUE_WORDS.includes(folded)) return 'always'
    if (BARK_FALSE_WORDS.includes(folded)) return 'never'
    return undefined
  }

  function barkFlag(value) {
    if (typeof value === 'boolean') return value
    if (typeof value === 'number') return value !== 0 && !Number.isNaN(value)
    return BARK_TRUE_WORDS.includes(barkStrip(barkText(value)).toLowerCase())
  }

  function barkVolume(value) {
    const number = barkNumber(value)
    if (number === null) return BARK_VOLUME_DEFAULT
    return Math.max(BARK_VOLUME_MIN, Math.min(BARK_VOLUME_MAX, Math.trunc(number)))
  }

  function barkTtl(value) {
    const number = barkNumber(value)
    if (number === null || number <= 0) return 0
    return Math.min(BARK_TTL_MAX, Math.trunc(number))
  }

  // One line: runs of white space become one space, control characters go, the length is cut.
  function barkLine(value) {
    const folded = barkText(value).split(BARK_SPACE_RUN).filter(Boolean).join(' ')
    const clean = Array.from(folded)
      .filter((character) => !/\p{Cc}/u.test(character))
      .join('')
    return Array.from(clean).slice(0, BARK_LINE_MAX).join('').replace(BARK_SPACE_END, '')
  }

  function barkSound(value) {
    const text = barkStrip(barkText(value))
    if (text === '') return ''
    return BARK_SOUND_PATTERN.test(text) ? text : undefined
  }

  function barkImage(value) {
    const text = barkStrip(barkText(value))
    if (text === '') return ''
    const fits = Array.from(text).length <= BARK_IMAGE_MAX
    return fits && BARK_IMAGE_PATTERN.test(text) ? text : undefined
  }

  // key: the name the panel keeps the value under, and sends to /api/update-notification-config.
  // server: the name in the configuration file, in /api/get-notification-config and in /api/test-bark.
  // fallback: what a missing or refused value becomes.  flag: the box is a check box.  sendOnTest: whether
  // the test push carries the value.
  function barkOption(key, server, fallback, read, extra) {
    return Object.assign({ key, server, fallback, read, flag: false, sendOnTest: true }, extra)
  }

  const BARK_OPTIONS = [
    barkOption('barkLevel', 'bark_level', 'default', barkChoice(BARK_LEVELS)),
    barkOption('barkVolume', 'bark_volume', BARK_VOLUME_DEFAULT, barkVolume),
    barkOption('barkSound', 'bark_sound', '', barkSound),
    barkOption('barkCall', 'bark_call', false, barkFlag, { flag: true }),
    barkOption('barkGroup', 'bark_group', '', barkLine),
    barkOption('barkIsArchive', 'bark_is_archive', 'default', barkArchive),
    barkOption('barkTtl', 'bark_ttl', 0, barkTtl),
    barkOption('barkSubtitle', 'bark_subtitle', '', barkLine),
    barkOption('barkImage', 'bark_image', '', barkImage),
    barkOption('barkMarkdown', 'bark_markdown', false, barkFlag, { flag: true }),
    // Not a parameter of the push: it decides whether the push of a task is taken back when the task ends.
    // The test push belongs to no task, so it does not carry it.
    barkOption('barkRetract', 'bark_retract', false, barkFlag, { flag: true, sendOnTest: false })
  ]

  // Every option of source, by the name the option has in it: 'server' (bark_level, the configuration file and
  // the server's answers) or 'key' (barkLevel, the panel).  A value that is missing or cannot be used is the
  // fallback.
  function readBarkOptions(source, name) {
    const options = {}
    for (const option of BARK_OPTIONS) {
      const value = option.read(source ? source[option[name]] : undefined)
      options[option.key] = value === undefined ? option.fallback : value
    }
    return options
  }

  // R1101: the sentences of the loop that change with the rounds nobody answered and with the kind of task
  // (prompt_switching.py).  The settings page of the Web UI reads them with the same rules (settings-manager.js,
  // R1100): a box shows what the server keeps, and the panel sends nothing else.  The white space is that of
  // Python's strip() (BARK_SPACE above) and a limit counts code points, as Python's len() does; a text that is
  // not longer than the limit in UTF-16 units cannot be longer in code points, so only a long text is walked.
  const RESUBMIT_MODES = ['escalate', 'rotate']
  const RESUBMIT_FOLLOWUPS_MAX = 20
  const SUFFIX_PRESETS_MAX = 20
  const PROMPT_TEXT_MAX = 100000
  const PRESET_PHASE_MAX = 32
  const PRESET_LABEL_MAX = 16

  function promptCut(text, max) {
    return text.length <= max ? text : Array.from(text).slice(0, max).join('')
  }

  function readResubmitMode(value) {
    if (typeof value === 'string') {
      const word = barkStrip(value).toLowerCase()
      if (RESUBMIT_MODES.includes(word)) return word
    }
    return RESUBMIT_MODES[0]
  }

  // Blank sentences go, the others stay as they are (a sentence may begin with a line break), 20 at most.
  function readResubmitFollowups(value) {
    const items = typeof value === 'string' ? [value] : value
    if (!Array.isArray(items)) return []
    const sentences = []
    for (const item of items) {
      if (typeof item !== 'string' || barkStrip(item) === '') continue
      sentences.push(promptCut(item, PROMPT_TEXT_MAX))
      if (sentences.length >= RESUBMIT_FOLLOWUPS_MAX) break
    }
    return sentences
  }

  // The loop phase or the tab name of a line: no white space at the ends, cut to the length the task keeps.
  function readPresetCondition(value, max) {
    return typeof value === 'string' ? promptCut(barkStrip(value), max) : ''
  }

  function isPlainObject(value) {
    return value !== null && typeof value === 'object' && !Array.isArray(value)
  }

  // A line with no phase, no tab name and no suffix is no line: it would only let an empty row of the editor
  // swallow the default suffix.
  function readSuffixPresets(value) {
    const items = isPlainObject(value) ? [value] : value
    if (!Array.isArray(items)) return []
    const presets = []
    for (const item of items) {
      if (!isPlainObject(item)) continue
      const preset = {
        phase: readPresetCondition(item.phase, PRESET_PHASE_MAX),
        label: readPresetCondition(item.label, PRESET_LABEL_MAX),
        suffix: typeof item.suffix === 'string' ? promptCut(item.suffix, PROMPT_TEXT_MAX) : ''
      }
      if (!preset.phase && !preset.label && !preset.suffix) continue
      presets.push(preset)
      if (presets.length >= SUFFIX_PRESETS_MAX) break
    }
    return presets
  }

  // The two lists of the panel.  key: the name on the server (and in /api/update-feedback-config).  read: the
  // reader above.  max: how many rows the server keeps.  first: the number the first row has in its title (the
  // resubmit prompt is round 1, so the first sentence is round 2).
  const PROMPT_LISTS = {
    followups: {
      key: 'resubmit_followups',
      read: readResubmitFollowups,
      max: RESUBMIT_FOLLOWUPS_MAX,
      first: 2
    },
    presets: {
      key: 'prompt_suffix_presets',
      read: readSuffixPresets,
      max: SUFFIX_PRESETS_MAX,
      first: 1
    }
  }

  return {
    BARK_ARCHIVE_MODES,
    BARK_IMAGE_MAX,
    BARK_LEVELS,
    BARK_LINE_MAX,
    BARK_OPTIONS,
    BARK_TTL_MAX,
    BARK_VOLUME_DEFAULT,
    BARK_VOLUME_MAX,
    BARK_VOLUME_MIN,
    OPTIONS_HEIGHT_MIN_PX,
    PRESET_LABEL_MAX,
    PRESET_PHASE_MAX,
    PROMPT_LISTS,
    PROMPT_TEXT_MAX,
    RESUBMIT_FOLLOWUPS_MAX,
    RESUBMIT_MODES,
    SUFFIX_PRESETS_MAX,
    applyThemeKindToDocument,
    clampOptionsHeight,
    collectImageFilesFromClipboard,
    detectMacLikePlatform,
    normalizeStoredOptionsHeight,
    readBarkOptions,
    readPresetCondition,
    readResubmitFollowups,
    readResubmitMode,
    readSuffixPresets,
    resolveOptionsHeightKey,
    resolveThemeKind
  }
})
