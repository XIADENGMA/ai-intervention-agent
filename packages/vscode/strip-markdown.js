/** Shared NotificationManager.stripMarkdown for VS Code host + panel notify paths (R1127).
 * Generated from crates/aiia-ui/src/notifications/strip_markdown.inc.js by scripts/sync_vscode_strip_markdown.py — do not edit by hand.
 */
;(function () {
const NOTIFICATION_MARKDOWN_FENCE =
  /^[ \t]{0,3}(\x60{3,}|~{3,})[^\x60\n]*$(?:\n([\s\S]*?)(?:^[ \t]{0,3}\1[\x60~]*[ \t]*$|(?![\s\S])))?/gm
const NOTIFICATION_MARKDOWN_HELD = /\\([\\\x60*_{}[\]()#+\-.!~<>|])|(\x60+)([^\x60][\s\S]*?)\2(?!\x60)/g
const NOTIFICATION_MARKDOWN_RULES = [
  [/^[ \t]{0,3}(?:>[ \t]?)+/gm, ''],
  [/^[ \t]*([-*_])(?:[ \t]*\1){2,}[ \t]*$/gm, ''],
  [/^(?=[^|\n]*\|)(?=[^\n-]*-)[|:\- \t]+$/gm, ''],
  [/^[ \t]*\|(.*)$/gm, (_all, row) => row.replace(/\|/g, ' ')],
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
      const held = []
      const hold = words => `\uE000${held.push(words) - 1}\uE001`
      let text = raw.replace(/[\uE000\uE001]/g, '').replace(/\r\n?/g, '\n')
      text = text.replace(NOTIFICATION_MARKDOWN_FENCE, (_all, _fence, code) => hold((code || '').replace(/\n$/, '')))
      text = text.replace(NOTIFICATION_MARKDOWN_HELD, (_all, escaped, _ticks, code) => hold(escaped || code.trim()))
      text = text.replace(/\x60+/g, '')
      for (const [pattern, replacement] of NOTIFICATION_MARKDOWN_RULES) {
        text = text.replace(pattern, replacement)
      }
      return text.replace(/\uE000(\d+)\uE001/g, (_all, index) => held[Number(index)])
    } catch (_error) {
      return raw
    }
}

if (typeof module !== 'undefined' && module.exports) {
  module.exports = { stripMarkdown }
}
if (typeof globalThis !== 'undefined') {
  globalThis.AIIA_stripMarkdown = stripMarkdown
}
})()
