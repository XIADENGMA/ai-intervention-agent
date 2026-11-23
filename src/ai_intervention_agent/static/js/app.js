(function redirectZeroHostToLoopback() {
  try {
    const url = new URL(window.location.href);
    if (url.hostname === "0.0.0.0") {
      url.hostname = "127.0.0.1";
      console.warn(
        `Detected 0.0.0.0 host; auto-redirecting to ${url.origin} (avoids browser compatibility issues).`,
      );
      window.location.replace(url.toString());
    }
  } catch (e) {

  }
})();

window.addEventListener("error", function (event) {
  console.error("[global error]", event.error || event.message);
});
window.addEventListener("unhandledrejection", function (event) {
  console.error("[unhandled rejection]", event.reason);
});

function fetchWithTimeout(url, options, timeoutMs) {
  var userSignal = options && options.signal;
  var hasTimeout = typeof timeoutMs === "number" && timeoutMs > 0;

  if (!hasTimeout) {
    return fetch(url, options);
  }

  var hasAbortAny =
    typeof AbortSignal !== "undefined" && typeof AbortSignal.any === "function";
  var hasAbortTimeout =
    typeof AbortSignal !== "undefined" &&
    typeof AbortSignal.timeout === "function";

  if (hasAbortTimeout && (!userSignal || hasAbortAny)) {
    var timeoutSignal = AbortSignal.timeout(timeoutMs);
    var mergedSignal = userSignal
      ? AbortSignal.any([userSignal, timeoutSignal])
      : timeoutSignal;
    var mergedNative = Object.assign({}, options || {}, {
      signal: mergedSignal,
    });
    return fetch(url, mergedNative);
  }

  if (typeof AbortController === "undefined") {
    return fetch(url, options);
  }

  var controller = new AbortController();
  var timer = setTimeout(function () {
    controller.abort();
  }, timeoutMs);

  function onUserAbort() {
    controller.abort();
  }
  if (userSignal) {
    if (userSignal.aborted) {
      controller.abort();
    } else {
      userSignal.addEventListener("abort", onUserAbort, { once: true });
    }
  }

  var mergedFallback = Object.assign({}, options || {}, {
    signal: controller.signal,
  });
  return fetch(url, mergedFallback).finally(function () {
    clearTimeout(timer);
    if (userSignal) {
      userSignal.removeEventListener("abort", onUserAbort);
    }
  });
}

let config = null;

function t(key, params) {
  try {
    if (window.AIIA_I18N && typeof window.AIIA_I18N.t === "function") {
      return window.AIIA_I18N.t(key, params);
    }
  } catch (_e) {

  }
  return key;
}

if (typeof window.__aiiaMarkedSecurityConfigured === "undefined") {
  window.__aiiaMarkedSecurityConfigured = false;
}

function configureMarkedSecurity() {
  if (window.__aiiaMarkedSecurityConfigured) return;
  if (typeof marked === "undefined" || !marked) return;

  try {
    if (typeof marked.use === "function") {
      marked.use({
        renderer: {

          html() {
            return "";
          },
        },
        // After the tag that opens a <code>, <pre>, <kbd> or <script> run, marked stops escaping the text (it
        // expects that tag to come out as HTML). Here the tag never does, so the text after it went in as it
        // was written: "t <code><img src=x onerror=alert(1) more" became a real <img onerror>.
        walkTokens(token) {
          if (token.type === "text" && token.escaped) token.escaped = false;
        },
      });
    }

    if (typeof marked.setOptions === "function") {
      // breaks: a single line break of the message is a line break on the page, as it is in the panel
      // (the panel's own marked has ``breaks: true`` too)
      marked.setOptions({ mangle: false, headerIds: false, breaks: true });
    }

    // raw HTML in the message is shown as text instead of dropped, as in the panel;
    // its own try, so that a marked that cannot take it keeps the configuration above (which drops it)
    try {
      const rawHtmlAsText =
        window.DOMSecurity && typeof window.DOMSecurity.rawHtmlAsText === "function"
          ? window.DOMSecurity.rawHtmlAsText()
          : null;
      if (rawHtmlAsText && typeof marked.use === "function") marked.use(rawHtmlAsText);
    } catch (e) {
      console.warn("marked raw HTML config failed (ignored):", e);
    }

    // bold and italic next to Chinese, Japanese and Korean text, as in the panel; its own try, so that
    // a marked that cannot take the extension still keeps the security configuration above
    try {
      const cjkFriendly =
        window.DOMSecurity && typeof window.DOMSecurity.cjkFriendlyEmphasis === "function"
          ? window.DOMSecurity.cjkFriendlyEmphasis(marked)
          : null;
      if (cjkFriendly && typeof marked.use === "function") marked.use(cjkFriendly);
    } catch (e) {
      console.warn("marked CJK emphasis config failed (ignored):", e);
    }

    window.__aiiaMarkedSecurityConfigured = true;
  } catch (e) {
    console.warn("marked security config failed (ignored):", e);
  }
}

configureMarkedSecurity();

const HOURGLASS_ANIMATION_URL = "/static/lottie/sprout.json";

let hourglassAnimation = null;
let _lottieLoadPromise = null;
let _hourglassDataPromise = null;
let _hourglassDataText = null;
let _hourglassPalette = null;
let _hourglassObserver = null;
let _hourglassThemeTimer = null;
let _hourglassLifecycleToken = 0;
let _hourglassLifecycleDisposed = false;
let _hourglassLifecycleRetired = false;
let _hourglassLifecycleHandlersInstalled = false;

// The loops of the no-task page (the sprout, the three dots) only say "still waiting", and nobody is served by
// them while the page is hidden or its window is not the one in front: then they stand still where they are
// (.aiia-ambient-paused on <html> for the CSS ones, pause() for the sprout) and go on from there. Focus is
// known from events and never from document.hasFocus(): that is false for good in embedded views that never take
// focus, and a loop frozen for good is worse than one that runs when it need not. So a page that was not told it
// lost focus keeps animating, and a page that is shown again, restored from the back/forward cache or used (a
// click, a key, a tap) is in front, whatever the last blur said.
const AMBIENT_PAUSED_CLASS = "aiia-ambient-paused";
const AMBIENT_INTERACTION_EVENTS = ["pointerdown", "keydown"];
let _ambientWindowFocused = true;

function _ambientAnimationsPaused() {
  return !!(typeof document !== "undefined" && document.hidden) || !_ambientWindowFocused;
}

function _syncAmbientClass() {
  try {
    const root = document.documentElement;
    if (_ambientAnimationsPaused()) {
      root.classList.add(AMBIENT_PAUSED_CLASS);
    } else {
      root.classList.remove(AMBIENT_PAUSED_CLASS);
    }
  } catch (_e) {

  }
}

function _syncAmbientAnimations() {
  _syncAmbientClass();
  _syncHourglassPlayback();
}

function _setAmbientWindowFocused(focused) {
  if (_ambientWindowFocused === focused) return;
  _ambientWindowFocused = focused;
  _syncAmbientAnimations();
}

function _isHourglassLifecycleActive(container, token) {
  if (_hourglassLifecycleDisposed) return false;
  if (token !== _hourglassLifecycleToken) return false;
  if (typeof document !== "undefined" && document.hidden) return false;
  if (!container) return false;
  try {
    if (container.isConnected === false) return false;
  } catch (_e) {

  }
  try {
    if (
      document.body &&
      typeof document.body.contains === "function" &&
      !document.body.contains(container)
    ) {
      return false;
    }
  } catch (_e) {

  }
  return true;
}

function _disconnectHourglassObserver() {
  try {
    if (_hourglassObserver) _hourglassObserver.disconnect();
  } catch (_e) {

  }
  _hourglassObserver = null;
}

function _clearHourglassLifecycleTimers() {
  try {
    if (_hourglassThemeTimer) clearTimeout(_hourglassThemeTimer);
  } catch (_e) {

  }
  _hourglassThemeTimer = null;
}

function destroyHourglassAnimation() {
  try {
    if (hourglassAnimation) hourglassAnimation.destroy();
  } catch (_e) {

  }
  hourglassAnimation = null;
  _hourglassPalette = null;
}

function disposeHourglassAnimationLifecycle() {
  _hourglassLifecycleDisposed = true;
  _hourglassLifecycleToken += 1;
  _disconnectHourglassObserver();
  _clearHourglassLifecycleTimers();
  destroyHourglassAnimation();
}

function installHourglassAnimationLifecycleHandlers() {
  if (_hourglassLifecycleHandlersInstalled) return;
  _hourglassLifecycleHandlersInstalled = true;

  try {
    window.addEventListener("pagehide", function () {
      disposeHourglassAnimationLifecycle();
    });
  } catch (_e) {

  }

  try {
    window.addEventListener("pageshow", function (event) {
      if (!event || !event.persisted) return;
      if (typeof document !== "undefined" && document.hidden) return;
      _ambientWindowFocused = true;
      _syncAmbientClass();
      initHourglassAnimation();
    });
  } catch (_e) {

  }

  try {
    document.addEventListener("visibilitychange", function () {
      if (document.hidden) {
        _syncAmbientAnimations();
      } else {
        // Chrome reports the window's focus after the page is shown again; do not wait for it.
        _ambientWindowFocused = true;
        _syncAmbientClass();
        initHourglassAnimation();
      }
    });
  } catch (_e) {

  }

  try {
    window.addEventListener("blur", function () {
      _setAmbientWindowFocused(false);
    });
    window.addEventListener("focus", function () {
      _setAmbientWindowFocused(true);
    });
    AMBIENT_INTERACTION_EVENTS.forEach(function (type) {
      window.addEventListener(
        type,
        function () {
          _setAmbientWindowFocused(true);
        },
        { capture: true, passive: true },
      );
    });
  } catch (_e) {

  }

  _syncAmbientClass();
}

function retireHourglassAnimation() {
  _hourglassLifecycleRetired = true;
  disposeHourglassAnimationLifecycle();
}

function _currentHourglassPalette() {
  return document.documentElement.getAttribute("data-theme") === "light"
    ? "light"
    : "dark";
}

function _invertLottieRgb(rgba) {
  const inverted = rgba.slice();
  for (let i = 0; i < 3 && i < inverted.length; i += 1) {
    inverted[i] = 1 - inverted[i];
  }
  return inverted;
}

function _invertLottieColors(node) {
  if (Array.isArray(node)) {
    if (typeof node[0] === "number") return node;
    for (const child of node) _invertLottieColors(child);
    return node;
  }
  if (!node || typeof node !== "object") return node;
  if ((node.ty === "fl" || node.ty === "st") && node.c && node.c.k) {
    const stops = node.c.k;
    if (typeof stops[0] === "number") {
      node.c.k = _invertLottieRgb(stops);
    } else if (Array.isArray(stops)) {
      for (const keyframe of stops) {
        if (Array.isArray(keyframe.s)) keyframe.s = _invertLottieRgb(keyframe.s);
        if (Array.isArray(keyframe.e)) keyframe.e = _invertLottieRgb(keyframe.e);
      }
    }
  }
  for (const key of Object.keys(node)) _invertLottieColors(node[key]);
  return node;
}

function _hourglassAnimationData(text, palette) {
  const data = JSON.parse(text);
  return palette === "dark" ? _invertLottieColors(data) : data;
}

function _ensureHourglassData() {
  if (_hourglassDataText) return Promise.resolve(_hourglassDataText);
  if (_hourglassDataPromise) return _hourglassDataPromise;
  _hourglassDataPromise = fetch(HOURGLASS_ANIMATION_URL)
    .then((response) => {
      if (!response.ok) throw new Error("HTTP " + response.status);
      return response.text();
    })
    .then((text) => {
      JSON.parse(text);
      _hourglassDataText = text;
      return text;
    })
    .catch((error) => {
      console.warn("Sprout animation data failed to load:", error);
      return null;
    })
    .then((text) => {
      _hourglassDataPromise = null;
      return text;
    });
  return _hourglassDataPromise;
}

function _syncHourglassPlayback() {
  const animation = hourglassAnimation;
  if (!animation || !animation.isLoaded) return;
  const container = document.getElementById("hourglass-lottie");
  const shown =
    !_ambientAnimationsPaused() &&
    !!container &&
    container.offsetWidth > 0 &&
    container.offsetHeight > 0;
  try {
    if (shown) {
      animation.resize();
      animation.play();
    } else {
      animation.pause();
    }
  } catch (_e) {

  }
}

function _observeHourglassContainer(container) {
  if (typeof ResizeObserver !== "function") return;
  _disconnectHourglassObserver();
  try {
    _hourglassObserver = new ResizeObserver(() => _syncHourglassPlayback());
    _hourglassObserver.observe(container);
  } catch (_e) {
    _hourglassObserver = null;
  }
}

function renderSproutFallback(container) {
  if (!container) return;
  try {

    container.textContent = "";
    container.innerHTML = `
      <svg
        width="48"
        height="48"
        viewBox="0 0 48 48"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        aria-hidden="true"
        style="display:block; width:48px; height:48px;"
      >
        <style>
          @keyframes sproutGrow {
            0%   { transform: translateY(6px) scale(0.86); opacity: 0.65; }
            50%  { transform: translateY(0px) scale(1);    opacity: 1; }
            100% { transform: translateY(6px) scale(0.86); opacity: 0.65; }
          }
          @keyframes leafWiggle {
            0%,100% { transform: rotate(-6deg); }
            50%     { transform: rotate(6deg); }
          }
          .sprout-root { transform-origin: 24px 42px; animation: sproutGrow 1.6s ease-in-out infinite; }
          .leaf-left  { transform-origin: 18px 18px; animation: leafWiggle 1.6s ease-in-out infinite; }
          .leaf-right { transform-origin: 30px 18px; animation: leafWiggle 1.6s ease-in-out infinite reverse; }
        </style>
        <g class="sprout-root">
          <path d="M24 42V20" stroke="currentColor" stroke-width="3" stroke-linecap="round"/>
          <path class="leaf-left" d="M24 22C19 22 15 19 14 15C18 15 22 17 24 20" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
          <path class="leaf-right" d="M24 22C29 22 33 19 34 15C30 15 26 17 24 20" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
          <path d="M18 44C20 40 28 40 30 44" stroke="currentColor" stroke-width="3" stroke-linecap="round"/>
        </g>
      </svg>
    `;
  } catch (e) {

    container.textContent = t("status.waiting");
  }
}

function _ensureLottieLoaded() {
  if (typeof lottie !== "undefined") return Promise.resolve(true);
  if (_lottieLoadPromise) return _lottieLoadPromise;
  _lottieLoadPromise = new Promise((resolve) => {
    const script = document.createElement("script");
    script.src = window.AIIA_LOTTIE_JS_URL || "/static/js/lottie.min.js";
    script.onload = () => resolve(typeof lottie !== "undefined");
    script.onerror = () => {
      _lottieLoadPromise = null;
      resolve(false);
    };
    document.head.appendChild(script);
  });
  return _lottieLoadPromise;
}

function _createLottieAnimation(container, token, animationText) {
  if (!_isHourglassLifecycleActive(container, token)) return null;
  try {
    const palette = _currentHourglassPalette();
    const animationData = _hourglassAnimationData(animationText, palette);
    destroyHourglassAnimation();
    container.textContent = "";
    hourglassAnimation = lottie.loadAnimation({
      container,
      renderer: "canvas",
      loop: true,

      autoplay: true,
      animationData,
      rendererSettings: { preserveAspectRatio: "xMidYMid meet" },
    });
    _hourglassPalette = palette;
    hourglassAnimation.addEventListener("DOMLoaded", () => {
      if (!_isHourglassLifecycleActive(container, token)) return;
      _syncHourglassPlayback();
    });
    hourglassAnimation.addEventListener("error", () => {
      if (!_isHourglassLifecycleActive(container, token)) return;

      destroyHourglassAnimation();
      renderSproutFallback(container);
    });
    _observeHourglassContainer(container);
    _syncHourglassPlayback();
    console.debug("Sprout animation initialized (lazy load)");
    return hourglassAnimation;
  } catch (error) {
    console.error("Lottie animation init failed:", error);
    if (_isHourglassLifecycleActive(container, token)) {
      destroyHourglassAnimation();
      renderSproutFallback(container);
    }
    return null;
  }
}

function initHourglassAnimation() {
  installHourglassAnimationLifecycleHandlers();

  if (_hourglassLifecycleRetired) return;
  if (typeof document !== "undefined" && document.hidden) return;

  const container = document.getElementById("hourglass-lottie");
  if (!container) return;

  _hourglassLifecycleDisposed = false;
  if (hourglassAnimation) {
    updateLottieAnimationColor();
    _syncHourglassPlayback();
    return;
  }

  _disconnectHourglassObserver();
  _clearHourglassLifecycleTimers();
  const token = _hourglassLifecycleToken + 1;
  _hourglassLifecycleToken = token;

  Promise.all([_ensureLottieLoaded(), _ensureHourglassData()]).then(
    ([lottieReady, animationText]) => {
      if (!_isHourglassLifecycleActive(container, token)) return;
      if (!lottieReady || !animationText) {
        renderSproutFallback(container);
        return;
      }
      _createLottieAnimation(container, token, animationText);
    },
  );
}

function updateLottieAnimationColor() {
  const animation = hourglassAnimation;
  if (!animation || !_hourglassDataText) return;
  if (_currentHourglassPalette() === _hourglassPalette) return;

  const container = document.getElementById("hourglass-lottie");
  if (!container) return;

  const frame = animation.currentFrame;
  const recreated = _createLottieAnimation(
    container,
    _hourglassLifecycleToken,
    _hourglassDataText,
  );
  if (!recreated) return;
  try {
    recreated.goToAndStop(frame, true);
  } catch (_e) {

  }
  _syncHourglassPlayback();
}

window.addEventListener("theme-changed", () => {

  try {
    if (_hourglassThemeTimer) clearTimeout(_hourglassThemeTimer);
  } catch (_e) {

  }
  _hourglassThemeTimer = setTimeout(() => {
    _hourglassThemeTimer = null;
    if (!_hourglassLifecycleDisposed) {
      updateLottieAnimationColor();
    }
  }, 50);
});

function renderMarkdownContent(element, content, isMarkdown = false) {

  const renderedDataset = element && element.dataset ? element.dataset : null;
  if (
    renderedDataset &&
    content &&
    renderedDataset.renderedContent === content &&
    element.childNodes &&
    element.childNodes.length > 0
  ) {
    return;
  }

  _scheduleNextFrame(() => {
    if (content) {
      if (
        isMarkdown &&
        renderedDataset &&
        renderedDataset.renderedPrompt !== undefined &&
        element.childNodes &&
        element.childNodes.length > 0
      ) {
        return;
      }

      try {
        element.removeAttribute("data-i18n");
      } catch (_e) {

      }
      let htmlContent = content;
      let renderAsText = false;
      let plainBlock = null;

      if (isMarkdown) {
        renderAsText = true;
        if (
          window.DOMSecurity &&
          typeof window.DOMSecurity.exceedsMarkdownLimit === "function" &&
          window.DOMSecurity.exceedsMarkdownLimit(content)
        ) {
          // too long for marked: one plain-text block, no Markdown
          plainBlock = window.DOMSecurity.plainTextBlock(content);
          renderAsText = false;
        } else if (typeof marked !== "undefined") {
          try {

            const mathGuard = window.protectMathDelimiters
              ? window.protectMathDelimiters(content)
              : { text: content, segments: [] };
            htmlContent = marked.parse(mathGuard.text);
            if (window.restoreMathDelimiters) {
              htmlContent = window.restoreMathDelimiters(
                htmlContent,
                mathGuard.segments,
              );
            }
            renderAsText = false;
          } catch (e) {
            console.warn("marked.js parse failed:", e);
          }
        }
        // marked is missing or failed: show the same block as for a message that is too long,
        // so line breaks survive
        if (
          renderAsText &&
          window.DOMSecurity &&
          typeof window.DOMSecurity.plainTextBlock === "function"
        ) {
          plainBlock = window.DOMSecurity.plainTextBlock(content);
          renderAsText = false;
        }
      }

      if (plainBlock) {
        element.innerHTML = "";
        element.appendChild(plainBlock);
      } else if (renderAsText) {
        element.textContent = content;
      } else {
        const fragment = document.createDocumentFragment();
        const tempDiv = document.createElement("div");
        tempDiv.innerHTML = htmlContent;

        while (tempDiv.firstChild) {
          fragment.appendChild(tempDiv.firstChild);
        }

        element.innerHTML = "";
        element.appendChild(fragment);
      }

      if (renderedDataset) {
        renderedDataset.renderedContent = content;
        if (isMarkdown) {
          renderedDataset.renderedPrompt = content;
        }
      }

      if (typeof Prism !== "undefined") {
        try {
          Prism.highlightAllUnder(element);
        } catch (e) {
          console.warn("Prism highlight failed:", e);
        }
      }

      processCodeBlocks(element);

      processStrikethrough(element);

      processLinks(element);

      processPromptImages(element);

      enablePromptImageZoom(element);

      const textContent = element.textContent || "";
      if (window.loadMathJaxIfNeeded) {
        window.loadMathJaxIfNeeded(element, textContent);
      } else if (window.MathJax && window.MathJax.typesetPromise) {

        window.MathJax.typesetPromise([element]).catch((err) => {
          console.warn("MathJax render failed:", err);
        });
      }
    } else {
      element.textContent = t("page.loading");
    }
  });
}

function processCodeBlocks(container) {
  const codeBlocks = container.querySelectorAll("pre");

  const codeBlockCount =
    codeBlocks && Number.isFinite(codeBlocks.length) ? codeBlocks.length : 0;
  for (
    let codeBlockIndex = 0;
    codeBlockIndex < codeBlockCount;
    codeBlockIndex += 1
  ) {
    const pre = codeBlocks[codeBlockIndex];
    if (!pre) continue;

    if (
      pre.parentElement &&
      pre.parentElement.classList.contains("code-block-container")
    ) {
      continue;
    }

    const codeContainer = document.createElement("div");
    codeContainer.className = "code-block-container";

    pre.parentNode.insertBefore(codeContainer, pre);
    codeContainer.appendChild(pre);

    const codeElement = pre.querySelector("code");
    let language = "text";
    if (codeElement && codeElement.className) {
      const langMatch = codeElement.className.match(/language-(\w+)/);
      if (langMatch) {
        language = langMatch[1];
      }
    }

    const toolbar = document.createElement("div");
    toolbar.className = "code-toolbar";

    if (language !== "text") {
      const langLabel = document.createElement("span");
      langLabel.className = "language-label";
      langLabel.textContent = language.toUpperCase();
      toolbar.appendChild(langLabel);
    }

    const copyButton = DOMSecurity.createCopyButton(pre.textContent || "");

    toolbar.appendChild(copyButton);

    codeContainer.appendChild(toolbar);
  }
}

function processStrikethrough(container) {

  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT, {
    acceptNode: function (node) {

      const parent = node.parentElement;
      if (
        parent &&
        (parent.tagName === "CODE" ||
          parent.tagName === "PRE" ||
          parent.tagName === "SCRIPT" ||
          parent.tagName === "STYLE" ||
          parent.closest("pre, code, script, style, .tex2jax_process"))
      ) {
        return NodeFilter.FILTER_REJECT;
      }
      return NodeFilter.FILTER_ACCEPT;
    },
  });

  const textNodes = [];
  let node;
  while ((node = walker.nextNode())) {
    textNodes.push(node);
  }

  for (
    let textNodeIndex = 0;
    textNodeIndex < textNodes.length;
    textNodeIndex += 1
  ) {
    const textNode = textNodes[textNodeIndex];
    const text = textNode.textContent;
    const strikethroughRegex = /~~([^~\n]+?)~~/g;

    if (!strikethroughRegex.test(text)) continue;

    const parts = text.split(/~~([^~\n]+?)~~/);
    if (parts.length <= 1) continue;

    const fragment = document.createDocumentFragment();
    for (let i = 0; i < parts.length; i++) {
      if (i % 2 === 0) {
        if (parts[i]) fragment.appendChild(document.createTextNode(parts[i]));
      } else {
        const del = document.createElement("del");
        del.textContent = parts[i];
        fragment.appendChild(del);
      }
    }

    textNode.parentNode.replaceChild(fragment, textNode);
  }
}

// A link in the agent's message must never take the approval page away.
// marked passes every destination to the DOM unchanged, so a click used to
// replace this page with the link (or with the server's 404 for a relative
// "src/app.py"), reload it for an empty href, and leave "javascript:" and
// "data:" destinations in place as links that only the CSP stops.
// Web links open in a new tab, as they do in the VS Code webview (sanitizePromptHtml). The two
// differ in two cases: this page turns a relative path such as "src/app.py" into text, where the
// webview links it to the server, and it keeps "mailto:" and "tel:" links, which the webview
// drops. Every other destination that the browser could not follow for the user is text.
// (The images of the message follow the webview's rule: see classifyPromptImage below.)
function classifyPromptLink(href) {
  // Browsers drop tabs and newlines anywhere, and control characters and
  // spaces at the ends, before they read the scheme: classify what they read.
  const target = String(href == null ? "" : href).replace(
    /[\u0000-\u0020\u007f]+/g,
    "",
  );
  if (target === "") return "text";
  if (target.charAt(0) === "#") return "keep";
  const scheme = /^([a-z][a-z0-9+.-]*):/i.exec(target);
  if (scheme) {
    const name = scheme[1].toLowerCase();
    if (name === "http" || name === "https") return "new-tab";
    if (name === "mailto" || name === "tel") return "keep";
    return "text";
  }
  if (target.slice(0, 2) === "//") return "new-tab";
  return "text";
}

function processLinks(container) {
  if (!container || typeof container.querySelectorAll !== "function") return;

  const anchors = container.querySelectorAll("a[href]");
  const anchorCount =
    anchors && Number.isFinite(anchors.length) ? anchors.length : 0;
  for (let anchorIndex = 0; anchorIndex < anchorCount; anchorIndex += 1) {
    const anchor = anchors[anchorIndex];
    if (!anchor) continue;

    const kind = classifyPromptLink(anchor.getAttribute("href"));
    if (kind === "new-tab") {
      anchor.setAttribute("target", "_blank");
      anchor.setAttribute("rel", "noopener noreferrer");
    } else if (kind === "text") {
      const parent = anchor.parentNode;
      if (!parent) continue;
      while (anchor.firstChild) {
        parent.insertBefore(anchor.firstChild, anchor);
      }
      parent.removeChild(anchor);
    }
  }
}

// The images of the agent's message follow the rule the VS Code webview has for them
// (sanitizePromptHtml -> normalizeUrl(url, 'img')): ``marked`` hands every ``![alt](src)``
// destination to the DOM unchanged, so ``javascript:`` / ``vbscript:`` and every scheme the page
// has no use for (``file:``, ``blob:``, ``ftp:``, custom ones) stayed in the page as ``<img src>``.
// The CSP refuses them, but only by logging a violation per image, and only while the header
// reaches the page; the other client never had them in its DOM.  Kept: ``data:image/*``, a path on
// this origin (taken as it is: some strings that start with a slash do not parse as a URL at all),
// and whatever the URL parser reads as http(s), which covers a relative path, ``//host/...`` and an
// in-page ``#`` reference.  Everything else is dropped by that last test, ``javascript:`` and
// ``vbscript:`` included, and it is also how an obfuscated ``java\tscript:`` is told apart: by what
// the browser would read, not by how the text looks.
function classifyPromptImage(src) {
  const target = typeof src === "string" ? src.trim() : "";
  if (target === "") return "drop";
  if (/^\s*data:image\//i.test(target)) return "keep";
  if (target.charAt(0) === "/" && target.charAt(1) !== "/") return "keep";
  try {
    const url = new URL(target, window.location.href);
    return url.protocol === "http:" || url.protocol === "https:"
      ? "keep"
      : "drop";
  } catch (_e) {
    return "drop";
  }
}

// An image that is dropped leaves its alt text where it was (a dropped link leaves its label),
// so the sentence around it still reads.
function processPromptImages(container) {
  if (!container || typeof container.querySelectorAll !== "function") return;

  const images = container.querySelectorAll("img[src]");
  const imageCount =
    images && Number.isFinite(images.length) ? images.length : 0;
  for (let imageIndex = 0; imageIndex < imageCount; imageIndex += 1) {
    const image = images[imageIndex];
    if (!image) continue;

    if (classifyPromptImage(image.getAttribute("src")) === "keep") continue;

    const parent = image.parentNode;
    if (!parent) continue;
    const alt = image.getAttribute("alt");
    if (alt) {
      parent.insertBefore(document.createTextNode(alt), image);
    }
    parent.removeChild(image);
  }
}

// An image of the agent's message opens large when it is clicked (Enter or Space on it, when
// Tab has brought focus there).  ``processPromptImages`` decides which images stay; this makes the
// ones that stayed open.  An image inside a link keeps doing what its link does, and an image the
// browser could not load has nothing to show, so neither is touched.
function openPromptImage(image) {
  if (!image || typeof openImageModal !== "function") return false;
  if (image.complete && Number(image.naturalWidth) === 0) return false;
  const src = image.currentSrc || image.src || image.getAttribute("src") || "";
  if (!src) return false;
  const alt = (image.getAttribute("alt") || "").trim();
  return openImageModal(src, alt, undefined, { source: "prompt" });
}

function _promptImageClickHandler(event) {
  openPromptImage(event.currentTarget);
}

function _promptImageKeydownHandler(event) {
  if (event.defaultPrevented) return;
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  if (event.key !== "Enter" && event.key !== " " && event.key !== "Spacebar") {
    return;
  }
  // Keeps Space from scrolling the page, and keeps the Enter that opens the image from reaching the
  // close button that takes focus as the image opens.
  event.preventDefault();
  openPromptImage(event.currentTarget);
}

function _promptImageErrorHandler(event) {
  const image = event.currentTarget;
  image.removeAttribute("data-aiia-zoom");
  image.removeAttribute("tabindex");
  image.removeAttribute("role");
  image.removeAttribute("aria-label");
}

function enablePromptImageZoom(container) {
  if (!container || typeof container.querySelectorAll !== "function") return;

  // The message was written again: an image opened from the old one has nothing to belong to.
  if (typeof closeImageModalFromPrompt === "function") {
    closeImageModalFromPrompt();
  }

  const images = container.querySelectorAll("img[src]");
  const imageCount =
    images && Number.isFinite(images.length) ? images.length : 0;
  for (let imageIndex = 0; imageIndex < imageCount; imageIndex += 1) {
    const image = images[imageIndex];
    if (!image || typeof image.setAttribute !== "function") continue;

    if (image.getAttribute("data-aiia-zoom") === "1") continue;
    if (typeof image.closest === "function" && image.closest("a[href]")) {
      continue;
    }
    if (image.complete && Number(image.naturalWidth) === 0) continue;

    const alt = (image.getAttribute("alt") || "").trim();
    image.setAttribute("data-aiia-zoom", "1");
    image.setAttribute("tabindex", "0");
    image.setAttribute("role", "button");
    image.setAttribute(
      "aria-label",
      alt
        ? t("page.imageEnlargeNamed", { name: alt })
        : t("page.imageEnlarge"),
    );
    image.addEventListener("click", _promptImageClickHandler);
    image.addEventListener("keydown", _promptImageKeydownHandler);
    image.addEventListener("error", _promptImageErrorHandler);
  }
}

async function loadConfig() {
  try {
    const response = await fetchWithTimeout("/api/config", undefined, 10000);
    config = await response.json();

    if (!config.has_content) {
      showNoContentPage();

      return;
    }

    showContentPage();

    const descriptionElement = document.getElementById("description");
    if (descriptionElement) {
      renderMarkdownContent(descriptionElement, config.prompt, true);
    } else {
      console.warn(
        "loadConfig: #description not in DOM (SSE reload + multi-task " +
          "switch concurrent?) — skipping prompt render",
      );
    }

    if (typeof updateOptionsDisplay === "function") {
      updateOptionsDisplay(
        config.predefined_options,
        config.predefined_options_defaults,
      );
    } else if (
      config.predefined_options &&
      config.predefined_options.length > 0
    ) {
      const optionsContainer = document.getElementById("options-container");
      const separator = document.getElementById("separator");

      if (!optionsContainer || !separator) {
        console.warn(
          "loadConfig: #options-container or #separator missing — " +
            "skipping options render",
        );
      } else {
        const optionDefaults = Array.isArray(config.predefined_options_defaults)
          ? config.predefined_options_defaults
          : [];
        optionsContainer.innerHTML = "";
        const predefinedOptionCount = config.predefined_options.length;
        for (let index = 0; index < predefinedOptionCount; index += 1) {
          if (!(index in config.predefined_options)) continue;
          const option = config.predefined_options[index];
          const optionDiv = document.createElement("div");
          optionDiv.className = "option-item";

          const checkbox = document.createElement("input");
          checkbox.type = "checkbox";
          checkbox.id = `option-${index}`;
          checkbox.value = option;
          checkbox.checked = optionDefaults[index] === true;

          const label = document.createElement("label");
          label.htmlFor = `option-${index}`;
          label.textContent = option;

          optionDiv.appendChild(checkbox);
          optionDiv.appendChild(label);
          if (checkbox.checked) {
            optionDiv.classList.add("selected");
          }
          optionsContainer.appendChild(optionDiv);
        }

        optionsContainer.classList.remove("hidden");
        optionsContainer.classList.add("visible");
        separator.classList.remove("hidden");
        separator.classList.add("visible");
      }
    }
  } catch (error) {
    console.error("Config load failed:", error);
    showStatus(t("status.loadFailed"), "error");
    throw error;
  }
}

function setElementDisplayById(id, display) {
  const element = document.getElementById(id);
  if (!element) {
    console.warn(`Page state update skipped: #${id} not in DOM`);
    return false;
  }
  element.style.display = display;
  return true;
}

function showNoContentPage() {
  setElementDisplayById("content-container", "none");
  setElementDisplayById("no-content-container", "flex");

  document.body.classList.add("no-content-mode");

  const taskTabsContainer = document.getElementById("task-tabs-container");
  if (taskTabsContainer) {
    taskTabsContainer.classList.add("hidden");
  }

  // Not while the "service stopped" card is up: its buttons stay hidden until the card is left.
  if (config && !_closedCard) {
    setElementDisplayById("no-content-buttons", "block");
  }

  _syncHourglassPlayback();
}

function showContentPage() {
  // A question is on the page, so the page is no longer the one that said "service stopped".
  leaveClosedTerminalState();
  setElementDisplayById("content-container", "block");
  setElementDisplayById("no-content-container", "none");

  document.body.classList.remove("no-content-mode");

  _syncHourglassPlayback();
  enableSubmitButton();
}

function enableSubmitButton() {
  const submitBtn = document.getElementById("submit-btn");
  const insertBtn = document.getElementById("insert-code-btn");
  const feedbackText = document.getElementById("feedback-text");

  if (submitBtn) submitBtn.disabled = false;
  if (insertBtn) insertBtn.disabled = false;
  if (feedbackText) feedbackText.disabled = false;
}

const _statusDismissTimers = Object.create(null);
const _statusDismissGenerations = Object.create(null);

function _clearStatusDismissTimer(statusElementId) {
  const timerId = _statusDismissTimers[statusElementId];
  if (timerId !== undefined && timerId !== null) {
    clearTimeout(timerId);
    _statusDismissTimers[statusElementId] = null;
  }
}

const _MODAL_DIALOG_IDS = ["settings-panel", "code-paste-panel"];
const _ERROR_TOAST_MS = 6000;

function _isModalDialogOpen() {
  return _MODAL_DIALOG_IDS.some((id) => {
    const panel = document.getElementById(id);
    return !!panel && !panel.classList.contains("hidden");
  });
}

// Any dialog over the page (settings, insert code, the large picture, the shortcut list),
// asked the way the task keys of keyboard-shortcuts.js ask it: the dialogs are aria-modal, and a
// closed one is hidden (attribute or class) or not in the page at all.
function _isAriaModalOpen() {
  return (
    document.querySelector('[aria-modal="true"]:not([hidden]):not(.hidden)') !==
    null
  );
}

function showStatus(message, type) {
  const noContentContainer = document.getElementById("no-content-container");
  const isNoContentPage =
    noContentContainer && noContentContainer.style.display === "flex";
  const dialogOpen = _isModalDialogOpen();

  if (dialogOpen || (!isNoContentPage && type !== "error")) {

    if (type === "success" || type === "warning") {
      _showToast(message);
    } else if (dialogOpen && type === "error") {
      _showToast(message, _ERROR_TOAST_MS);
    }
    return;
  }

  const statusElementId = isNoContentPage
    ? "no-content-status-message"
    : "status-message";
  const statusElement = document.getElementById(statusElementId);

  if (!statusElement) return;

  _clearStatusDismissTimer(statusElementId);
  const statusGeneration =
    (_statusDismissGenerations[statusElementId] || 0) + 1;
  _statusDismissGenerations[statusElementId] = statusGeneration;

  statusElement.textContent = message;
  statusElement.className = `status-message status-${type}`;
  statusElement.style.display = "block";

  const autoDismissMs =
    type === "success"
      ? 3000
      : type === "warning"
        ? 5000
        : type === "error"
          ? 10000
          : 0;
  if (autoDismissMs > 0) {
    const dismissTimerId = setTimeout(() => {
      if (
        _statusDismissGenerations[statusElementId] !== statusGeneration ||
        _statusDismissTimers[statusElementId] !== dismissTimerId
      ) {
        return;
      }
      statusElement.style.display = "none";
      _statusDismissTimers[statusElementId] = null;
      _statusDismissGenerations[statusElementId] = statusGeneration + 1;
    }, autoDismissMs);
    _statusDismissTimers[statusElementId] = dismissTimerId;
  }
}

function hideInlineStatus() {
  _clearStatusDismissTimer("status-message");
  const statusElement = document.getElementById("status-message");
  if (statusElement) {
    statusElement.style.display = "none";
  }
}

function _scheduleNextFrame(callback) {
  if (typeof window.requestAnimationFrame === "function") {
    window.requestAnimationFrame(callback);
    return;
  }
  setTimeout(callback, 16);
}

function _removeElement(element) {
  if (!element) return;
  if (typeof element.remove === "function") {
    element.remove();
    return;
  }
  if (element.parentNode) {
    element.parentNode.removeChild(element);
  }
}

let _toastHideTimerId = null;
let _toastGeneration = 0;

function _showToast(message, durationMs) {
  let toast = document.getElementById("_aiia-toast");
  if (!toast) {
    toast = document.createElement("div");
    toast.id = "_aiia-toast";
    toast.setAttribute("role", "status");
    toast.setAttribute("aria-live", "polite");
    Object.assign(toast.style, {
      position: "fixed",
      top: "1rem",
      left: "50%",
      transform: "translateX(-50%) translateY(-120%)",
      padding: "0.6rem 1.2rem",
      borderRadius: "10px",
      fontSize: "0.9rem",
      fontWeight: "500",
      color: "var(--text-primary)",
      background: "var(--bg-tertiary)",
      // Theme tokens. The two this used to name were defined nowhere, so
      // the browser dropped both declarations and the pill had no edge.
      boxShadow: "var(--shadow-lg)",
      border: "1px solid var(--border-primary)",
      zIndex: "9999",
      transition: "transform 0.3s ease, opacity 0.3s ease",
      opacity: "0",
      pointerEvents: "none",
      whiteSpace: "normal",
      overflowWrap: "anywhere",
      textAlign: "center",
      width: "max-content",
      maxWidth: "min(90vw, 36rem)",
    });
    document.body.appendChild(toast);
  }
  if (_toastHideTimerId !== null) {
    clearTimeout(_toastHideTimerId);
    _toastHideTimerId = null;
  }

  const toastGeneration = (_toastGeneration += 1);
  let hideTimerId = null;
  toast.textContent = message;
  _scheduleNextFrame(() => {
    if (
      toastGeneration !== _toastGeneration ||
      _toastHideTimerId !== hideTimerId
    ) {
      return;
    }
    toast.style.transform = "translateX(-50%) translateY(0)";
    toast.style.opacity = "1";
  });
  hideTimerId = setTimeout(() => {
    if (
      toastGeneration !== _toastGeneration ||
      _toastHideTimerId !== hideTimerId
    ) {
      return;
    }
    toast.style.transform = "translateX(-50%) translateY(-120%)";
    toast.style.opacity = "0";
    _toastHideTimerId = null;
    _toastGeneration += 1;
  }, durationMs || 1800);
  _toastHideTimerId = hideTimerId;
}

async function insertCodeFromClipboard() {

  let finished = false;
  let fallbackTimer = null;

  const finish = () => {
    finished = true;
    if (fallbackTimer) {
      clearTimeout(fallbackTimer);
      fallbackTimer = null;
    }
  };

  fallbackTimer = setTimeout(() => {
    if (finished) return;
    finish();
    openCodePasteModal(new Error("ClipboardReadTimeout"));
  }, 1500);

  try {
    if (
      !navigator.clipboard ||
      typeof navigator.clipboard.readText !== "function"
    ) {
      finish();
      openCodePasteModal();
      return;
    }

    const text = await navigator.clipboard.readText();
    if (finished) {
      // The paste dialog opened while the browser still waited for the reviewer (the
      // permission prompt of Chrome, the Paste button of Safari); what was read once they agreed
      // goes into the dialog instead of being dropped.
      _fillCodePasteDialogIfEmpty(text);
      return;
    }
    finish();

    if (!text || !text.trim()) {
      openCodePasteModal(new Error("ClipboardEmpty"));
      return;
    }

    insertCodeBlockIntoFeedbackTextarea(text);
    showStatus(t("status.codeInserted"), "success");
  } catch (error) {
    if (finished) return;
    finish();
    console.error("Clipboard read failed:", error);
    openCodePasteModal(error);
  }
}

// Only an open dialog the reviewer has not written in yet is filled.
function _fillCodePasteDialogIfEmpty(text) {
  if (!text || !String(text).trim()) return;
  const panel = document.getElementById("code-paste-panel");
  const textarea = document.getElementById("code-paste-textarea");
  if (!panel || !textarea || !_isCodePasteModalOpen(panel)) return;
  if (textarea.value) return;
  textarea.value = String(text);
}

function buildMarkdownCodeFence(text, lang = "") {
  const normalizedText = String(text || "").replace(/\r\n?/g, "\n");
  if (!normalizedText.trim()) return null;

  const backtickRuns = normalizedText.match(/`+/g) || [];
  let longestRun = 0;
  const backtickRunCount = backtickRuns.length;
  for (let index = 0; index < backtickRunCount; index += 1) {
    if (!(index in backtickRuns)) continue;
    const runLength = backtickRuns[index].length;
    if (runLength > longestRun) longestRun = runLength;
  }
  const fence = "`".repeat(Math.max(3, longestRun + 1));
  const fenceHead = lang ? `${fence}${lang}` : fence;
  const codeBody = normalizedText.endsWith("\n")
    ? normalizedText
    : `${normalizedText}\n`;

  return `${fenceHead}\n${codeBody}${fence}\n`;
}

function insertCodeBlockIntoFeedbackTextarea(text) {
  const textarea = document.getElementById("feedback-text");
  if (!textarea) return;

  const codeBlockBody = buildMarkdownCodeFence(text);
  if (!codeBlockBody) return;

  const cursorPos = textarea.selectionStart || 0;
  const currentText = textarea.value || "";
  const textBefore = currentText.substring(0, cursorPos);
  const textAfter = currentText.substring(cursorPos);
  const needsLeadingNewline = cursorPos > 0 && !textBefore.endsWith("\n");
  const needsTrailingNewline =
    textAfter.length > 0 && !textAfter.startsWith("\n");
  const codeBlock = `${needsLeadingNewline ? "\n" : ""}${codeBlockBody}${needsTrailingNewline ? "\n" : ""}`;

  textarea.value = textBefore + codeBlock + textAfter;

  const newCursorPos = textBefore.length + codeBlock.length;
  textarea.setSelectionRange(newCursorPos, newCursorPos);
  textarea.focus();
  textarea.dispatchEvent(new Event("input", { bubbles: true }));
}

function getClipboardFailureHint(error) {

  try {
    if (!window.isSecureContext) {
      return { key: "status.clipboardHttp", text: t("status.clipboardHttp") };
    }

    const name = error && error.name ? String(error.name) : "";
    if (name === "NotAllowedError") {
      return {
        key: "status.clipboardDenied",
        text: t("status.clipboardDenied"),
      };
    }
    if (name === "NotFoundError") {
      return { key: "status.clipboardEmpty", text: t("status.clipboardEmpty") };
    }
    if (name === "Error" && error && error.message === "ClipboardReadTimeout") {
      return {
        key: "status.clipboardTimeout",
        text: t("status.clipboardTimeout"),
      };
    }
    if (name === "Error" && error && error.message === "ClipboardEmpty") {
      return {
        key: "status.clipboardNoText",
        text: t("status.clipboardNoText"),
      };
    }
  } catch (e) {

  }
  return { key: "status.clipboardDefault", text: t("status.clipboardDefault") };
}

let _codePasteModalPreviouslyFocusedElement = null;
let _codePasteModalKeydownWired = false;
let _codePasteModalFocusTimerId = null;
let _codePasteModalFocusGeneration = 0;

function _isCodePasteModalOpen(panel) {
  return !!(
    panel &&
    panel.classList &&
    typeof panel.classList.contains === "function" &&
    panel.classList.contains("show")
  );
}

function installCodePasteModalKeydownHandler() {
  if (_codePasteModalKeydownWired) return;
  document.addEventListener("keydown", handleCodePasteModalKeydown);
  _codePasteModalKeydownWired = true;
}

function removeCodePasteModalKeydownHandler() {
  if (!_codePasteModalKeydownWired) return;
  document.removeEventListener("keydown", handleCodePasteModalKeydown);
  _codePasteModalKeydownWired = false;
}

function clearCodePasteModalFocusTimer() {
  _codePasteModalFocusGeneration += 1;
  if (_codePasteModalFocusTimerId === null) return;
  try {
    clearTimeout(_codePasteModalFocusTimerId);
  } catch (_e) {

  }
  _codePasteModalFocusTimerId = null;
}

function focusCodePasteModalTextarea(textarea, panel) {
  if (!textarea || typeof textarea.focus !== "function") return false;
  if (!_isCodePasteModalOpen(panel)) return false;

  try {
    if (
      typeof document.contains === "function" &&
      (!document.contains(panel) || !document.contains(textarea))
    ) {
      return false;
    }
    if (typeof panel.contains === "function" && !panel.contains(textarea)) {
      return false;
    }
  } catch (_e) {
    return false;
  }

  try {
    textarea.focus({ preventScroll: true });
    return true;
  } catch (_e) {
    try {
      textarea.focus();
      return true;
    } catch (_e2) {
      return false;
    }
  }
}

function focusCodePasteModalRestoreTarget(element) {
  if (!element || typeof element.focus !== "function") return false;
  try {
    element.focus({ preventScroll: true });
    return true;
  } catch (_e) {
    try {
      element.focus();
      return true;
    } catch (_e2) {
      return false;
    }
  }
}

function scheduleCodePasteModalTextareaFocus(textarea, panel) {
  clearCodePasteModalFocusTimer();
  const focusGeneration = _codePasteModalFocusGeneration + 1;
  _codePasteModalFocusGeneration = focusGeneration;
  let focusTimerId = null;
  focusTimerId = setTimeout(() => {
    if (
      focusGeneration !== _codePasteModalFocusGeneration ||
      focusTimerId !== _codePasteModalFocusTimerId
    ) {
      return;
    }
    _codePasteModalFocusTimerId = null;
    focusCodePasteModalTextarea(textarea, panel);
  }, 0);
  _codePasteModalFocusTimerId = focusTimerId;
}

function openCodePasteModal(error) {
  const panel = document.getElementById("code-paste-panel");
  const textarea = document.getElementById("code-paste-textarea");
  const hint = document.getElementById("code-paste-hint");

  if (!panel || !textarea) {
    showStatus(t("status.clipboardFailed"), "error");
    return;
  }

  const wasAlreadyOpen = _isCodePasteModalOpen(panel);
  if (!wasAlreadyOpen) {
    _codePasteModalPreviouslyFocusedElement = document.activeElement;
  }

  if (hint) {

    const hintInfo = getClipboardFailureHint(error);
    try {
      hint.setAttribute("data-i18n", hintInfo.key);
    } catch (_e) {

    }
    hint.textContent = hintInfo.text;
  }

  textarea.value = "";
  panel.classList.remove("hidden");
  panel.classList.add("show");

  _setContainerSiblingsInert(panel, true);

  scheduleCodePasteModalTextareaFocus(textarea, panel);

  installCodePasteModalKeydownHandler();
}

function closeCodePasteModal() {
  const panel = document.getElementById("code-paste-panel");
  const textarea = document.getElementById("code-paste-textarea");
  clearCodePasteModalFocusTimer();
  if (!panel) {
    removeCodePasteModalKeydownHandler();
    _codePasteModalPreviouslyFocusedElement = null;
    return;
  }

  panel.classList.remove("show");
  panel.classList.add("hidden");

  _setContainerSiblingsInert(panel, false);

  if (textarea) {
    textarea.value = "";
  }

  removeCodePasteModalKeydownHandler();

  const prev = _codePasteModalPreviouslyFocusedElement;
  _codePasteModalPreviouslyFocusedElement = null;
  if (
    prev &&
    document.contains(prev) &&
    focusCodePasteModalRestoreTarget(prev)
  ) {
    return;
  }
  const feedbackTextarea = document.getElementById("feedback-text");
  focusCodePasteModalRestoreTarget(feedbackTextarea);
}

function _setContainerSiblingsInert(openModalEl, value) {
  const container = document.querySelector(".container");
  if (!container) return;
  if (!openModalEl || !container.contains(openModalEl)) {
    for (const child of container.children) {
      if (child === openModalEl) continue;
      _safelySetInert(child, value);
    }
    return;
  }
  let pathNode = openModalEl;
  while (pathNode !== container) {
    const parent = pathNode.parentElement;
    for (const sibling of parent.children) {
      if (sibling === pathNode) continue;
      _safelySetInert(sibling, value);
    }
    pathNode = parent;
  }
}

function _safelySetInert(el, value) {
  if (!el) return;
  try {
    el.inert = value;
  } catch (_e) {
    if (value) {
      el.setAttribute("inert", "");
    } else {
      el.removeAttribute("inert");
    }
  }
}

function handleCodePasteModalKeydown(event) {
  // A key an input method is using (Escape cancels its composition, Tab moves among its
  // candidates) is not for the dialog; the code may carry Chinese comments. Safari reports the
  // key code 229 right after compositionend.
  if (event.isComposing || event.keyCode === 229) return;
  if (event.key === "Escape") {
    closeCodePasteModal();
    return;
  }
  // Cmd/Ctrl+Enter says "done" here, as the Insert button does (it used to send the answer
  // behind the dialog). A held key inserts once: the box is closed after the first.
  if (event.key === "Enter") {
    const ctrlOrCmd =
      detectPlatform() === "mac" ? event.metaKey : event.ctrlKey;
    if (ctrlOrCmd) {
      event.preventDefault();
      if (!event.repeat) handleCodePasteInsertClick();
      return;
    }
  }
  const panel = document.getElementById("code-paste-panel");
  window.DOMSecurity.trapTabFocus(panel, event);
}

let SUBMIT_BTN_ORIGINAL_HTML = null;

function captureSubmitBtnOriginalHTML() {
  if (SUBMIT_BTN_ORIGINAL_HTML !== null) return;
  const btn = document.getElementById("submit-btn");
  if (btn) SUBMIT_BTN_ORIGINAL_HTML = btn.innerHTML;
}

function isSubmitTargetStillCurrent(taskId) {
  if (!taskId) return !window.activeTaskId;
  return window.activeTaskId === taskId;
}

function clearSubmittedTaskLocalState(taskId) {
  if (!taskId) return;
  if (typeof taskTextareaContents !== "undefined") {
    delete taskTextareaContents[taskId];
  }
  if (typeof taskOptionsStates !== "undefined") {
    delete taskOptionsStates[taskId];
  }
  if (typeof taskImages !== "undefined") {
    delete taskImages[taskId];
  }
}

function _classifyFetchError(error) {
  if (!error) return "status.networkError";
  const name = error.name || "";
  const msg = String(error.message || "").toLowerCase();
  if (name === "AbortError") {
    return "status.requestTimeout";
  }
  if (
    name === "TypeError" &&
    (msg.includes("failed to fetch") ||
      msg.includes("networkerror") ||
      msg.includes("load failed"))
  ) {
    return "status.networkOffline";
  }
  if (name === "SyntaxError") {
    return "status.serverResponseInvalid";
  }
  if (name === "TypeError") {
    return "status.uiRenderingError";
  }
  return "status.networkError";
}

function _classifyHttpResponse(response) {
  if (!response || typeof response.status !== "number") return null;
  const status = response.status;
  if (status === 401 || status === 403) {
    return "status.unauthorized";
  }

  if (status === 502) {
    return "status.badGateway";
  }
  if (status === 503) {
    return "status.serviceOverloaded";
  }
  if (status === 504) {
    return "status.gatewayTimeout";
  }
  if (status >= 500 && status < 600) {
    return "status.serviceUnavailable";
  }
  return null;
}

async function submitFeedback() {
  // An answer is already on its way (the Submit button is disabled for it). The keyboard
  // shortcut calls this directly, so a second press would send the same answer again.
  const busySubmitBtn = document.getElementById("submit-btn");
  if (busySubmitBtn && busySubmitBtn.disabled) return;
  captureSubmitBtnOriginalHTML();
  let submitTargetTaskId = null;

  const feedbackTextEl = document.getElementById("feedback-text");
  if (!feedbackTextEl) {
    console.warn(
      "submitFeedback: feedback-text not in DOM (likely keyboard shortcut " +
        "triggered during task switch / SSE replace) — silently aborting",
    );
    return;
  }

  let feedbackText = feedbackTextEl.value.trim();
  const selectedOptions = [];

  const optionsContainer = document.getElementById("options-container");
  if (optionsContainer) {
    const checkboxes = optionsContainer.querySelectorAll(
      'input[type="checkbox"]:checked',
    );
    const checkboxCount =
      checkboxes && Number.isFinite(checkboxes.length) ? checkboxes.length : 0;
    for (
      let checkboxIndex = 0;
      checkboxIndex < checkboxCount;
      checkboxIndex += 1
    ) {
      const checkbox = checkboxes[checkboxIndex];
      if (!checkbox) continue;

      if (checkbox.value) {
        selectedOptions.push(checkbox.value);
      }
    }
  }

  if (
    !feedbackText &&
    selectedOptions.length === 0 &&
    selectedImages.length === 0
  ) {

    showStatus(t("status.submitEmpty"), "error");
    return;
  }

  hideInlineStatus();

  try {

    const submitBtn = document.getElementById("submit-btn");
    if (submitBtn) {
      submitBtn.disabled = true;
      // AIIA-XSS-SAFE: t('status.submitting') 为静态 key、无参数，不含用户可控数据。
      submitBtn.innerHTML = t("status.submitting");
    }

    // Fixed at the click, before the wait for the images below lets the reviewer switch tasks.
    submitTargetTaskId = window.activeTaskId;

    const formData = new FormData();
    formData.append("feedback_text", feedbackText);
    formData.append("selected_options", JSON.stringify(selectedOptions));

    // Images still being compressed are waited for, or their originals would go out.
    const imagesToSend =
      typeof waitForImageProcessing === "function"
        ? await waitForImageProcessing(selectedImages)
        : selectedImages;
    const selectedImageCount =
      imagesToSend && Number.isFinite(imagesToSend.length)
        ? imagesToSend.length
        : 0;
    let appendedImageCount = 0;
    for (let imageIndex = 0; imageIndex < selectedImageCount; imageIndex += 1) {
      if (!(imageIndex in imagesToSend)) continue;
      const img = imagesToSend[imageIndex];
      if (img && img.file) {
        formData.append(`image_${imageIndex}`, img.file);
        appendedImageCount += 1;
      }
    }
    // The wait left nothing to send (the only image could not be processed, which the page
    // has said): an empty answer would tell the agent that the reviewer gave nothing.
    if (!feedbackText && selectedOptions.length === 0 && appendedImageCount === 0) {
      showStatus(t("status.submitEmpty"), "error");
      return;
    }

    const submitUrl = submitTargetTaskId
      ? `/api/tasks/${encodeURIComponent(submitTargetTaskId)}/submit`
      : "/api/submit";
    console.debug(`Using submit endpoint: ${submitUrl}`);

    const response = await fetchWithTimeout(
      submitUrl,
      {
        method: "POST",
        body: formData,
      },
      30000,
    );

    let result = {};
    try {
      result = await response.json();
    } catch (parseError) {
      if (response.ok) throw parseError;
    }

    if (response.ok) {
      showStatus(result.message, "success");

      if (isSubmitTargetStillCurrent(submitTargetTaskId)) {

        const fbTextEl = document.getElementById("feedback-text");
        if (fbTextEl) {
          fbTextEl.value = "";
          if (typeof refreshFeedbackCharCounter === "function") {
            refreshFeedbackCharCounter();
          }
        }
        // Only the boxes of the answer; the settings toggles on this page are checkboxes too.
        const allCheckboxes = optionsContainer
          ? optionsContainer.querySelectorAll('input[type="checkbox"]')
          : [];
        const allCheckboxCount =
          allCheckboxes && Number.isFinite(allCheckboxes.length)
            ? allCheckboxes.length
            : 0;
        for (
          let checkboxIndex = 0;
          checkboxIndex < allCheckboxCount;
          checkboxIndex += 1
        ) {
          const checkbox = allCheckboxes[checkboxIndex];
          if (checkbox) {
            checkbox.checked = false;
          }
        }
        clearAllImages();
      } else {
        console.debug(
          "submitFeedback: submitted task changed before success cleanup; " +
            "preserving current form state",
        );
      }

      clearSubmittedTaskLocalState(submitTargetTaskId);

      if (typeof refreshTasksList === "function") {
        console.debug("Invoking refreshTasksList to refresh task list...");
        await refreshTasksList();
      } else {

        if (config) {
          config.has_content = false;
          console.debug("Feedback submitted; local state updated to empty");
        }
        showNoContentPage();
      }
    } else {

      const httpKey = _classifyHttpResponse(response);
      if (httpKey) {
        showStatus(t(httpKey), "error");
      } else {
        showStatus(result.message || t("status.submitFailed"), "error");
      }
      // 409: answered in another window first. 404: gone, for instance after a restart. The
      // question is not open any more, and the page would offer it until the next poll.
      if (
        (response.status === 404 || response.status === 409) &&
        typeof refreshTasksList === "function"
      ) {
        await refreshTasksList();
      }
    }
  } catch (error) {
    console.error("Submit failed:", error);

    showStatus(t(_classifyFetchError(error)), "error");
  } finally {

    const submitBtn = document.getElementById("submit-btn");
    if (submitBtn) {

      submitBtn.disabled = false;

      if (SUBMIT_BTN_ORIGINAL_HTML !== null) {
        submitBtn.innerHTML = SUBMIT_BTN_ORIGINAL_HTML;
        if (
          window.AIIA_I18N &&
          typeof window.AIIA_I18N.translateDOM === "function"
        ) {
          window.AIIA_I18N.translateDOM(submitBtn);
        }
      }
    }
  }
}

// One stop request at a time, and none while the card is up. A second one reaches a service that is
// already going away, fails, and the failure path reloads the page the card was written to spare.
let _closeRequestInFlight = false;

async function closeInterface() {
  if (_closeRequestInFlight || _closedCard) return;
  _closeRequestInFlight = true;
  try {
    showStatus(t("status.closingWebUI"), "info");

    stopContentPolling();

    const response = await fetchWithTimeout(
      "/api/close",
      {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
        },
      },
      10000,
    );

    await response.json();
    if (response.ok) {

      renderClosedTerminalState();
      return;
    }
    showStatus(t("status.closeFailed"), "error");
  } catch (error) {
    console.error("Close UI failed:", error);
    showStatus(t("status.closeUIFailed"), "error");
  } finally {
    _closeRequestInFlight = false;
  }

  setTimeout(() => {
    refreshPageSafely();
  }, 2000);
}

// The "service stopped" card.
//
// closeInterface() ends on it, and it is a state of the page, not the end of the page: the next
// interactive_feedback call starts the service again, and the tab that is still open is where that
// question shows up. The card used to be written one way (title, hint, check mark, no buttons, no
// animation) with nothing to take it back, so the question arrived under "Service stopped" and,
// once answered, the page fell back to the same card. _closedCard holds what the card replaced.
//
// The card is left when a question is shown (showContentPage) or when the service answers a task
// list after CLOSED_CARD_GRACE_MS (noteServiceAnswered). Not sooner: the instance that was just told
// to stop still answers for a moment, and that answer is not the service coming back.
//
// The task stream is left alone on purpose. It is how a page hears that the service is back (a page
// in the background hears it from nothing else), and the retry loop it already has is the one a page
// runs when the service has crashed; this page is in the same position, only on purpose.
const CLOSED_CARD_GRACE_MS = 5 * 1000;
let _closedCard = null;

function _rememberCardText(element) {
  if (!element) return null;
  return {
    element,
    i18nKey: element.getAttribute("data-i18n"),
    text: element.textContent,
  };
}

// ``data-i18n`` is pointed at the closed copy and not removed: a language switch runs translateDOM(),
// and an element that has no key stays in the old language for as long as the card is up, while an
// element that still has the key of the waiting copy is written back to it. The caller passes the
// text as well as the key, so each key stays a literal ``t("...")`` call that the key scanners find.
function _setCardText(element, i18nKey, text) {
  if (!element) return;
  try {
    element.setAttribute("data-i18n", i18nKey);
  } catch (_e) {

  }
  element.textContent = text;
}

function _restoreCardText(remembered) {
  if (!remembered) return;
  const { element, i18nKey, text } = remembered;
  try {
    if (i18nKey) {
      element.setAttribute("data-i18n", i18nKey);
    } else {
      element.removeAttribute("data-i18n");
    }
  } catch (_e) {

  }
  const translated = i18nKey ? t(i18nKey) : text;
  element.textContent = translated === i18nKey ? text : translated;
}

function _captureClosedCard() {
  const hidden = [
    document.querySelector("#no-content-container .no-content-progress"),
    document.getElementById("no-content-buttons"),
    document.getElementById("sse-status-indicator"),
  ]
    .filter((element) => element)
    .map((element) => ({ element, display: element.style.display }));
  return {
    at: Date.now(),
    title: _rememberCardText(
      document.querySelector("#no-content-container .no-content-title"),
    ),
    description: _rememberCardText(
      document.querySelector("#no-content-container .no-content-description"),
    ),
    hidden,
  };
}

function renderClosedTerminalState() {
  try {
    retireHourglassAnimation();
  } catch (_e) {

  }

  showNoContentPage();

  // Taken once the page is in the no-task state and before anything is changed, and not again
  // by a second call: that one would take the card for what it replaced.
  if (!_closedCard) _closedCard = _captureClosedCard();

  const icon = document.getElementById("hourglass-lottie");
  if (icon) {
    icon.innerHTML = `
      <svg width="72" height="72" viewBox="0 0 48 48" fill="none" aria-hidden="true">
        <circle cx="24" cy="24" r="21" stroke="var(--success-500, #22c55e)" stroke-width="3" opacity="0.35"/>
        <path d="M15 24.5L21 30.5L33 18.5" stroke="var(--success-500, #22c55e)" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round"/>
      </svg>
    `;
  }

  _setCardText(
    document.querySelector("#no-content-container .no-content-title"),
    "status.closedTitle",
    t("status.closedTitle"),
  );
  _setCardText(
    document.querySelector("#no-content-container .no-content-description"),
    "status.closedHint",
    t("status.closedHint"),
  );

  const progress = document.querySelector(
    "#no-content-container .no-content-progress",
  );
  if (progress) progress.style.display = "none";
  setElementDisplayById("no-content-buttons", "none");
  const sseBadge = document.getElementById("sse-status-indicator");
  if (sseBadge) sseBadge.style.display = "none";

  for (const id of ["no-content-status-message", "status-message"]) {
    const statusElement = document.getElementById(id);
    if (statusElement) statusElement.style.display = "none";
  }
}

// What renderClosedTerminalState() changed, put back; the page is a waiting page again. The caller
// decides what is shown (showContentPage / showNoContentPage); this restores the card only.
function leaveClosedTerminalState() {
  const card = _closedCard;
  if (!card) return false;
  _closedCard = null;

  _restoreCardText(card.title);
  _restoreCardText(card.description);
  for (const { element, display } of card.hidden) {
    element.style.display = display;
  }

  const icon = document.getElementById("hourglass-lottie");
  if (icon) icon.textContent = "";
  _hourglassLifecycleRetired = false;
  try {
    initHourglassAnimation();
  } catch (_e) {

  }
  return true;
}

// A task list has just come from a live service (called by fetchAndApplyTasks). After the grace
// the page that shows "service stopped" knows the service is back.
function noteServiceAnswered() {
  if (!_closedCard) return false;
  const sinceCloseMs = Date.now() - _closedCard.at;
  // A clock that went backwards must not hold the card up for good.
  if (sinceCloseMs >= 0 && sinceCloseMs < CLOSED_CARD_GRACE_MS) return false;
  return leaveClosedTerminalState();
}

function refreshPageSafely() {
  console.debug("Reloading page…");
  try {
    window.location.reload();
  } catch (reloadError) {
    console.error("Page reload failed:", reloadError);

    try {
      window.location.href = window.location.origin;
    } catch (redirectError) {
      console.error("Page redirect failed:", redirectError);

      try {
        window.location.href = "about:blank";
      } catch (blankError) {
        console.error("All page navigation failed:", blankError);
      }
    }
  }
}

function stopContentPolling() {
  console.debug("[app.js] stopContentPolling called, but polling is disabled");
}

function isMobileDevice() {
  return (
    /Android|webOS|iPhone|iPad|iPod|BlackBerry|IEMobile|Opera Mini/i.test(
      navigator.userAgent,
    ) ||
    (navigator.maxTouchPoints &&
      navigator.maxTouchPoints > 2 &&
      /MacIntel/.test(navigator.platform))
  );
}

function detectPlatform() {
  const platform = navigator.platform.toLowerCase();
  const userAgent = navigator.userAgent.toLowerCase();

  if (platform.includes("mac") || userAgent.includes("mac")) {
    return "mac";
  } else if (platform.includes("win") || userAgent.includes("win")) {
    return "windows";
  } else if (platform.includes("linux") || userAgent.includes("linux")) {
    return "linux";
  }
  return "windows";
}

function initializeShortcutTooltip() {

  if (!isMobileDevice()) {
    const platform = detectPlatform();
    updateShortcutDisplay(platform);
    console.debug(
      `Desktop platform detected: ${platform}, shortcut hints applied`,
    );
  } else {
    console.debug("Mobile device detected, shortcut hints hidden");
  }
}

function setShortcutText(id, shortcut) {
  const element = document.getElementById(id);
  if (element) {
    element.textContent = shortcut;
  }
}

function updateShortcutDisplay(platform) {
  const isMac = platform === "mac";
  const ctrlOrCmd = isMac ? "Cmd" : "Ctrl";
  const altOrOption = isMac ? "Option" : "Alt";

  setShortcutText("shortcut-submit", `${ctrlOrCmd}+Enter`);
  setShortcutText("shortcut-code", `${altOrOption}+C`);
  setShortcutText("shortcut-paste", `${ctrlOrCmd}+V`);
  setShortcutText("shortcut-upload", `${ctrlOrCmd}+U`);
  setShortcutText("shortcut-delete", "Delete");
}

function _isElementEventWired(element, wireFlag) {
  if (!element || !wireFlag) return false;
  if (element.dataset) {
    return element.dataset[wireFlag] === "true";
  }
  return element[`__${wireFlag}`] === true;
}

function _markElementEventWired(element, wireFlag) {
  if (!element || !wireFlag) return;
  if (element.dataset) {
    element.dataset[wireFlag] = "true";
    return;
  }
  element[`__${wireFlag}`] = true;
}

function bindOptionalClick(id, handler, options) {
  const opts = options || {};
  const wireFlag = opts.wireFlag || "aiiaAppClickWired";
  const logMissing = opts.logMissing !== false;
  const element = document.getElementById(id);
  if (!element || typeof element.addEventListener !== "function") {
    if (logMissing) {
      console.debug(`App button binding skipped: #${id} unavailable`);
    }
    return false;
  }
  if (_isElementEventWired(element, wireFlag)) {
    return true;
  }

  element.addEventListener("click", handler);
  _markElementEventWired(element, wireFlag);
  return true;
}

function handleCodePasteInsertClick() {
  const textarea = document.getElementById("code-paste-textarea");
  const text = textarea ? textarea.value || "" : "";
  if (!text.trim()) {
    showStatus(t("status.enterCode"), "error");
    return false;
  }
  insertCodeBlockIntoFeedbackTextarea(text);
  closeCodePasteModal();
  return true;
}

function handleCodePasteBackdropClick(e) {
  const codePastePanel = document.getElementById("code-paste-panel");
  if (e.target === codePastePanel) {
    closeCodePasteModal();
  }
}

function bindCodePasteModalControls() {
  bindOptionalClick("code-paste-close-btn", closeCodePasteModal, {
    wireFlag: "aiiaCodePasteCloseClickWired",
    logMissing: false,
  });
  bindOptionalClick("code-paste-cancel-btn", closeCodePasteModal, {
    wireFlag: "aiiaCodePasteCancelClickWired",
    logMissing: false,
  });
  bindOptionalClick("code-paste-insert-btn", handleCodePasteInsertClick, {
    wireFlag: "aiiaCodePasteInsertClickWired",
    logMissing: false,
  });
  bindOptionalClick("code-paste-panel", handleCodePasteBackdropClick, {
    wireFlag: "aiiaCodePasteBackdropClickWired",
    logMissing: false,
  });
}

async function testNotification() {
  try {
    const results = await notificationManager.sendNotification(
      t("status.testNotifyTitle"),
      t("status.testNotifyBody"),
      {
        tag: "test-notification",
        requireInteraction: false,
      },
    );
    // "Sent" only when the notification was shown (or, with that channel off, the sound
    // played). ``sendNotification`` never throws, so this used to say "sent" whatever had happened;
    // now a failure says why (the fallback's own sentence) or, when it has none, what to check.
    const outcome = notificationManager.describeTestResult(results);
    if (outcome.ok) {
      showStatus(t("status.testNotifySent"), "success");
    } else {
      showStatus(outcome.hint || t("status.testNotifyNotShown"), "error");
    }
  } catch (error) {
    console.error("Test notification failed:", error);
    showStatus(t("status.testNotifyFailed"), "error");
  }
}

// A key that edits text belongs to the field that has the focus.
function isEditableTarget(target) {
  if (!target) return false;
  if (target.isContentEditable) return true;
  const tagName =
    typeof target.tagName === "string" ? target.tagName.toUpperCase() : "";
  return tagName === "INPUT" || tagName === "TEXTAREA" || tagName === "SELECT";
}

function handleGlobalKeydown(event) {
  const isMac = detectPlatform() === "mac";
  const ctrlOrCmd = isMac ? event.metaKey : event.ctrlKey;
  const altOrOption = isMac ? event.altKey : event.altKey;

  if (ctrlOrCmd && event.key === "Enter") {
    event.preventDefault();
    // A held key repeats; once the answer has gone out, it would send the draft
    // of the next task.
    if (event.repeat) return;
    // The answer is behind a dialog, which is inert, and the key is meant for the dialog
    // (the insert-code box takes it itself: handleCodePasteModalKeydown).
    if (_isAriaModalOpen()) return;
    submitFeedback();
  } else if (
    altOrOption &&
    // On macOS Option+C types "ç", so event.key is not "c"; the key itself is KeyC.
    (event.key === "c" || (isMac && event.code === "KeyC"))
  ) {
    event.preventDefault();
    // A held key repeats; each repeat would insert the clipboard again as one more code
    // block (and ask the browser for the clipboard again). Same below: one press, one action.
    if (event.repeat) return;
    // Shortcuts that touch the answer do nothing while a dialog is open (same rule as
    // Cmd/Ctrl+Enter): otherwise the code would land in the answer box behind the dialog, and
    // the browser would ask for the clipboard from behind it.
    if (_isAriaModalOpen()) return;
    insertCodeFromClipboard();
  } else if (ctrlOrCmd && event.key === "v") {

    console.debug(`Shortcut: ${isMac ? "Cmd" : "Ctrl"}+V paste`);
  } else if (ctrlOrCmd && event.key === "u") {
    event.preventDefault();
    if (event.repeat) return;
    // The file picker would add its pictures to the answer behind the dialog (and the key
    // stays taken: without it the browser would show the source of the page).
    if (_isAriaModalOpen()) return;
    const uploadBtn = document.getElementById("upload-image-btn");
    if (uploadBtn && typeof uploadBtn.click === "function") {
      uploadBtn.click();
      console.debug(`Shortcut: ${isMac ? "Cmd" : "Ctrl"}+U upload image`);
    } else {
      console.debug("Shortcut upload skipped: upload button unavailable");
    }
  } else if (
    event.key === "Delete" &&
    selectedImages.length > 0 &&
    !isEditableTarget(event.target) &&
    // Delete clears every picture of the answer, with no question and no way back; with
    // the focus on a button of a dialog (the one that was just opened, say) it is not meant for that.
    !_isAriaModalOpen()
  ) {
    event.preventDefault();
    clearAllImages();
    console.debug("Shortcut: Delete clear all images");
  } else if (ctrlOrCmd && event.shiftKey && event.key === "N") {

    event.preventDefault();
    if (event.repeat) return;
    testNotification();
    console.debug(
      `Shortcut: ${isMac ? "Cmd" : "Ctrl"}+Shift+N test notification`,
    );
  }
}

let _globalKeydownHandlerWired = false;

function installGlobalKeydownHandler() {
  if (_globalKeydownHandlerWired) return;
  document.addEventListener("keydown", handleGlobalKeydown);
  _globalKeydownHandlerWired = true;
}

function initializeApp() {

  initHourglassAnimation();

  loadConfig()
    .then(() => {

      console.debug("Config loaded");
      console.debug("Current config:", {
        has_content: config.has_content,
        persistent: config.persistent,
        prompt_length: config.prompt ? config.prompt.length : 0,
      });

      if (typeof initMultiTaskSupport === "function") {
        initMultiTaskSupport();
      }
    })
    .catch((error) => {
      console.error("Config load failed:", error);
      setTimeout(() => {
        console.debug("Config load failed, delayed multi-task init…");
        if (typeof initMultiTaskSupport === "function") {
          initMultiTaskSupport();
        }
      }, 3000);
    });

  initializeImageFeatures();

  startPeriodicCleanup();

  initializeShortcutTooltip();

  const settingsApplied = settingsManager.init().then(() => {
    settingsManager.applySettings({ syncBackend: false });
  });
  // The first task list of a page the offline page reloaded is announced at once; it waits
  // for this (multi_task.js _afterNotificationSettings) so that the user's notification settings,
  // not the defaults, decide how.
  window.__aiiaNotificationSettingsApplied = settingsApplied.catch(() => {});
  settingsApplied
    .then(() => notificationManager.init())
    .then(() => {
      console.debug("Notification manager initialized");
    })
    .catch((error) => {
      console.warn("Settings or notification manager init failed:", error);
    });

  bindOptionalClick("insert-code-btn", insertCodeFromClipboard, {
    wireFlag: "aiiaInsertCodeClickWired",
  });
  bindOptionalClick("submit-btn", submitFeedback, {
    wireFlag: "aiiaSubmitClickWired",
  });
  bindOptionalClick("close-btn", closeInterface, {
    wireFlag: "aiiaCloseClickWired",
  });

  bindCodePasteModalControls();

  installGlobalKeydownHandler();

  // The audio is unlocked by the notification manager, which owns the context (it used to
  // be here, as a one-shot on click/keydown/touchstart: it was used up by a touch that does not
  // unlock audio on iOS, by a key such as Escape, and by any gesture before the context existed).
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", initializeApp);
} else {

  initializeApp();
}
