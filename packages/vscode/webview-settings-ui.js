(function () {

  let vscode = null;
  try {
    vscode =
      typeof globalThis !== "undefined" &&
      globalThis &&
      globalThis.__AIIA_VSCODE_API
        ? globalThis.__AIIA_VSCODE_API
        : null;
  } catch (e) {
    vscode = null;
  }
  if (!vscode) {
    try {
      vscode = acquireVsCodeApi();
    } catch (e) {
      vscode = null;
    }
  }

  const cfgEl =
    typeof document !== "undefined"
      ? document.getElementById("aiia-config")
      : null;
  const SERVER_URL =
    cfgEl && cfgEl.getAttribute("data-server-url")
      ? String(cfgEl.getAttribute("data-server-url"))
      : "";

  function postMessage(message) {
    try {
      if (vscode && typeof vscode.postMessage === "function") {
        vscode.postMessage(message);
        return true;
      }
    } catch (e) {

    }
    return false;
  }

  function postNotificationEvent(event) {
    postMessage({ type: "notify", event: event || {} });
  }

  function postStatusInfo(message, options) {
    postNotificationEvent({
      title: "AI Intervention Agent",
      message: String(message || ""),
      trigger: "immediate",
      types: ["vscode"],
      metadata: Object.assign(
        { presentation: "statusBar", severity: "info", timeoutMs: 3000 },
        options || {},
      ),
      source: "webview-settings-ui",
      dedupeKey: message ? "status:" + String(message).slice(0, 200) : "",
    });
  }

  (function ensureI18nReady() {
    try {
      var i18n =
        (typeof globalThis !== "undefined" && globalThis.AIIA_I18N) ||
        (typeof window !== "undefined" && window.AIIA_I18N);
      if (!i18n || typeof i18n.registerLocale !== "function") return;
      var langs =
        typeof i18n.getAvailableLangs === "function"
          ? i18n.getAvailableLangs()
          : [];
      if (langs.length > 0) return;
      var allLocales =
        (typeof window !== "undefined" && window.__AIIA_I18N_ALL_LOCALES) ||
        null;
      if (allLocales && typeof allLocales === "object") {
        var keys = Object.keys(allLocales);
        for (var i = 0; i < keys.length; i++) {
          if (allLocales[keys[i]] && typeof allLocales[keys[i]] === "object") {
            i18n.registerLocale(keys[i], allLocales[keys[i]]);
          }
        }
      }
      var loc =
        (typeof window !== "undefined" && window.__AIIA_I18N_LOCALE) || null;
      var lang =
        (typeof window !== "undefined" && window.__AIIA_I18N_LANG) || "";
      if (loc && typeof loc === "object" && lang) {
        i18n.registerLocale(String(lang), loc);
        if (typeof i18n.setLang === "function") i18n.setLang(String(lang));
      }
    } catch (e) {

    }
  })();

  function t(key, params) {
    try {
      var i18n =
        (typeof globalThis !== "undefined" && globalThis.AIIA_I18N) ||
        (typeof window !== "undefined" && window.AIIA_I18N);
      if (i18n && typeof i18n.t === "function") return i18n.t(key, params);
    } catch (e) {

    }
    return key;
  }

  function retranslateSettingsPanel() {
    var panel = document.getElementById("settingsPanel");
    if (!panel) return;
    var els = panel.querySelectorAll("[data-i18n]");
    for (var i = 0; i < els.length; i++) {
      var key = els[i].getAttribute("data-i18n");
      if (!key) continue;
      var ver = els[i].getAttribute("data-i18n-version");
      var val = ver ? t(key, { version: ver }) : t(key);
      if (val && val !== key) els[i].textContent = val;
    }
    var titles = panel.querySelectorAll("[data-i18n-title]");
    for (var j = 0; j < titles.length; j++) {
      var tKey = titles[j].getAttribute("data-i18n-title");
      if (!tKey) continue;
      var tVal = t(tKey);
      if (tVal && tVal !== tKey) {
        titles[j].setAttribute("title", tVal);
        if (titles[j].hasAttribute("aria-label"))
          titles[j].setAttribute("aria-label", tVal);
      }
    }
    var phs = panel.querySelectorAll("[data-i18n-placeholder]");
    for (var k = 0; k < phs.length; k++) {
      var phKey = phs[k].getAttribute("data-i18n-placeholder");
      if (!phKey) continue;
      var phVal = t(phKey);
      if (phVal && phVal !== phKey) phs[k].setAttribute("placeholder", phVal);
    }
  }
  try {
    globalThis.__AIIA_retranslateSettingsPanel = retranslateSettingsPanel;
  } catch (e) {

  }

  function rerenderSettingsDynamicText() {
    if (typeof rerenderBarkBaseUrlStatus === "function") {
      rerenderBarkBaseUrlStatus();
    }
    for (const kind of Object.keys(PROMPT_LIST_IDS)) {
      syncPromptList(kind);
    }
  }
  try {
    globalThis.__AIIA_rerenderSettingsDynamicText = rerenderSettingsDynamicText;
  } catch (e) {

  }

  function getNotifyCore() {
    try {
      return globalThis && globalThis.AIIAWebviewNotifyCore
        ? globalThis.AIIAWebviewNotifyCore
        : null;
    } catch (e) {
      try {
        return window && window.AIIAWebviewNotifyCore
          ? window.AIIAWebviewNotifyCore
          : null;
      } catch (_) {
        return null;
      }
    }
  }

  function getHelpers() {
    try {
      return globalThis && globalThis.AIIAWebviewHelpers
        ? globalThis.AIIAWebviewHelpers
        : null;
    } catch (e) {
      return null;
    }
  }

  function computeHash(settings) {
    try {
      return JSON.stringify(settings || {});
    } catch (e) {
      return String(Date.now());
    }
  }

  const SETTINGS_AUTO_REFRESH_MS = 2000;
  let settingsAutoRefreshTimer = null;
  let settingsDirty = false;
  let settingsEditEpoch = 0;
  let settingsRemoteChangedWhileDirty = false;
  let isPopulatingSettingsForm = false;
  let lastNotificationSettingsHash = "";
  let settingsHintClearTimer = null;
  let lastBarkBaseUrlStatus = null;
  let rerenderBarkBaseUrlStatus = null;

  const SETTINGS_AUTO_SAVE_DEBOUNCE_MS = 500;
  const SETTINGS_AUTO_SAVE_TIMEOUT_MS = 3500;
  let settingsAutoSaveTimer = null;
  let settingsAutoSaveAbortController = null;
  let settingsAutoSaveInFlight = false;
  let settingsAutoSavePending = false;
  let settingsAutoSaveFlushWhenClosed = false;
  let feedbackConfigSavePromise = null;
  let pendingFeedbackConfigUpdates = null;
  let feedbackConfigEditEpoch = 0;
  const FEEDBACK_CONFIG_SAVE_DEBOUNCE_MS = 800;
  let feedbackConfigDebounceTimer = null;
  let pendingDebouncedFeedbackConfigUpdates = null;

  // What had focus when the dialog opened, to give it back when it closes.
  let settingsOpener = null;
  // The parts of the page made inert while the dialog is open (only those this code changed).
  let settingsInertElements = [];
  // The countdown the server holds, to put back when what was typed is not a number.
  let lastFeedbackCountdown = 240;

  const SETTINGS_FOCUSABLE_SELECTOR =
    'a[href], button, input, select, textarea, [tabindex]:not([tabindex="-1"])';
  const FEEDBACK_COUNTDOWN_MIN = 10;
  const FEEDBACK_COUNTDOWN_MAX = 3600;

  let uiInitialized = false;

  function setSettingsHint(message, isError, autoClearMs) {
    const text = message ? String(message).trim() : "";

    if (text) {
      const toast =
        typeof globalThis !== "undefined" && globalThis.__AIIA_showToast;
      if (toast) {
        toast(text, {
          kind: isError ? "error" : "success",
          timeoutMs: isError ? 4000 : autoClearMs || 1400,
          dedupeKey:
            "settings:" + (isError ? "err:" : "ok:") + text.slice(0, 40),
        });
        return;
      }
    }

    const hint = document.getElementById("settingsHint");
    if (!hint) return;
    hint.textContent = text;

    hint.classList.toggle("aiia-error", !!isError);
    hint.classList.toggle("aiia-has-message", !!text);

    if (settingsHintClearTimer) {
      clearTimeout(settingsHintClearTimer);
      settingsHintClearTimer = null;
    }
    if (!isError && text && autoClearMs && autoClearMs > 0) {
      settingsHintClearTimer = setTimeout(() => {
        try {
          const overlay = document.getElementById("settingsOverlay");

          if (!overlay || overlay.classList.contains("hidden")) return;
          setSettingsHint("", false);
        } catch (e) {

        }
      }, autoClearMs);
    }
  }

  function isSettingsOverlayOpen() {
    const overlay = document.getElementById("settingsOverlay");
    return !!(overlay && !overlay.classList.contains("hidden"));
  }

  function setBarkDeviceKeyRevealed(revealed) {
    const input = document.getElementById("notifyBarkDeviceKey");
    const toggle = document.getElementById("settingsBarkDeviceKeyToggleBtn");
    if (input) input.type = revealed ? "text" : "password";
    if (!toggle) return;
    const key = revealed
      ? "settings.bark.deviceKeyHide"
      : "settings.bark.deviceKeyShow";
    const label = revealed
      ? t("settings.bark.deviceKeyHide")
      : t("settings.bark.deviceKeyShow");
    toggle.setAttribute("data-state", revealed ? "shown" : "hidden");
    toggle.setAttribute("data-i18n-title", key);
    if (label && label !== key) {
      toggle.setAttribute("title", label);
      toggle.setAttribute("aria-label", label);
    }
  }

  function syncBarkFieldsVisibility() {
    const enabledEl = document.getElementById("notifyBarkEnabled");
    const enabled = !!(enabledEl && enabledEl.checked);
    const fields = document.getElementById("settingsBarkFields");
    if (fields) fields.hidden = !enabled;
    const testBtn = document.getElementById("settingsTestBarkBtn");
    if (testBtn) testBtn.hidden = !enabled;
    if (!enabled) setBarkDeviceKeyRevealed(false);
  }

  // The master switch gates every channel (the server sends nothing when it is off), so the channels
  // under it look inactive. They stay usable: Bark can be set up before the master switch is turned on.
  function syncChannelsMuted() {
    const master = document.getElementById("notifyEnabled");
    const channels = document.getElementById("settingsChannels");
    if (!master || !channels) return;
    channels.classList.toggle("is-muted", !master.checked);
  }

  // The options of a Bark push (alert level, sound, group, history ...).  The table of them and the
  // functions that read a value are in webview-helpers.js, the same ones the Web UI page has; this
  // script puts them in boxes, one box per option, named notify + the name of the option (notifyBarkLevel).
  // A box shows what the server keeps, and what the server would refuse never leaves the panel: a refused
  // value is a 400 for the whole save, so one wrong box would stop every other setting from being saved.
  function barkOptionTable() {
    const helpers = getHelpers();
    return helpers && Array.isArray(helpers.BARK_OPTIONS)
      ? helpers.BARK_OPTIONS
      : [];
  }

  function barkBoxId(option) {
    return "notify" + option.key.charAt(0).toUpperCase() + option.key.slice(1);
  }

  function barkOptionOfBox(id) {
    return barkOptionTable().find((option) => barkBoxId(option) === id);
  }

  // What the server holds, by the names of the panel: the copy of the settings the panel keeps, read the way
  // the server reads a file, so a value that cannot be used is the default.
  function keptBarkOptions() {
    const helpers = getHelpers();
    if (!helpers || typeof helpers.readBarkOptions !== "function") return {};
    const core = getNotifyCore();
    const cached =
      core && typeof core.getCachedNotificationSettings === "function"
        ? core.getCachedNotificationSettings()
        : null;
    return helpers.readBarkOptions(cached, "key");
  }

  // `value` is what a reader of webview-helpers.js returned or the fallback of the option, so it is never
  // undefined: a switch gets a boolean and every other box gets text or a number.
  function showBarkOption(option, value) {
    const box = document.getElementById(barkBoxId(option));
    if (!box) return;
    if (option.flag) {
      box.checked = value;
    } else {
      box.value = String(value);
    }
  }

  // The volume applies to the Critical level only, so its row is shown only then.
  function syncBarkVolumeVisibility() {
    const level = document.getElementById("notifyBarkLevel");
    const row = document.getElementById("settingsBarkVolumeField");
    if (row) row.hidden = !(level && level.value === "critical");
  }

  // The link to open and the check that a phone can reach this page matter only when a tap opens a link.
  function syncBarkLinkFieldsVisibility() {
    const action = document.getElementById("notifyBarkAction");
    const fields = document.getElementById("settingsBarkLinkFields");
    if (fields) fields.hidden = !(action && action.value === "url");
  }

  // The options as the boxes hold them.  A value the server would refuse (a sound with a space in it, an
  // image address that is no address) is not sent: the value the server holds is sent in its place, so the
  // text that is being typed cannot stop the other settings from being saved.
  function collectBarkOptions() {
    const kept = keptBarkOptions();
    const options = {};
    for (const option of barkOptionTable()) {
      const box = document.getElementById(barkBoxId(option));
      if (!box) continue;
      const value = option.read(
        option.flag ? !!box.checked : String(box.value || ""),
      );
      options[option.key] = value === undefined ? kept[option.key] : value;
    }
    return options;
  }

  // What the test push carries: the options as collected, under the names of /api/test-bark.
  function barkOptionsForTest(updates) {
    const body = {};
    for (const option of barkOptionTable()) {
      if (option.sendOnTest && updates && updates[option.key] !== undefined) {
        body[option.server] = updates[option.key];
      }
    }
    return body;
  }

  // The words for a value that was refused.  Both keys are spelled out in full on purpose: the i18n scans
  // only find plain string literals.
  function barkRefusedHint(option) {
    if (option.key === "barkSound") return t("settings.hint.barkSoundInvalid");
    if (option.key === "barkImage") return t("settings.hint.barkImageInvalid");
    return "";
  }

  // A box was changed (the change event comes when a choice is made or the box loses focus, not at every key).
  // The box shows what the server will keep (a number cut to its range, a line with its spaces folded); a value
  // that the server would refuse goes back to what was kept, and for the two boxes with a strict format the
  // person is told what the format is.  A switch has nothing to cut and nothing to refuse.
  function handleBarkOptionChange(box) {
    const option = barkOptionOfBox(box && box.id ? String(box.id) : "");
    if (!option || option.flag) return;
    const value = option.read(String(box.value || ""));
    if (value === undefined) {
      showBarkOption(option, keptBarkOptions()[option.key]);
      const words = barkRefusedHint(option);
      if (words) setSettingsHint(words, true);
      return;
    }
    if (box.value !== String(value)) box.value = String(value);
  }

  function populateSettingsForm(settings) {
    isPopulatingSettingsForm = true;
    try {
      const setChecked = (id, value) => {
        const el = document.getElementById(id);
        if (el) el.checked = !!value;
      };
      const setValue = (id, value) => {
        const el = document.getElementById(id);
        if (el)
          el.value = value === undefined || value === null ? "" : String(value);
      };

      const s = settings || {};
      setChecked("notifyEnabled", s.enabled);
      setChecked("notifyMacOSNativeEnabled", s.macosNativeEnabled);

      setChecked("notifyBarkEnabled", s.barkEnabled);
      setValue("notifyBarkUrl", s.barkUrl);
      setValue("notifyBarkDeviceKey", s.barkDeviceKey);
      setValue("notifyBarkIcon", s.barkIcon);
      setValue("notifyBarkAction", s.barkAction);
      setValue("notifyBarkUrlTemplate", s.barkUrlTemplate);
      const helpers = getHelpers();
      if (helpers && typeof helpers.readBarkOptions === "function") {
        const options = helpers.readBarkOptions(s, "key");
        for (const option of barkOptionTable()) {
          showBarkOption(option, options[option.key]);
        }
      }
      syncBarkVolumeVisibility();
      syncBarkLinkFieldsVisibility();
      syncBarkFieldsVisibility();
      syncChannelsMuted();
    } finally {
      isPopulatingSettingsForm = false;
    }
  }

  function collectSettingsForm() {
    const getChecked = (id) => {
      const el = document.getElementById(id);
      return !!(el && el.checked);
    };
    const getValue = (id) => {
      const el = document.getElementById(id);
      return el ? String(el.value || "") : "";
    };

    const updates = {
      enabled: getChecked("notifyEnabled"),
      macosNativeEnabled: getChecked("notifyMacOSNativeEnabled"),

      barkEnabled: getChecked("notifyBarkEnabled"),
      // A blank Push URL or click-link template means the default, here and on the
      // Web UI page alike; whitespace alone is blank (the server strips a URL, so a URL of
      // spaces would be no URL at all).
      barkUrl: getValue("notifyBarkUrl").trim() || "https://api.day.app/push",
      barkDeviceKey: getValue("notifyBarkDeviceKey"),
      barkIcon: getValue("notifyBarkIcon"),
      barkAction: getValue("notifyBarkAction") || "none",
      barkUrlTemplate:
        getValue("notifyBarkUrlTemplate").trim() ||
        "{base_url}/?task_id={task_id}",
    };
    return Object.assign(updates, collectBarkOptions());
  }

  function markSettingsDirty() {
    if (isPopulatingSettingsForm) return;
    settingsEditEpoch += 1;
    settingsDirty = true;
    scheduleSettingsAutoSave();
  }

  function scheduleSettingsAutoSave() {
    if (!isSettingsOverlayOpen()) return;
    if (settingsAutoSaveTimer) {
      clearTimeout(settingsAutoSaveTimer);
      settingsAutoSaveTimer = null;
    }
    settingsAutoSaveTimer = setTimeout(() => {
      saveSettings({ silent: true });
    }, SETTINGS_AUTO_SAVE_DEBOUNCE_MS);
  }

  function stopSettingsAutoSave() {
    if (settingsAutoSaveTimer) {
      clearTimeout(settingsAutoSaveTimer);
      settingsAutoSaveTimer = null;
    }
    settingsAutoSavePending = false;
    settingsAutoSaveFlushWhenClosed = false;
    try {
      if (
        settingsAutoSaveAbortController &&
        typeof settingsAutoSaveAbortController.abort === "function"
      ) {
        settingsAutoSaveAbortController.abort();
      }
    } catch (e) {

    } finally {
      settingsAutoSaveAbortController = null;
      settingsAutoSaveInFlight = false;
    }
  }

  function flushSettingsAutoSaveBeforeClose() {
    const hadScheduledSave = !!settingsAutoSaveTimer;
    if (settingsAutoSaveTimer) {
      clearTimeout(settingsAutoSaveTimer);
      settingsAutoSaveTimer = null;
    }
    if (
      hadScheduledSave ||
      settingsDirty ||
      settingsAutoSavePending ||
      settingsAutoSaveInFlight
    ) {
      settingsAutoSaveFlushWhenClosed = true;
      saveSettings({ silent: true, allowWhenClosed: true });
    }
  }

  function startSettingsAutoRefresh() {
    if (settingsAutoRefreshTimer) return;
    settingsAutoRefreshTimer = setInterval(() => {

      refreshNotificationSettingsFromServer({ force: false, silent: true });
    }, SETTINGS_AUTO_REFRESH_MS);
  }

  function stopSettingsAutoRefresh({ preserveAutoSave = false } = {}) {
    if (settingsAutoRefreshTimer) {
      clearInterval(settingsAutoRefreshTimer);
      settingsAutoRefreshTimer = null;
    }
    if (!preserveAutoSave) {
      stopSettingsAutoSave();
      settingsDirty = false;
      settingsRemoteChangedWhileDirty = false;
    }
  }

  async function refreshNotificationSettingsFromServer({
    force = false,
    silent = false,
    allowWhenClosed = false,
  } = {}) {
    const overlayOpen = isSettingsOverlayOpen();

    if (!overlayOpen && !allowWhenClosed) return false;

    const core = getNotifyCore();
    if (
      !core ||
      typeof core.refreshNotificationSettingsFromServer !== "function"
    ) {
      if (!silent && overlayOpen) {
        setSettingsHint(t("settings.hint.coreNotReady"), true);
      }
      return false;
    }

    const refreshEditEpoch = settingsEditEpoch;
    let result = null;
    try {
      result = await core.refreshNotificationSettingsFromServer({
        force,
        silent: true,
      });
    } catch (e) {
      result = null;
    }
    if (!result || !result.ok) {
      if (!silent && overlayOpen) {
        const msg =
          result && result.message
            ? String(result.message)
            : t("settings.hint.loadFailed");
        setSettingsHint(
          t("settings.hint.loadFailedReason", { reason: msg }),
          true,
        );
      }
      return false;
    }

    const next =
      result && result.settings
        ? result.settings
        : core.getCachedNotificationSettings
          ? core.getCachedNotificationSettings()
          : null;
    const nextHash = computeHash(next);
    const changed =
      !lastNotificationSettingsHash ||
      nextHash !== lastNotificationSettingsHash;
    const editedDuringRefresh = refreshEditEpoch !== settingsEditEpoch;

    if (force || (!settingsDirty && changed)) {
      if (editedDuringRefresh) {
        return true;
      }
      lastNotificationSettingsHash = nextHash;
      settingsDirty = false;
      settingsRemoteChangedWhileDirty = false;
      if (overlayOpen) {
        populateSettingsForm(next);
        if (!silent) {

          setSettingsHint(t("settings.hint.loaded"), false, 1200);
        }
      }
      return true;
    }

    if (changed && settingsDirty && !settingsRemoteChangedWhileDirty) {
      settingsRemoteChangedWhileDirty = true;
      if (!silent && overlayOpen) {
        setSettingsHint(t("settings.hint.remoteChanged"), true);
      }
    }

    return true;
  }

  function focusElement(el) {
    if (!el || typeof el.focus !== "function") return false;
    try {
      el.focus({ preventScroll: true });
      return true;
    } catch (_e) {
      try {
        el.focus();
        return true;
      } catch (_e2) {
        return false;
      }
    }
  }

  // While the dialog is open nothing behind it can be reached: not by the pointer, Tab or a screen reader.
  // The toast host stays live (it carries the messages the dialog raises); only what this code made inert
  // is made reachable again, so a part of the page that was inert before stays that way.
  function setBackgroundInert(on) {
    if (!on) {
      const held = settingsInertElements;
      settingsInertElements = [];
      for (const el of held) {
        try {
          el.removeAttribute("inert");
        } catch (_e) {
          // the element is gone; nothing to give back
        }
      }
      return;
    }
    const body = document.body;
    if (!body || !body.children) return;
    for (const child of Array.from(body.children)) {
      const tag = String(child.tagName || "").toLowerCase();
      if (
        tag === "script" ||
        tag === "style" ||
        tag === "link" ||
        tag === "template"
      ) {
        continue;
      }
      if (child.id === "settingsOverlay" || child.id === "toastHost") continue;
      if (child.hasAttribute("inert")) continue;
      try {
        child.setAttribute("inert", "");
        settingsInertElements.push(child);
      } catch (_e) {
        // not an element we can mark; leave it
      }
    }
  }

  // Where focus goes when the dialog closes: back to what opened it; failing that to the settings button
  // that is on screen (the toolbar has one, the page without a task has its own).
  function restoreFocusAfterSettings() {
    const opener = settingsOpener;
    settingsOpener = null;
    if (opener && document.contains(opener)) {
      focusElement(opener);
      if (document.activeElement === opener) return;
    }
    // A button that is not on screen cannot take focus, so the check after the call passes it by.
    for (const id of ["settingsBtn", "settingsBtnNoContent"]) {
      const button = document.getElementById(id);
      if (!button) continue;
      focusElement(button);
      if (document.activeElement === button) return;
    }
  }

  function openSettingsOverlay() {
    const overlay = document.getElementById("settingsOverlay");
    const wasOpen = isSettingsOverlayOpen();
    if (!wasOpen) {
      const active = document.activeElement;
      settingsOpener = active && active !== document.body ? active : null;
    }
    if (overlay) overlay.classList.remove("hidden");
    if (!wasOpen) {
      setBackgroundInert(true);
      focusElement(document.getElementById("settingsPanel"));
    }
    startSettingsAutoRefresh();
  }

  function closeSettingsOverlay() {
    const wasOpen = isSettingsOverlayOpen();
    flushSettingsAutoSaveBeforeClose();
    _flushPendingFeedbackConfigSaveFromUi();
    const overlay = document.getElementById("settingsOverlay");
    if (overlay) overlay.classList.add("hidden");
    stopSettingsAutoRefresh({ preserveAutoSave: true });
    setSettingsHint("", false);
    try {
      setBarkDeviceKeyRevealed(false);
    } catch (_e) {

    }
    if (wasOpen) {
      setBackgroundInert(false);
      restoreFocusAfterSettings();
    }
  }

  // Tab stays inside the dialog: the controls that can take focus right now (a collapsed Bark group has none).
  function settingsTabStops() {
    const panel = document.getElementById("settingsPanel");
    if (!panel || typeof panel.querySelectorAll !== "function") return [];
    return Array.from(panel.querySelectorAll(SETTINGS_FOCUSABLE_SELECTOR)).filter(
      (el) => {
        if (el.disabled || el.hidden) return false;
        return (
          typeof el.getClientRects !== "function" ||
          el.getClientRects().length > 0
        );
      },
    );
  }

  function trapSettingsTab(event) {
    const panel = document.getElementById("settingsPanel");
    const stops = settingsTabStops();
    if (stops.length === 0) {
      event.preventDefault();
      focusElement(panel);
      return;
    }
    const active = document.activeElement;
    const inside = !!(panel && active && panel.contains(active));
    const first = stops[0];
    const last = stops[stops.length - 1];
    if (event.shiftKey) {
      if (!inside || active === panel || active === first) {
        event.preventDefault();
        focusElement(last);
      }
    } else if (!inside || active === last) {
      event.preventDefault();
      focusElement(first);
    }
  }

  function onSettingsKeydown(event) {
    if (!isSettingsOverlayOpen()) return;
    if (event.defaultPrevented || event.isComposing || event.keyCode === 229) {
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      closeSettingsOverlay();
      return;
    }
    if (event.key === "Tab") trapSettingsTab(event);
  }

  // What the server does with a countdown: a value that is not positive turns auto-resubmit off,
  // anything else is held to 10..3600.
  // null: not a number (the field is put back and the user is told).
  function normalizeFeedbackCountdown(raw) {
    const text = String(raw === undefined || raw === null ? "" : raw).trim();
    if (!text) return null;
    const n = Number(text);
    if (!Number.isFinite(n)) return null;
    if (n <= 0) return 0;
    return Math.min(
      FEEDBACK_COUNTDOWN_MAX,
      Math.max(FEEDBACK_COUNTDOWN_MIN, Math.round(n)),
    );
  }

  async function openSettings() {
    initUiOnce();
    openSettingsOverlay();
    setSettingsHint(t("settings.hint.loading"), false);

    try {
      await refreshNotificationSettingsFromServer({
        force: true,
        silent: false,
      });
    } catch (e) {
      setSettingsHint(
        t("settings.hint.loadFailedReason", {
          reason: e && e.message ? e.message : String(e),
        }),
        true,
      );
    }
    loadFeedbackConfig();
  }

  async function saveSettings({ silent = false, allowWhenClosed = false } = {}) {
    if (!allowWhenClosed && !isSettingsOverlayOpen()) return;
    if (!SERVER_URL) {
      if (!silent) setSettingsHint(t("settings.hint.syncFailedNoUrl"), true);
      return;
    }
    if (settingsAutoSaveInFlight) {

      settingsAutoSavePending = true;
      if (allowWhenClosed) {
        settingsAutoSaveFlushWhenClosed = true;
      }
      return;
    }
    settingsAutoSaveInFlight = true;

    let timeoutId = null;
    let currentSettingsAutoSaveAbortController = null;
    try {
      const core = getNotifyCore();
      const updates = collectSettingsForm();
      const base =
        core && typeof core.getCachedNotificationSettings === "function"
          ? core.getCachedNotificationSettings() || {}
          : {};
      const mergedFull = Object.assign({}, base, updates);
      const mergedHash = computeHash(mergedFull);

      if (mergedHash === lastNotificationSettingsHash) {
        settingsDirty = false;
        settingsRemoteChangedWhileDirty = false;
        if (!silent) setSettingsHint(t("settings.hint.noChange"), false, 1200);
        return;
      }

      if (!silent) {
        setSettingsHint(t("settings.hint.syncing"), false);
      }

      try {
        if (
          settingsAutoSaveAbortController &&
          typeof settingsAutoSaveAbortController.abort === "function"
        ) {
          settingsAutoSaveAbortController.abort();
        }
      } catch (e) {

      }

      const fetchOptions = {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Accept: "application/json",
        },
        body: JSON.stringify(updates),
        cache: "no-store",
      };
      if (typeof AbortController !== "undefined") {
        settingsAutoSaveAbortController = new AbortController();
        currentSettingsAutoSaveAbortController = settingsAutoSaveAbortController;
        fetchOptions.signal = currentSettingsAutoSaveAbortController.signal;
        timeoutId = setTimeout(() => {
          try {
            currentSettingsAutoSaveAbortController.abort();
          } catch (e) {

          }
        }, SETTINGS_AUTO_SAVE_TIMEOUT_MS);
      } else {
        settingsAutoSaveAbortController = null;
      }

      const resp = await fetch(
        SERVER_URL + "/api/update-notification-config",
        fetchOptions,
      );
      const data = await resp.json().catch(() => ({}));
      if (!resp.ok || !data || data.status !== "success") {
        const msg =
          data && data.message
            ? data.message
            : t("settings.hint.syncFailedHttp", { status: resp.status });
        setSettingsHint(msg, true);
        return;
      }

      try {
        if (core && typeof core.setCachedNotificationSettings === "function") {
          core.setCachedNotificationSettings(mergedFull);
        }
      } catch (e) {

      }
      postMessage({ type: "notificationSettingsChanged" });

      const hasPendingSave = settingsAutoSavePending;
      lastNotificationSettingsHash = mergedHash;
      settingsDirty = hasPendingSave;
      if (!hasPendingSave) {
        settingsRemoteChangedWhileDirty = false;
      }

      if (data.persisted === false) {
        // The server took the settings but could not write them (its config file cannot
        // be parsed): they hold until it restarts. "Saved" would be only half of the truth.
        setSettingsHint(t("settings.hint.notPersisted"), true);
      } else {
        setSettingsHint(t("settings.hint.synced"), false, 1200);
      }
    } catch (e) {
      const msg =
        e && e.name === "AbortError"
          ? t("settings.hint.timeout")
          : e && e.message
            ? e.message
            : String(e);
      setSettingsHint(t("settings.hint.syncFailed", { reason: msg }), true);
    } finally {
      if (timeoutId) clearTimeout(timeoutId);
      if (
        settingsAutoSaveAbortController ===
        currentSettingsAutoSaveAbortController
      ) {
        settingsAutoSaveAbortController = null;
      }
      settingsAutoSaveInFlight = false;
      if (settingsAutoSavePending) {
        settingsAutoSavePending = false;

        if (settingsDirty) {
          if (isSettingsOverlayOpen()) {
            scheduleSettingsAutoSave();
          } else if (settingsAutoSaveFlushWhenClosed || allowWhenClosed) {
            saveSettings({ silent: true, allowWhenClosed: true });
          }
        }
      } else if (!settingsDirty) {
        settingsAutoSaveFlushWhenClosed = false;
      }
    }
  }

  function nativeNotificationsAvailable() {
    // The extension host decides: a host that is not macOS (a Linux or Windows remote, for example)
    // cannot raise a macOS banner.
    const el = document.getElementById("aiia-config");
    const platform = el ? el.getAttribute("data-host-platform") : "";
    return !platform || platform === "darwin";
  }

  function testNotification() {
    try {
      const updates = collectSettingsForm();
      if (updates && updates.enabled === false) {
        setSettingsHint(t("settings.hint.notifyDisabled"), true);
        return;
      }
      const wantsNative = !!(updates && updates.macosNativeEnabled);
      const bannerShown = wantsNative && nativeNotificationsAvailable();
      // Both keys are spelled out in full on purpose: the i18n scans only find plain string literals.
      const hintText = bannerShown
        ? t("settings.hint.macosTestTriggered")
        : t("settings.hint.testInAppSent");
      setSettingsHint(hintText, false, 2000);

      const posted = postMessage({
        type: "notify",
        event: {
          title: t("settings.test.title"),
          message: t("settings.test.message"),
          trigger: "immediate",
          types: wantsNative ? ["vscode", "macos_native"] : ["vscode"],
          metadata: {
            isTest: true,
            diagnostic: true,
            kind: "test_notification",
            presentation: "auto",
            severity: "info",
            timeoutMs: 3000,
          },
          source: "webview-settings-ui",
          dedupeKey: "test:notification",
        },
      });
      if (!posted) {
        setSettingsHint(t("settings.hint.postFailed"), true);
        return;
      }
    } catch (e) {
      setSettingsHint(
        t("settings.hint.testFailed", {
          reason: e && e.message ? e.message : String(e),
        }),
        true,
      );
    }
  }

  async function initBarkBaseUrlStatus() {
    const item = document.getElementById("settingsBarkBaseUrlStatus");
    const message = document.getElementById("settingsBarkBaseUrlMessage");
    const suggestion = document.getElementById("settingsBarkBaseUrlSuggestion");
    const copyBtn = document.getElementById("settingsBarkBaseUrlCopyBtn");
    const recheckBtn = document.getElementById("settingsBarkBaseUrlRecheckBtn");
    if (!item || !message || !suggestion) return;

    const renderData = (data) => {
      const isLoopback = data.is_loopback === true;
      const effective = String(data.effective_base_url || "");
      const suggested = String(data.suggested_lan_base_url || "");
      const recommendation = String(data.recommendation || "ok");

      if (recommendation === "ok") {

        message.textContent = String(
          t("settings.bark.baseUrlStatusOk") || "",
        ).replace("{url}", effective);
        suggestion.textContent = "";
        if (copyBtn) copyBtn.hidden = true;
        item.hidden = false;
        return;
      }

      item.hidden = false;
      message.textContent =
        isLoopback && effective
          ? String(t("settings.bark.baseUrlStatusLoopback") || "").replace(
              "{url}",
              effective,
            )
          : t("settings.bark.baseUrlStatusUnreachable");

      if (suggested) {
        suggestion.textContent = t("settings.bark.baseUrlSuggestLan");
        if (copyBtn) {
          copyBtn.hidden = false;
          copyBtn.dataset.lanUrl = suggested;
          copyBtn.title = suggested;
        }
      } else {
        suggestion.textContent = t("settings.bark.baseUrlSuggestNoLan");
        if (copyBtn) {
          copyBtn.hidden = true;
          copyBtn.dataset.lanUrl = "";
        }
      }
    };

    const renderStatus = async () => {
      if (!SERVER_URL) {
        item.hidden = true;
        return;
      }
      try {
        const resp = await fetch(
          SERVER_URL + "/api/system/network-base-url-status",
          {
            method: "GET",
            cache: "no-store",
          },
        );
        if (!resp.ok) {
          item.hidden = true;
          return;
        }
        const data = await resp.json().catch(() => null);
        if (!data || data.success === false) {
          item.hidden = true;
          return;
        }

        lastBarkBaseUrlStatus = data;
        renderData(data);
      } catch (_e) {
        item.hidden = true;
      }
    };

    rerenderBarkBaseUrlStatus = () => {
      if (!lastBarkBaseUrlStatus || item.hidden) return;
      try {
        renderData(lastBarkBaseUrlStatus);
      } catch (_e) {

      }
    };

    if (recheckBtn) {
      recheckBtn.addEventListener("click", () => {
        renderStatus();
      });
    }
    if (copyBtn) {
      let feedbackTimer = null;
      copyBtn.addEventListener("click", async () => {
        const url =
          copyBtn.dataset && copyBtn.dataset.lanUrl
            ? copyBtn.dataset.lanUrl
            : "";
        if (!url) return;
        let copied = false;
        try {
          await navigator.clipboard.writeText(url);
          copied = true;
        } catch (_e) {
          copied = false;
        }
        copyBtn.textContent = copied
          ? t("settings.bark.baseUrlCopied")
          : t("ui.copy.failed");
        clearTimeout(feedbackTimer);
        feedbackTimer = setTimeout(() => {
          feedbackTimer = null;
          copyBtn.textContent = t("settings.bark.baseUrlCopyLan");
        }, 1500);
      });
    }

    await renderStatus();
  }

  async function testBark() {
    try {
      if (!SERVER_URL) {
        setSettingsHint(t("settings.hint.testFailedNoUrl"), true);
        return;
      }

      const updates = collectSettingsForm();
      setSettingsHint(t("settings.hint.testing"), false);
      const resp = await fetch(SERVER_URL + "/api/test-bark", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Accept: "application/json",
        },
        body: JSON.stringify(
          Object.assign(
            {
              bark_url: updates.barkUrl || "https://api.day.app/push",
              bark_device_key: updates.barkDeviceKey || "",
              bark_icon: updates.barkIcon || "",
              bark_action: updates.barkAction || "none",
              bark_url_template:
                updates.barkUrlTemplate || "{base_url}/?task_id={task_id}",
            },
            barkOptionsForTest(updates),
          ),
        ),
        cache: "no-store",
      });

      const data = await resp.json().catch(() => ({}));
      if (!resp.ok || !data || data.status !== "success") {
        const msg =
          data && data.message
            ? data.message
            : t("settings.hint.testFailedHttp", { status: resp.status });
        setSettingsHint(msg, true);
        return;
      }

      setSettingsHint(data.message || t("settings.hint.barkTestSent"), false);
      postStatusInfo(data.message || t("settings.hint.barkTestSent"));
    } catch (e) {
      setSettingsHint(
        t("settings.hint.testFailed", {
          reason: e && e.message ? e.message : String(e),
        }),
        true,
      );
    }
  }

  // The sentences of the loop that change with the rounds nobody answered and with the kind of task
  // (prompt_switching.py): the follow-up sentences and the suffix lines, two lists of rows, and the mode that
  // says what the rounds after the last sentence say.  The readers and the table of the two lists are in
  // webview-helpers.js, the same ones the settings page of the Web UI has, so a box shows what the
  // server keeps and the panel never sends what the server would refuse: a refused value is a 400 for the
  // whole save, and the panel saves by itself, so one wrong box would stop every other setting from being
  // saved.  Without the helpers the two folds are hidden and nothing is sent.
  const PROMPT_LIST_IDS = {
    followups: {
      fold: "settingsFollowupsFold",
      list: "feedbackFollowupsList",
      empty: "settingsFollowupsEmpty",
      add: "settingsFollowupsAdd",
      count: "settingsFollowupsCount",
      badge: "settingsFollowupsBadge",
      intro: "settingsFollowupsIntro",
    },
    presets: {
      fold: "settingsPresetsFold",
      list: "feedbackPresetsList",
      empty: "settingsPresetsEmpty",
      add: "settingsPresetsAdd",
      count: "settingsPresetsCount",
      badge: "settingsPresetsBadge",
      intro: "settingsPresetsIntro",
    },
  };
  const PROMPT_MODE_BOX = "feedbackResubmitMode";
  // The editor is read-only until the server has answered once: a row added to a list that was never read
  // would replace the server's list with that one row at the next save.  The epoch counts the edits of the
  // three settings, so that a later answer does not draw over what the person has changed since it was asked
  // for.
  let promptListsReady = false;
  let promptEditEpoch = 0;
  // What a built row holds (its boxes, its captions, its buttons), found again by the row.
  const promptRowParts = new WeakMap();
  const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
  const PROMPT_ROW_ICONS = {
    up: [["polyline", { points: "18 15 12 9 6 15" }]],
    down: [["polyline", { points: "6 9 12 15 18 9" }]],
    remove: [
      ["line", { x1: "18", y1: "6", x2: "6", y2: "18" }],
      ["line", { x1: "6", y1: "6", x2: "18", y2: "18" }],
    ],
  };

  // A list of the panel: the table of webview-helpers.js (key, read, max, first) with the ids of its
  // elements; null when the helpers are not there.
  function promptList(kind) {
    const helpers = getHelpers();
    const base = helpers && helpers.PROMPT_LISTS ? helpers.PROMPT_LISTS[kind] : null;
    return base ? Object.assign({}, base, { ids: PROMPT_LIST_IDS[kind] }) : null;
  }

  function setPromptProperty(id, property, value) {
    const element = document.getElementById(id);
    if (element) element[property] = value;
    return element;
  }

  // The mode and both lists, drawn from what the server sent (the readers decide what is kept); the source is
  // the config member of the answer, and the one caller has checked that there is one.  A row the person
  // added and left empty is gone after this; the server does not keep it either.
  function renderPromptSwitching(source) {
    const helpers = getHelpers();
    if (!helpers || !helpers.PROMPT_LISTS) return;
    promptListsReady = true;
    const mode = setPromptProperty(
      PROMPT_MODE_BOX,
      "value",
      helpers.readResubmitMode(source.resubmit_mode),
    );
    if (mode) mode.disabled = false;
    for (const kind of Object.keys(PROMPT_LIST_IDS)) {
      const spec = promptList(kind);
      fillPromptList(kind, spec.read(source[spec.key]));
    }
  }

  function fillPromptList(kind, values) {
    const spec = promptList(kind);
    const list = spec && document.getElementById(spec.ids.list);
    if (!list) return;
    while (list.firstChild) {
      list.removeChild(list.firstChild);
    }
    for (const value of values) {
      list.appendChild(buildPromptRow(kind, value));
    }
    syncPromptList(kind);
  }

  function initPromptSwitching() {
    const helpers = getHelpers();
    for (const kind of Object.keys(PROMPT_LIST_IDS)) {
      const ids = PROMPT_LIST_IDS[kind];
      if (!helpers || !helpers.PROMPT_LISTS) {
        setPromptProperty(ids.fold, "hidden", true);
        continue;
      }
      const add = document.getElementById(ids.add);
      if (add) add.addEventListener("click", () => addPromptRow(kind));
      // The folds start as the editor is until the server has answered: no row, the note, a button that waits.
      syncPromptList(kind);
    }
    const mode = document.getElementById(PROMPT_MODE_BOX);
    if (mode && helpers && helpers.PROMPT_LISTS) {
      mode.disabled = !promptListsReady;
      mode.addEventListener("change", () => {
        const value = helpers.readResubmitMode(mode.value);
        if (mode.value !== value) mode.value = value;
        promptEditEpoch += 1;
        _queueFeedbackConfigSaveFromUi({ resubmit_mode: value });
      });
    }
  }

  function promptButton(action) {
    const button = document.createElement("button");
    button.setAttribute("type", "button");
    button.className = "settings-prompt-btn";
    button.setAttribute("data-action", action);
    const icon = document.createElementNS(SVG_NAMESPACE, "svg");
    for (const [name, value] of Object.entries({
      class: "settings-prompt-icon",
      viewBox: "0 0 24 24",
      fill: "none",
      stroke: "currentColor",
      "stroke-width": "2",
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
      "aria-hidden": "true",
      focusable: "false",
    })) {
      icon.setAttribute(name, value);
    }
    for (const [tag, attributes] of PROMPT_ROW_ICONS[action]) {
      const shape = document.createElementNS(SVG_NAMESPACE, tag);
      for (const [name, value] of Object.entries(attributes)) {
        shape.setAttribute(name, value);
      }
      icon.appendChild(shape);
    }
    button.appendChild(icon);
    return button;
  }

  // One row: a head (the title and the three buttons that move the row up, move it down and remove it)
  // above its boxes.  The texts that depend on the language and on the place of the row are set by
  // syncPromptList.
  function buildPromptRow(kind, value) {
    const spec = promptList(kind);
    const row = document.createElement("li");
    row.className = "settings-prompt-row";
    const parts = { title: null, group: null, boxes: {}, captions: {}, buttons: {} };
    const head = document.createElement("div");
    head.className = "settings-prompt-row-head";
    parts.title = document.createElement("span");
    parts.title.className = "settings-prompt-row-title";
    head.appendChild(parts.title);
    const actions = document.createElement("div");
    actions.className = "settings-prompt-row-actions";
    for (const action of ["up", "down", "remove"]) {
      const button = promptButton(action);
      button.addEventListener("click", () => actOnPromptRow(kind, row, action));
      parts.buttons[action] = button;
      actions.appendChild(button);
    }
    head.appendChild(actions);
    row.appendChild(head);

    const boxes = document.createElement("div");
    boxes.className = "settings-prompt-row-boxes";
    parts.group = boxes;
    const makeBox = (field, tag, limit) => {
      const box = document.createElement(tag);
      if (tag === "textarea") box.setAttribute("rows", "2");
      else box.setAttribute("type", "text");
      box.setAttribute("maxlength", String(limit));
      box.setAttribute("aria-describedby", spec.ids.intro);
      if (tag === "input") {
        for (const name of ["autocomplete", "autocapitalize", "autocorrect"]) {
          box.setAttribute(name, "off");
        }
        box.setAttribute("spellcheck", "false");
      }
      box.addEventListener("input", () => savePromptList(kind));
      parts.boxes[field] = box;
      return box;
    };
    const field = (name, box) => {
      const label = document.createElement("label");
      label.className = "settings-field";
      const text = document.createElement("span");
      text.className = "settings-label";
      label.appendChild(text);
      label.appendChild(box);
      parts.captions[name] = text;
      return label;
    };
    const helpers = getHelpers();
    if (kind === "followups") {
      const box = makeBox("text", "textarea", helpers.PROMPT_TEXT_MAX);
      box.value = value;
      const wrapper = document.createElement("div");
      wrapper.className = "settings-field";
      wrapper.appendChild(box);
      boxes.appendChild(wrapper);
    } else {
      boxes.setAttribute("role", "group");
      const conditions = document.createElement("div");
      conditions.className = "settings-prompt-conditions";
      for (const [name, max] of [
        ["phase", helpers.PRESET_PHASE_MAX],
        ["label", helpers.PRESET_LABEL_MAX],
      ]) {
        const box = makeBox(name, "input", max);
        // The box shows what the server keeps: the spaces at both ends go when it is left.
        box.addEventListener("change", () => {
          const kept = helpers.readPresetCondition(box.value, max);
          if (box.value !== kept) box.value = kept;
          savePromptList(kind);
        });
        box.value = value[name];
        conditions.appendChild(field(name, box));
      }
      boxes.appendChild(conditions);
      const suffix = makeBox("suffix", "textarea", helpers.PROMPT_TEXT_MAX);
      suffix.value = value.suffix;
      boxes.appendChild(field("suffix", suffix));
    }
    row.appendChild(boxes);
    promptRowParts.set(row, parts);
    return row;
  }

  // The title of a row and the labels of its three buttons, with the number of the row in them.  The keys are
  // written out here, not looked up in a table, so that the checks of the locale files can find where each
  // one is used.
  function promptRowTexts(kind, number) {
    if (kind === "followups") {
      return {
        title: t("settings.feedback.followupRound", { number }),
        up: t("settings.feedback.followupMoveUp", { number }),
        down: t("settings.feedback.followupMoveDown", { number }),
        remove: t("settings.feedback.followupRemove", { number }),
      };
    }
    return {
      title: t("settings.feedback.presetLine", { number }),
      up: t("settings.feedback.presetMoveUp", { number }),
      down: t("settings.feedback.presetMoveDown", { number }),
      remove: t("settings.feedback.presetRemove", { number }),
    };
  }

  // Everything in the two lists that is a text for the person: the title of a row, its captions and
  // placeholders, the labels of its buttons (with the number of the row, which changes when a row moves), the
  // count and the empty note, and whether a button can still be used.
  function syncPromptList(kind) {
    const spec = promptList(kind);
    const list = spec && document.getElementById(spec.ids.list);
    if (!list) return;
    const rows = Array.from(list.children);
    rows.forEach((row, index) => {
      const parts = promptRowParts.get(row);
      if (!parts) return;
      const texts = promptRowTexts(kind, index + spec.first);
      parts.title.textContent = texts.title;
      for (const action of ["up", "down", "remove"]) {
        parts.buttons[action].setAttribute("aria-label", texts[action]);
        parts.buttons[action].setAttribute("title", texts[action]);
      }
      const atEdge = { up: index === 0, down: index === rows.length - 1 };
      for (const action of ["up", "down"]) {
        parts.buttons[action].setAttribute(
          "aria-disabled",
          atEdge[action] ? "true" : "false",
        );
      }
      if (kind === "followups") {
        const sentence = parts.boxes.text;
        sentence.setAttribute("aria-label", parts.title.textContent);
        sentence.setAttribute("placeholder", t("settings.feedback.followupPlaceholder"));
      } else {
        parts.group.setAttribute("aria-label", parts.title.textContent);
        parts.captions.phase.textContent = t("settings.feedback.presetPhase");
        parts.captions.label.textContent = t("settings.feedback.presetLabel");
        parts.captions.suffix.textContent = t("settings.feedback.presetSuffix");
        parts.boxes.phase.setAttribute(
          "placeholder",
          t("settings.feedback.presetPhasePlaceholder"),
        );
        parts.boxes.label.setAttribute(
          "placeholder",
          t("settings.feedback.presetLabelPlaceholder"),
        );
        parts.boxes.suffix.setAttribute(
          "placeholder",
          t("settings.feedback.presetSuffixPlaceholder"),
        );
      }
    });
    const count = rows.length;
    setPromptProperty(
      spec.ids.count,
      "textContent",
      t("settings.feedback.promptListCount", { count, max: spec.max }),
    );
    setPromptProperty(spec.ids.empty, "hidden", count > 0);
    setPromptProperty(
      spec.ids.add,
      "disabled",
      !promptListsReady || count >= spec.max,
    );
    const badge = setPromptProperty(spec.ids.badge, "textContent", String(count));
    if (badge) badge.hidden = count === 0;
  }

  // The rows as the boxes hold them; the readers decide what of it is kept.  null when the list is not in the
  // page: nothing was read, which is not the same as no rows (that would empty the server's list).
  function promptRowValues(kind) {
    const list = document.getElementById(PROMPT_LIST_IDS[kind].list);
    if (!list) return null;
    return Array.from(list.children).map((row) => {
      const parts = promptRowParts.get(row);
      if (!parts) return kind === "followups" ? "" : {};
      if (kind === "followups") return parts.boxes.text.value;
      return {
        phase: parts.boxes.phase.value,
        label: parts.boxes.label.value,
        suffix: parts.boxes.suffix.value,
      };
    });
  }

  function savePromptList(kind) {
    const spec = promptList(kind);
    if (!spec) return;
    const values = promptRowValues(kind);
    if (values === null) return;
    promptEditEpoch += 1;
    _queueFeedbackConfigSaveFromUi({ [spec.key]: spec.read(values) });
  }

  function firstPromptBox(row) {
    const parts = promptRowParts.get(row);
    if (!parts) return null;
    return parts.boxes.text || parts.boxes.phase || null;
  }

  // A new row is empty and changes nothing that is saved; the person is put in its first box.
  function addPromptRow(kind) {
    const spec = promptList(kind);
    const list = spec && document.getElementById(spec.ids.list);
    if (!list || !promptListsReady || list.children.length >= spec.max) return;
    const row = buildPromptRow(
      kind,
      kind === "followups" ? "" : { phase: "", label: "", suffix: "" },
    );
    list.appendChild(row);
    syncPromptList(kind);
    const box = firstPromptBox(row);
    if (box && typeof box.focus === "function") box.focus();
  }

  // The buttons of a row.  A move button at the end of the list stays in the tab order (aria-disabled, not
  // disabled) so that focus is not lost when the row reaches the end; it does nothing.  Moving a node drops
  // its focus in some browsers, so the button is focused again.
  function actOnPromptRow(kind, row, action) {
    const spec = promptList(kind);
    const list = spec && document.getElementById(spec.ids.list);
    if (!list) return;
    const rows = Array.from(list.children);
    const index = rows.indexOf(row);
    if (index < 0) return;
    const parts = promptRowParts.get(row);
    if (action === "remove") {
      list.removeChild(row);
      syncPromptList(kind);
      savePromptList(kind);
      const rest = Array.from(list.children);
      const next = rest.length ? rest[Math.min(index, rest.length - 1)] : null;
      // A child of the list that is not a row of ours has no box; the add button takes the focus then.
      const target =
        (next && firstPromptBox(next)) || document.getElementById(spec.ids.add);
      if (target && typeof target.focus === "function") target.focus();
      return;
    }
    const to = action === "up" ? index - 1 : index + 1;
    if (to < 0 || to >= rows.length) return;
    list.insertBefore(row, action === "up" ? rows[to] : rows[to].nextSibling);
    syncPromptList(kind);
    savePromptList(kind);
    const button = parts && parts.buttons[action];
    if (button && typeof button.focus === "function") button.focus();
  }

  function _queueFeedbackConfigSaveFromUi(updates) {
    feedbackConfigEditEpoch += 1;
    if (feedbackConfigDebounceTimer) clearTimeout(feedbackConfigDebounceTimer);
    pendingDebouncedFeedbackConfigUpdates = Object.assign(
      pendingDebouncedFeedbackConfigUpdates || {},
      updates || {},
    );
    feedbackConfigDebounceTimer = setTimeout(() => {
      const merged = pendingDebouncedFeedbackConfigUpdates;
      pendingDebouncedFeedbackConfigUpdates = null;
      feedbackConfigDebounceTimer = null;
      saveFeedbackConfig(merged);
    }, FEEDBACK_CONFIG_SAVE_DEBOUNCE_MS);
  }

  function _flushPendingFeedbackConfigSaveFromUi() {
    if (feedbackConfigDebounceTimer) {
      clearTimeout(feedbackConfigDebounceTimer);
      feedbackConfigDebounceTimer = null;
    }
    if (!pendingDebouncedFeedbackConfigUpdates) return false;
    const merged = pendingDebouncedFeedbackConfigUpdates;
    pendingDebouncedFeedbackConfigUpdates = null;
    saveFeedbackConfig(merged);
    return true;
  }

  function initUiOnce() {
    if (uiInitialized) return;
    uiInitialized = true;

    try {
      const settingsOverlay = document.getElementById("settingsOverlay");
      const settingsPanel = document.getElementById("settingsPanel");
      const settingsClose = document.getElementById("settingsClose");
      const settingsTestNotifyBtn = document.getElementById(
        "settingsTestNotifyBtn",
      );
      const settingsTestBarkBtn = document.getElementById(
        "settingsTestBarkBtn",
      );

      if (settingsClose)
        settingsClose.addEventListener("click", closeSettingsOverlay);
      if (settingsTestNotifyBtn)
        settingsTestNotifyBtn.addEventListener("click", testNotification);
      if (settingsTestBarkBtn)
        settingsTestBarkBtn.addEventListener("click", testBark);
      const barkKeyToggleBtn = document.getElementById(
        "settingsBarkDeviceKeyToggleBtn",
      );
      if (barkKeyToggleBtn)
        barkKeyToggleBtn.addEventListener("click", () => {
          const barkKeyInput = document.getElementById("notifyBarkDeviceKey");
          setBarkDeviceKeyRevealed(
            !!barkKeyInput && barkKeyInput.type === "password",
          );
        });

      try {
        initBarkBaseUrlStatus();
      } catch (_e) {

      }

      const settingsFooterLinks = document.querySelectorAll(
        '.settings-footer-link[target="_blank"]',
      );
      settingsFooterLinks.forEach((linkEl) => {
        linkEl.addEventListener("click", (e) => {
          try {
            const href = linkEl.getAttribute("href") || "";
            if (!/^https?:\/\//i.test(href)) return;
            e.preventDefault();
            e.stopPropagation();
            postMessage({ type: "openExternal", url: href });
          } catch (_e) {

          }
        });
      });

      const fbCountdown = document.getElementById("feedbackCountdown");
      const fbPrompt = document.getElementById("feedbackResubmitPrompt");
      const fbSuffix = document.getElementById("feedbackPromptSuffix");
      if (fbCountdown) {
        fbCountdown.addEventListener("change", () => {
          const v = normalizeFeedbackCountdown(fbCountdown.value);
          if (v === null) {
            fbCountdown.value = String(lastFeedbackCountdown);
            setSettingsHint(t("settings.hint.countdownInvalid"), true);
            return;
          }
          // show what the server will keep, not what was typed
          if (fbCountdown.value !== String(v)) fbCountdown.value = String(v);
          lastFeedbackCountdown = v;
          _queueFeedbackConfigSaveFromUi({ frontend_countdown: v });
        });
      }
      if (fbPrompt) {
        fbPrompt.addEventListener("input", () =>
          _queueFeedbackConfigSaveFromUi({ resubmit_prompt: fbPrompt.value }),
        );
      }
      if (fbSuffix) {
        fbSuffix.addEventListener("input", () =>
          _queueFeedbackConfigSaveFromUi({ prompt_suffix: fbSuffix.value }),
        );
      }
      initPromptSwitching();

      const openConfigBtn = document.getElementById("settingsOpenConfigBtn");
      if (openConfigBtn) {
        openConfigBtn.addEventListener("click", (e) => {
          try {
            e.preventDefault();
            e.stopPropagation();
            const pathInput = document.getElementById("settingsConfigPath");
            const configPath =
              pathInput && pathInput.value ? String(pathInput.value).trim() : "";
            if (!configPath) return;
            postMessage({ type: "openConfigFile", path: configPath });
          } catch (_e) {

          }
        });
      }

      if (settingsOverlay) {
        settingsOverlay.addEventListener("click", (e) => {
          if (e.target === settingsOverlay) {
            closeSettingsOverlay();
          }
        });
      }
      if (settingsPanel) {
        settingsPanel.addEventListener("click", (e) => e.stopPropagation());

        const maybeMarkDirty = (e) => {
          const t = e && e.target;
          const id = t && t.id ? String(t.id) : "";
          if (!id || !id.startsWith("notify")) return;
          if (id === "notifyBarkEnabled") syncBarkFieldsVisibility();
          if (id === "notifyEnabled") syncChannelsMuted();
          if (id === "notifyBarkLevel") syncBarkVolumeVisibility();
          if (id === "notifyBarkAction") syncBarkLinkFieldsVisibility();
          markSettingsDirty();
        };
        settingsPanel.addEventListener("input", maybeMarkDirty);
        // A choice made or a box left: the options are put right first (a number cut to its range, a refused
        // text put back), then the change is saved, so the save never sees the half-way value.
        settingsPanel.addEventListener("change", (e) => {
          handleBarkOptionChange(e && e.target);
          maybeMarkDirty(e);
        });
      }
      if (typeof document.addEventListener === "function") {
        document.addEventListener("keydown", onSettingsKeydown);
      }
    } catch (e) {

    }
  }

  async function loadFeedbackConfig() {
    if (!SERVER_URL) return;
    const loadEpoch = feedbackConfigEditEpoch;
    const promptEpoch = promptEditEpoch;
    try {
      const resp = await fetch(SERVER_URL + "/api/get-feedback-prompts", {
        cache: "no-store",
      });
      if (!resp.ok) return;
      const data = await resp.json();
      if (data && data.status === "success") {
        const el = (id, v) => {
          const e = document.getElementById(id);
          if (e) e.value = v == null ? "" : String(v);
        };
        if (data.config) {
          const c = data.config;
          if (loadEpoch === feedbackConfigEditEpoch) {
            el("feedbackCountdown", c.frontend_countdown ?? 240);
            const held = normalizeFeedbackCountdown(c.frontend_countdown ?? 240);
            if (held !== null) lastFeedbackCountdown = held;
            el("feedbackResubmitPrompt", c.resubmit_prompt ?? "");
            el("feedbackPromptSuffix", c.prompt_suffix ?? "");
          }
          if (promptEpoch === promptEditEpoch) renderPromptSwitching(c);
        }
        if (data.meta && data.meta.config_file) {
          el("settingsConfigPath", data.meta.config_file);
        }
      }
    } catch (e) {

    }
  }

  function saveFeedbackConfig(updates) {
    if (!SERVER_URL) return;
    pendingFeedbackConfigUpdates = Object.assign(
      pendingFeedbackConfigUpdates || {},
      updates || {},
    );
    if (!feedbackConfigSavePromise) {
      feedbackConfigSavePromise = drainFeedbackConfigSaveQueue();
    }
    return feedbackConfigSavePromise;
  }

  async function drainFeedbackConfigSaveQueue() {
    let finalResult = null;
    try {
      while (pendingFeedbackConfigUpdates) {
        const updates = pendingFeedbackConfigUpdates;
        pendingFeedbackConfigUpdates = null;
        finalResult = await postFeedbackConfigUpdates(updates);
        if (!finalResult.ok && !pendingFeedbackConfigUpdates) {
          showFeedbackConfigSaveResult(finalResult);
          return;
        }
      }
      if (finalResult) {
        showFeedbackConfigSaveResult(finalResult);
      }
    } finally {
      feedbackConfigSavePromise = null;
    }
  }

  async function postFeedbackConfigUpdates(updates) {
    try {
      const resp = await fetch(SERVER_URL + "/api/update-feedback-config", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(updates),
      });
      const data = await resp.json().catch(() => ({}));
      if (resp.ok && data.status === "success") {
        // ``persisted: false`` is only ever sent as false.
        return { ok: true, persisted: data.persisted !== false };
      }
      return {
        ok: false,
        message:
          t("settings.feedback.saveFailed") +
          " (" +
          (data.message || "HTTP " + resp.status) +
          ")",
      };
    } catch (e) {
      return {
        ok: false,
        message:
          t("settings.feedback.saveFailed") +
          (e && e.message ? " (" + e.message + ")" : ""),
      };
    }
  }

  function showFeedbackConfigSaveResult(result) {
    if (result && result.ok && result.persisted === false) {
      // Taken by the server, not written to its config file: not "saved".
      setSettingsHint(t("settings.hint.notPersisted"), true);
    } else if (result && result.ok) {
      setSettingsHint(t("settings.feedback.saved"), false, 1200);
    } else {
      setSettingsHint(
        (result && result.message) || t("settings.feedback.saveFailed"),
        true,
      );
    }
  }

  function dispose() {
    try {
      _flushPendingFeedbackConfigSaveFromUi();
    } catch (e) {

    }
    try {
      stopSettingsAutoRefresh();
    } catch (e) {

    }
    try {
      if (settingsHintClearTimer) {
        clearTimeout(settingsHintClearTimer);
        settingsHintClearTimer = null;
      }
    } catch (e) {

    }
  }

  const api = {
    openSettings,
    closeSettingsOverlay,
    refreshNotificationSettingsFromServer,
    dispose,
  };

  try {
    globalThis.AIIAWebviewSettingsUi = api;
  } catch (e) {
    try {
      window.AIIAWebviewSettingsUi = api;
    } catch (_) {

    }
  }
})();
