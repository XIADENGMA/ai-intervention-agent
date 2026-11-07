(function () {
  "use strict";

  const TARGET_ID = "feedback-text";
  const COUNTER_ID = "feedback-char-counter";

  // R1037: the counter measures the answer in bytes, as the server's limit does (a text field of
  // a form may not be larger than MAX_FORM_MEMORY_SIZE bytes), and the limit is the server's own:
  // the page writes it on the counter as data-max-bytes. From WARN_PERCENT of it the label shows
  // "used / limit" and turns amber, over it red. No usable limit (none written, or not a whole
  // number above zero): the counter only counts.
  const WARN_PERCENT = 80;
  const WARN_CLASS = "warn";
  const DANGER_CLASS = "danger";
  const LIMIT_ATTRIBUTE = "data-max-bytes";
  const I18N_KEY = "feedback.byteCounter";
  let activeBinding = null;

  function _formatCount(count) {

    if (typeof Intl !== "undefined" && Intl.NumberFormat) {
      try {
        return new Intl.NumberFormat().format(count);
      } catch (_e) {
        return String(count);
      }
    }
    return String(count);
  }

  const FALLBACK_TEXT = {
    "feedback.byteCounter": "{{size}} bytes",
  };

  function _t(key, params) {
    try {
      if (
        typeof window !== "undefined" &&
        window.AIIA_I18N &&
        typeof window.AIIA_I18N.t === "function"
      ) {
        const v = window.AIIA_I18N.t(key, params);
        if (typeof v === "string" && v && v !== key) return v;
      }
    } catch (_e) {

    }
    const fb = FALLBACK_TEXT[key];
    if (typeof fb !== "string") return key;
    if (!params) return fb;
    return fb.replace(/\{\{(\w+)\}\}/g, function (_m, k) {
      return params[k] != null ? String(params[k]) : "";
    });
  }

  // The bytes the text takes in the request: UTF-8, and every line break (LF, CR LF or CR) as
  // CR LF, which is how a browser puts a text field in a multipart body (the text area itself
  // holds LF). A lone surrogate has no UTF-8 form: it is sent as U+FFFD, three bytes.
  function _wireBytes(text) {
    let bytes = 0;
    const length = text.length;
    for (let i = 0; i < length; i += 1) {
      const unit = text.charCodeAt(i);
      if (unit < 0x80) {
        if (unit === 10) {
          bytes += 2;
        } else if (unit === 13) {
          bytes += 2;
          if (i + 1 < length && text.charCodeAt(i + 1) === 10) i += 1;
        } else {
          bytes += 1;
        }
      } else if (unit < 0x800) {
        bytes += 2;
      } else if (
        unit >= 0xd800 &&
        unit <= 0xdbff &&
        i + 1 < length &&
        (text.charCodeAt(i + 1) & 0xfc00) === 0xdc00
      ) {
        bytes += 4;
        i += 1;
      } else {
        bytes += 3;
      }
    }
    return bytes;
  }

  // The limit the server wrote on the counter, or null: nothing written, or not a whole number
  // above zero.
  function _readLimit(counter) {
    if (!counter || typeof counter.getAttribute !== "function") return null;
    const raw = counter.getAttribute(LIMIT_ATTRIBUTE);
    if (typeof raw !== "string" || !/^[0-9]+$/.test(raw.trim())) return null;
    const limit = Number(raw.trim());
    return Number.isSafeInteger(limit) && limit > 0 ? limit : null;
  }

  function _nearLimit(bytes, limit) {
    return limit !== null && bytes * 100 >= limit * WARN_PERCENT;
  }

  function _resolveLabel(bytes, limit) {
    const size = _nearLimit(bytes, limit)
      ? _formatCount(bytes) + " / " + _formatCount(limit)
      : _formatCount(bytes);
    return _t("feedback.byteCounter", { size: size });
  }

  // The server refuses a field of more than the limit (exactly the limit is taken).
  function _applyThresholdClass(node, bytes, limit) {
    if (!node || !node.classList) return;
    node.classList.remove(WARN_CLASS, DANGER_CLASS);
    if (limit === null || limit === undefined) return;
    if (bytes > limit) {
      node.classList.add(DANGER_CLASS);
    } else if (_nearLimit(bytes, limit)) {
      node.classList.add(WARN_CLASS);
    }
  }

  function updateCounter(textarea, counter) {
    if (!textarea || !counter) return 0;
    // submitFeedback sends the trimmed text, so that is what is measured.
    const bytes = _wireBytes((textarea.value || "").trim());
    if (bytes === 0) {
      counter.hidden = true;
      counter.textContent = "";
      _applyThresholdClass(counter, 0, null);
      return 0;
    }
    const limit = _readLimit(counter);
    counter.hidden = false;
    counter.textContent = _resolveLabel(bytes, limit);
    _applyThresholdClass(counter, bytes, limit);
    return bytes;
  }

  function handleInput() {
    if (!activeBinding) return;
    updateCounter(activeBinding.textarea, activeBinding.counter);
  }

  function refresh() {
    if (!activeBinding) return 0;
    return updateCounter(activeBinding.textarea, activeBinding.counter);
  }

  function init() {
    const textarea = document.getElementById(TARGET_ID);
    const counter = document.getElementById(COUNTER_ID);
    if (!textarea || !counter) return null;
    if (activeBinding) {
      if (activeBinding.textarea === textarea && activeBinding.counter === counter) {
        updateCounter(textarea, counter);
        return activeBinding;
      }
      if (activeBinding.textarea.removeEventListener) {
        activeBinding.textarea.removeEventListener("input", handleInput);
      }
    }
    textarea.addEventListener("input", handleInput);
    activeBinding = { textarea: textarea, counter: counter, handler: handleInput };

    updateCounter(textarea, counter);
    return activeBinding;
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }

  window.AIIA_FEEDBACK_CHAR_COUNTER = {
    TARGET_ID: TARGET_ID,
    COUNTER_ID: COUNTER_ID,
    WARN_PERCENT: WARN_PERCENT,
    WARN_CLASS: WARN_CLASS,
    DANGER_CLASS: DANGER_CLASS,
    LIMIT_ATTRIBUTE: LIMIT_ATTRIBUTE,
    I18N_KEY: I18N_KEY,
    _wireBytes: _wireBytes,
    _readLimit: _readLimit,
    _formatCount: _formatCount,
    _resolveLabel: _resolveLabel,
    _applyThresholdClass: _applyThresholdClass,
    updateCounter: updateCounter,
    refresh: refresh,
    init: init,
  };
})();
