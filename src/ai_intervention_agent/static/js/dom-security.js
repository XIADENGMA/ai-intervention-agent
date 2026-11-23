function __domSecT(key, params) {
  try {
    if (
      typeof window !== 'undefined' &&
      window.AIIA_I18N &&
      typeof window.AIIA_I18N.t === 'function'
    ) {
      return window.AIIA_I18N.t(key, params)
    }
  } catch (_e) {

  }
  return key
}

function __domSecFormatNumber(value, options) {
  try {
    if (
      typeof window !== 'undefined' &&
      window.AIIA_I18N &&
      typeof window.AIIA_I18N.formatNumber === 'function'
    ) {
      return window.AIIA_I18N.formatNumber(value, options)
    }
  } catch (_e) {

  }
  var digits =
    options && typeof options.maximumFractionDigits === 'number' ? options.maximumFractionDigits : 2
  return Number(value).toFixed(digits)
}

class DOMSecurity {

  static clearContent(element) {
    if (!element) return
    while (element.firstChild) {
      element.removeChild(element.firstChild)
    }
  }

  static createNotification(title, message, type = 'info') {
    const notification = document.createElement('div')
    notification.className = 'in-page-notification'

    const content = document.createElement('div')
    content.className = 'in-page-notification-content'

    const titleElement = document.createElement('div')
    titleElement.className = 'in-page-notification-title'
    titleElement.textContent = title

    const messageElement = document.createElement('div')
    messageElement.className = 'in-page-notification-message'
    messageElement.textContent = message

    const closeButton = document.createElement('button')
    closeButton.className = 'in-page-notification-close'
    closeButton.textContent = '×'
    closeButton.setAttribute('aria-label', __domSecT('page.closeNotification'))

    content.appendChild(titleElement)
    content.appendChild(messageElement)
    content.appendChild(closeButton)
    notification.appendChild(content)

    return notification
  }

  static createImagePreview(imageItem, isLoading = false) {
    const previewElement = document.createElement('div')
    previewElement.className = 'image-preview-item'
    previewElement.id = `preview-${imageItem.id}`

    if (isLoading) {
      const loadingDiv = document.createElement('div')
      loadingDiv.className = 'image-loading'

      const spinner = document.createElement('div')
      spinner.className = 'loading-spinner'

      const text = document.createElement('div')
      text.textContent = __domSecT('status.processing')

      loadingDiv.appendChild(spinner)
      loadingDiv.appendChild(text)
      previewElement.appendChild(loadingDiv)
    } else {
      const img = document.createElement('img')
      img.src = imageItem.previewUrl
      img.alt = typeof imageItem.name === 'string' ? imageItem.name : ''
      img.className = 'image-preview-thumbnail'

      img.addEventListener('click', () => {
        try {
          if (typeof openImageModal === 'function') {
            const src = imageItem.previewUrl || imageItem.base64 || ''
            openImageModal(src, imageItem.name || '', imageItem.size || 0)
          }
        } catch (e) {
          console.warn('Open image preview failed:', e)
        }
      })

      const removeButton = document.createElement('button')
      removeButton.className = 'image-preview-remove'
      removeButton.textContent = '×'
      removeButton.setAttribute('aria-label', __domSecT('page.removeImage'))
      removeButton.onclick = () => removeImage(imageItem.id)

      const info = document.createElement('div')
      info.className = 'image-preview-info'
      info.textContent = __domSecT('status.sizeLabelKB', {
        name: imageItem.name,
        size: __domSecFormatNumber(imageItem.size / 1024, { maximumFractionDigits: 1 })
      })

      previewElement.appendChild(img)
      previewElement.appendChild(removeButton)
      previewElement.appendChild(info)
    }

    return previewElement
  }

  static async writeTextToClipboard(text) {
    const value = String(text)
    const clipboard = typeof navigator !== 'undefined' ? navigator.clipboard : null
    if (clipboard && typeof clipboard.writeText === 'function') {
      try {
        await clipboard.writeText(value)
        return true
      } catch (_e) {
        // Refused (permission, document not focused): the selection copy may still work.
      }
    }
    return DOMSecurity.copyThroughSelection(value)
  }

  static copyThroughSelection(value) {
    const previouslyFocused = document.activeElement
    const selection = typeof document.getSelection === 'function' ? document.getSelection() : null
    const savedRanges = []
    let helper = null
    try {
      if (selection) {
        for (let index = 0; index < selection.rangeCount; index += 1) {
          savedRanges.push(selection.getRangeAt(index))
        }
      }
      helper = document.createElement('textarea')
      helper.value = value
      helper.setAttribute('readonly', '')
      helper.setAttribute('aria-hidden', 'true')
      helper.style.position = 'fixed'
      helper.style.top = '-1000px'
      helper.style.left = '-1000px'
      helper.style.opacity = '0'
      document.body.appendChild(helper)
      helper.select()
      return document.execCommand('copy') === true
    } catch (_e) {
      return false
    } finally {
      if (helper && helper.parentNode) {
        helper.parentNode.removeChild(helper)
      }
      try {
        if (previouslyFocused && typeof previouslyFocused.focus === 'function') {
          previouslyFocused.focus({ preventScroll: true })
        }
        if (selection && savedRanges.length > 0) {
          selection.removeAllRanges()
          for (const range of savedRanges) {
            selection.addRange(range)
          }
        }
      } catch (_e2) {
        // Restoring focus and selection is best effort; the copy itself already has its result.
      }
    }
  }

  static createCopyButton(targetText) {
    const button = document.createElement('button')
    button.className = 'copy-button'

    const copyIconSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="currentColor" style="width: 14px; height: 14px; margin-right: 4px; vertical-align: middle;"><path fill-rule="evenodd" clip-rule="evenodd" d="M10.5 3C11.3284 3 12 3.67157 12 4.5V5.5H13C13.8284 5.5 14.5 6.17157 14.5 7V13C14.5 13.8284 13.8284 14.5 13 14.5H7C6.17157 14.5 5.5 13.8284 5.5 13V11.5H4.5C3.67157 11.5 3 10.8284 3 10V4C3 3.17157 3.67157 2.5 4.5 2.5H10.5V3ZM5.5 10.5V13C5.5 13.5523 5.94772 14 6.5 14H13C13.5523 14 14 13.5523 14 13V7C14 6.44772 13.5523 6 13 6H12V10C12 10.8284 11.3284 11.5 10.5 11.5H5.5ZM3.5 4C3.5 3.44772 3.94772 3 4.5 3H10.5C11.0523 3 11.5 3.44772 11.5 4V10C11.5 10.5523 11.0523 11 10.5 11H4.5C3.94772 11 3.5 10.5523 3.5 10V4Z"/></svg>`

    const checkIconSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="currentColor" style="width: 14px; height: 14px; margin-right: 4px; vertical-align: middle;"><path fill-rule="evenodd" clip-rule="evenodd" d="M13.7803 4.21967C14.0732 4.51256 14.0732 4.98744 13.7803 5.28033L6.78033 12.2803C6.48744 12.5732 6.01256 12.5732 5.71967 12.2803L2.21967 8.78033C1.92678 8.48744 1.92678 8.01256 2.21967 7.71967C2.51256 7.42678 2.98744 7.42678 3.28033 7.71967L6.25 10.6893L12.7197 4.21967C13.0126 3.92678 13.4874 3.92678 13.7803 4.21967Z"/></svg>`

    const errorIconSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="currentColor" style="width: 14px; height: 14px; margin-right: 4px; vertical-align: middle;"><path fill-rule="evenodd" clip-rule="evenodd" d="M4.21967 4.21967C4.51256 3.92678 4.98744 3.92678 5.28033 4.21967L8 6.93934L10.7197 4.21967C11.0126 3.92678 11.4874 3.92678 11.7803 4.21967C12.0732 4.51256 12.0732 4.98744 11.7803 5.28033L9.06066 8L11.7803 10.7197C12.0732 11.0126 12.0732 11.4874 11.7803 11.7803C11.4874 12.0732 11.0126 12.0732 10.7197 11.7803L8 9.06066L5.28033 11.7803C4.98744 12.0732 4.51256 12.0732 4.21967 11.7803C3.92678 11.4874 3.92678 11.0126 4.21967 10.7197L6.93934 8L4.21967 5.28033C3.92678 4.98744 3.92678 4.51256 4.21967 4.21967Z"/></svg>`

    const escapeText = value =>
      String(value)
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')

    const idleHtml = () => {
      const label = __domSecT('page.copyCode')
      const text = label === 'page.copyCode' ? '' : escapeText(label)
      return `${copyIconSvg}<span data-i18n="page.copyCode">${text}</span>`
    }

    button.innerHTML = idleHtml()
    button.setAttribute('aria-label', __domSecT('page.copyCode'))
    button.setAttribute('data-i18n-aria-label', 'page.copyCode')

    let restoreTimer = null

    const showFeedback = (html, stateClass) => {
      clearTimeout(restoreTimer)
      button.innerHTML = html
      button.classList.remove('copied', 'error')
      button.classList.add(stateClass)
      restoreTimer = setTimeout(() => {
        restoreTimer = null
        button.innerHTML = idleHtml()
        button.classList.remove('copied', 'error')
      }, 2000)
    }

    button.addEventListener('click', async () => {
      if (!(await DOMSecurity.writeTextToClipboard(targetText))) {
        showFeedback(`${errorIconSvg}${escapeText(__domSecT('page.copyFailed'))}`, 'error')
        return
      }
      showFeedback(`${checkIconSvg}${escapeText(__domSecT('page.copied'))}`, 'copied')
    })

    return button
  }

  // Tab / Shift+Tab focus trap of a modal panel (WAI-ARIA dialog pattern): on the last
  // visible control Tab wraps to the first, on the first Shift+Tab wraps to the last. One
  // pass over the NodeList, no Array.prototype.filter; a control counts when
  // it is rendered (offsetParent !== null) and not aria-hidden. Any other key is ignored.
  // The code-paste dialog and the settings panel share this one implementation.
  static trapTabFocus(panel, event) {
    if (!panel || !event || event.key !== 'Tab') return
    const focusables = panel.querySelectorAll(
      'button:not([disabled]),[href],input:not([disabled]):not([type="hidden"]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])'
    )
    let first = null
    let last = null
    const focusableCount = focusables && Number.isFinite(focusables.length) ? focusables.length : 0
    for (let i = 0; i < focusableCount; i += 1) {
      const el = focusables[i]
      if (!el || el.offsetParent === null || el.hasAttribute('aria-hidden')) {
        continue
      }
      if (!first) first = el
      last = el
    }
    if (!first || !last) return
    const active = document.activeElement
    if (event.shiftKey && active === first) {
      event.preventDefault()
      last.focus()
    } else if (!event.shiftKey && active === last) {
      event.preventDefault()
      first.focus()
    }
  }

  // Emphasis next to Chinese, Japanese and Korean text, as a ``marked`` extension for
  // ``marked.use(...)``; null when this ``marked`` has no ``emStrong`` tokenizer to build on.
  //
  // CommonMark lets a run of ``*`` close only when it is right-flanking, and a run with
  // punctuation on one side and a letter on the other is flanking on one side only. These
  // languages put no spaces between words, so "a bold sentence that ends in a full-width colon
  // or a closing quote, then more text" never closed: the asterisks were printed. A Han,
  // Hiragana, Katakana, Hangul or Bopomofo letter now counts as the other side of that punctuation (the
  // CJK-friendly amendment to CommonMark, commonmark-spec#650):
  //  - opening: the letter before a run of ``*`` counts as a space, so the run may open when
  //    punctuation follows it;
  //  - closing: the punctuation before a run of ``*`` that is followed by such a letter is shown
  //    to ``marked`` as a letter, so the run may close. The letter has as many UTF-16 units as
  //    the character it replaces: ``emStrong`` cuts the masked text from its end, so a copy that
  //    is shorter or longer would move the end of an emphasis that closes before that character.
  // Text without a CJK letter next to a run of ``*`` goes to ``marked``'s own tokenizer with
  // the arguments it was given, so its output does not change. Only the argument that goes to
  // ``emStrong`` is rewritten, never the text the lexer keeps, so links, code and strikethrough
  // see the original. It relies on the ``emStrong(src, maskedSrc, prevChar)`` signature that
  // ``marked`` 15 and 18 share. A side effect is speed: a run that could not close made
  // ``marked`` search the rest of the text for a closer every time (80,000 characters of an
  // ideographic full stop, two stars and a Han letter took 84 s); now such a run closes at once.
  //
  // The same extension keeps ``marked`` from freezing on emphasis and strikethrough that cannot
  // close. To find the end of ``*a`` or ``~~a``, ``marked`` searches the rest of the
  // paragraph for a closer, and does it again for every opener that finds none: 48,000
  // characters of ``*a `` repeated took 13 s, 128,000 took 40 s, and a run of 50,000 asterisks
  // (a model that loops can write one) took seconds. A size limit cannot stop that: a paragraph
  // that costs a second is a few thousand characters long, and 48,000 characters of ordinary
  // Markdown take 9 ms. So the work is counted, in characters. Every call that searches adds the
  // length of what it searched (the rest of the text when it found nothing, the emphasis when
  // it did) and the length of the run of delimiters it started from; calls that stop at once
  // (``snake_case``, ``a*(b)``, a lone ``*`` before a space) add almost nothing. The count
  // starts again with every ``marked.parse`` (a ``preprocess`` hook). Once it passes
  // ``scanBudget`` (10,000,000 characters, a third of a second: what 200 openers that find no
  // closer cost in a paragraph of 100,000 characters) the ``*``, ``_`` and ``~`` in the rest of
  // that text are plain characters. Headings, lists, tables, links and code are not touched, and
  // a text that stays below the limit renders exactly as before. The count needs
  // ``marked.Hooks`` for the reset: a ``marked`` without it gets no count (a count that
  // nothing resets would carry over from one text to the next), and without a ``del`` tokenizer
  // strikethrough is not counted. Two more
  // quadratic cases, which have nothing to do with a closer, are cut off below (the long runs).
  static cjkFriendlyEmphasis(marked, scanBudget = 10000000) {
    const original = marked && marked.Tokenizer && marked.Tokenizer.prototype.emStrong
    if (typeof original !== 'function') return null
    const originalDel = marked.Tokenizer.prototype.del
    const star = 42
    const underscore = 95
    const tilde = 126
    const cjk = new RegExp(
      '[\\p{Script=Han}\\p{Script=Hiragana}\\p{Script=Katakana}\\p{Script=Hangul}\\p{Script=Bopomofo}\\u30FC]',
      'u'
    )
    const punct = new RegExp('^[\\p{P}\\p{S}]$', 'u')
    const alnum = new RegExp('^[\\p{L}\\p{N}]$', 'u')
    const blank = /^\s$/u
    const pointBefore = (text, at) => {
      const low = text.charCodeAt(at - 1)
      if (low >= 0xdc00 && low <= 0xdfff && at >= 2) {
        const high = text.charCodeAt(at - 2)
        if (high >= 0xd800 && high <= 0xdbff) return text.slice(at - 2, at)
      }
      return text.slice(at - 1, at)
    }
    // The masked text of one inline run is the same string for every emStrong call that
    // reads it: it is rewritten once, then looked up (a few entries, so nested runs fit).
    const rewritten = new Map()
    const rewrite = (masked) => {
      let entry = rewritten.get(masked)
      if (entry) return entry
      let pieces = null
      let copied = 0
      let at = masked.indexOf('*')
      while (at !== -1) {
        let end = at + 1
        while (end < masked.length && masked.charCodeAt(end) === star) end += 1
        if (at > 0 && end < masked.length && cjk.test(String.fromCodePoint(masked.codePointAt(end)))) {
          const before = pointBefore(masked, at)
          // a letter with as many code units as the punctuation it replaces
          if (punct.test(before)) {
            if (pieces === null) pieces = []
            pieces.push(masked.slice(copied, at - before.length), before.length === 1 ? 'a' : '\u{1d41a}')
            copied = at
          }
        }
        at = masked.indexOf('*', end)
      }
      if (pieces !== null) pieces.push(masked.slice(copied))
      entry = { text: pieces === null ? masked : pieces.join(''), changed: pieces !== null }
      if (rewritten.size >= 16) rewritten.clear()
      rewritten.set(masked, entry)
      return entry
    }
    // The work done so far in the text that is being parsed (see above), in characters.
    let spent = 0
    const counting = typeof marked.Hooks === 'function'
    // Whether ``marked`` goes on to search for a closer (the part that takes time) after the run
    // of ``run`` delimiters that starts ``src``. It decides from the character after the run and
    // the one before it, and only the calls that surely stop at once say no here.
    const searches = (src, run, delimiter, before) => {
      if (delimiter === tilde && run > 2) return false
      if (run >= src.length) return false
      const next = String.fromCodePoint(src.codePointAt(run))
      if (blank.test(next)) return false
      // underscore inside a word does not start emphasis
      if (delimiter === underscore && alnum.test(before)) return false
      // punctuation after the run and a letter before it: it cannot open
      return !(next !== '~' && punct.test(next) && alnum.test(before))
    }
    // Calls ``tokenize`` (marked's own emStrong or del) for the delimiter that starts ``src`` and
    // counts what that costs; ``false`` when ``marked`` would stop at once, so that it goes on
    // as it always did.
    const measured = (that, tokenize, src, masked, before, delimiter) => {
      let run = 1
      const longest = delimiter === tilde ? 3 : src.length
      while (run < longest && src.charCodeAt(run) === delimiter) run += 1
      spent += run
      if (!searches(src, run, delimiter, before)) return false
      const token = tokenize.call(that, src, masked, before)
      spent += token ? token.raw.length : src.length
      return token
    }
    const tokenizer = {
      emStrong(src, maskedSrc, prevChar) {
        const delimiter = src.charCodeAt(0)
        if (delimiter !== star && delimiter !== underscore) return false
        // the count is spent: no more emphasis in this text (``undefined``: not a token, and
        // marked does not ask the tokenizer it replaces)
        if (counting && spent > scanBudget) return undefined
        let before = prevChar
        let text = maskedSrc
        let changed = false
        if (delimiter === star) {
          const index = maskedSrc.length - src.length
          const previous = index > 0 ? pointBefore(maskedSrc, index) : ''
          if (previous && cjk.test(previous)) before = ' '
          const masked = rewrite(maskedSrc)
          changed = masked.changed
          text = masked.text
        }
        if (counting) return measured(this, original, src, text, before, delimiter)
        if (before === prevChar && !changed) return false
        return original.call(this, src, text, before)
      },
    }
    // ``marked``'s text rule looks ahead, from every character it takes, over the run of letters,
    // digits and ``.!#$%&'*+/=?_`{|}~-`` that follows (for an e-mail address), and it stops at
    // every ``*``, ``_`` and ``!`` it meets: a run of those without a space costs the square of
    // its length (8,000 asterisks 50 ms, 128,000 asterisks 10 s, 192,000 characters of ``x_y_z_``
    // 20 s). A run of ``longRun`` characters or more that reaches ``inlineText``, that is, one that
    // nothing else took, is taken whole as text. Nothing that starts inside a run that long, with
    // no space in it (emphasis, a code span, the ``!`` of an image), is Markdown: it is a blob of
    // base64 or hex, not a sentence.
    const longRun = 1024
    const blob = new RegExp("[A-Za-z0-9.!#$%&'*+\\/=?_`{|}~-]{" + longRun + ',}', 'y')
    if (typeof marked.Tokenizer.prototype.inlineText === 'function') {
      tokenizer.inlineText = function (src) {
        if (src.length < longRun) return false
        blob.lastIndex = 0
        const found = blob.exec(src)
        if (found === null) return false
        return { type: 'text', raw: found[0], text: found[0] }
      }
    }
    const extension = { tokenizer }
    if (counting) {
      if (typeof originalDel === 'function') {
        tokenizer.del = function (src, maskedSrc, prevChar) {
          if (src.charCodeAt(0) !== tilde) return false
          if (spent > scanBudget) return undefined
          return measured(this, originalDel, src, maskedSrc, prevChar, tilde)
        }
      }
      // A run of spaces this long is cut to just below ``longRun``: ``marked`` looks ahead over it
      // once for every one of its characters (32,000 spaces cost 0.4 s, 128,000 cost 7 s), and the
      // page cannot show the difference.
      const spaces = ' '.repeat(longRun)
      extension.hooks = {
        preprocess(markdown) {
          spent = 0
          if (typeof markdown !== 'string') return markdown
          let at = markdown.indexOf(spaces)
          if (at === -1) return markdown
          let shortened = ''
          let copied = 0
          while (at !== -1) {
            let end = at + longRun
            while (end < markdown.length && markdown.charCodeAt(end) === 32) end += 1
            shortened += markdown.slice(copied, at) + spaces.slice(1)
            copied = end
            at = markdown.indexOf(spaces, end)
          }
          return shortened + markdown.slice(copied)
        },
      }
    }
    return extension
  }

  // Raw HTML in an agent's message is shown as text, as a ``marked`` extension for
  // ``marked.use(...)``: every tag, comment, declaration and processing instruction comes out
  // escaped, exactly as the agent wrote it, and only ``<br>`` / ``<br/>`` / ``<br />`` (any
  // case) is a line break. The VS Code panel has its own copy of this, so the page and the panel
  // show one message the same way. Before, this page dropped inline tags and swallowed a block of
  // HTML together with the lines after it (up to the next blank line).
  //  - the block-level ``html`` tokenizer is turned off, so a line that starts with a tag is an
  //    ordinary paragraph: the Markdown inside it works;
  //  - the ``html`` renderer escapes what is left (the inline tags); ``token.block`` is a
  //    safety net for a ``marked`` whose tokenizer cannot be turned off.
  // The caller applies it after the configuration that drops raw HTML, so a ``marked`` that
  // refuses part of it keeps that configuration.
  static rawHtmlAsText() {
    const lineBreak = /^<br\s*\/?>$/i
    const escapeText = text =>
      text
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;')
    return {
      renderer: {
        html(token) {
          const text = (token && token.text) || ''
          if (lineBreak.test(text)) return '<br>'
          const shown = escapeText(text)
          return token && token.block ? '<p>' + shown.replace(/\n/g, '<br>') + '</p>\n' : shown
        },
      },
      tokenizer: {
        html() {
          return undefined
        },
      },
    }
  }

  // ``marked`` slows down sharply on some long inputs: 200,000 characters of nested list markers
  // take about three seconds, and 1,000,000 characters take more than twelve. A message with more
  // characters than this is shown as plain text, not as Markdown. The VS Code panel has its own
  // copy of this limit.
  static MARKDOWN_MAX_CHARS = 200000

  static exceedsMarkdownLimit(text) {
    return typeof text === 'string' && text.length > DOMSecurity.MARKDOWN_MAX_CHARS
  }

  // The plain-text view of a message: one ``<pre><code>`` block that holds the text exactly as
  // the agent wrote it. The block is built with ``textContent``, so no part of the message becomes
  // markup. The style sheet wraps long lines in ``.markdown-content pre code``.
  static plainTextBlock(text) {
    const pre = document.createElement('pre')
    pre.className = 'aiia-plain-prompt'
    const code = document.createElement('code')
    code.textContent = String(text)
    pre.appendChild(code)
    return pre
  }

  static replaceContent(element, content) {
    if (!element) return

    this.clearContent(element)

    if (content instanceof DocumentFragment || content instanceof HTMLElement) {
      element.appendChild(content)
    }
  }
}

window.DOMSecurity = DOMSecurity
