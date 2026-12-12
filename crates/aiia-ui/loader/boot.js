// Loads the WebAssembly app of the page.
//
// The page names this file with `?v=HASH`. The glue and the module are fetched with the same
// hash, so they cannot come from two builds. `cargo xtask build-ui` writes this file next to
// `app.js` and `app_bg.wasm`.
const version = new URL(import.meta.url).searchParams.get("v");
const suffix = version ? `?v=${encodeURIComponent(version)}` : "";

// Notification bodies are stripped by this function. The page CSP forbids `new Function`, so the
// wasm glue calls the global instead of compiling the rules itself. The rules are the ones in
// `crates/aiia-ui/src/notifications/strip_markdown.inc.js`. This runs before the glue starts, so a
// notification delivered while the page is starting already has the helper.
(() => {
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

  globalThis.AIIA_stripMarkdown = stripMarkdown
})()

try {
  const glue = await import(`./app.js${suffix}`);
  await glue.default({
    module_or_path: new URL(`./app_bg.wasm${suffix}`, import.meta.url),
  });
} catch (error) {
  console.error("[aiia] the page code did not load", error);
  showFailure();
}

// Nothing else will fill the page now: a file is missing, or the browser does not run
// WebAssembly. Say so on the page, in the form of the error screen of the app
// (`crates/aiia-ui/src/boot.rs`): the same id, `role="alert"`, English text because no
// translation exists yet. The button reloads the page.
function showFailure() {
  const screen = document.createElement("div");
  screen.id = "aiia-boot-error";
  screen.setAttribute("role", "alert");
  screen.style.cssText =
    "position:fixed;inset:0;z-index:2147483647;padding:2rem;background:#fff;color:#b00020;" +
    "font:16px/1.5 system-ui,sans-serif;overflow:auto";
  const text = document.createElement("p");
  text.textContent =
    "The page code did not load. Reload the page. If it fails again, check that the browser allows WebAssembly.";
  const reload = document.createElement("button");
  reload.type = "button";
  reload.textContent = "Reload";
  reload.addEventListener("click", () => location.reload());
  screen.append(text, reload);
  document.body.append(screen);
}
