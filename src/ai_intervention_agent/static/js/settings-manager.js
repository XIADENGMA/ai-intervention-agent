function _tl(key, fallback) {
  try {
    if (window.AIIA_I18N && typeof window.AIIA_I18N.t === "function") {
      const value = window.AIIA_I18N.t(key);
      if (value && value !== key) return value;
    }
  } catch (_e) {

  }
  return fallback;
}

function _suppressConfigChangedEchoIfAvailable(ms) {
  try {
    if (
      typeof window !== "undefined" &&
      typeof window.suppressLocalConfigChangedEcho === "function"
    ) {
      window.suppressLocalConfigChangedEcho(typeof ms === "number" ? ms : 5000);
    }
  } catch (_e) {

  }
}

// The options of a Bark push (alert level, sound, group, history ...). Every value is read
// by one of these functions, whether it comes from a box, from the server or from the copy kept in
// the browser, and the rules are those of bark_options.py: a box shows what the server keeps, and
// what the server would refuse never leaves the page (a refused value is a 400 for the whole save,
// so one wrong box would stop every other setting from being saved).  A reader returns ``undefined``
// for a value the server would refuse and the value the server keeps for any other.
const BARK_LEVELS = ["default", "active", "timeSensitive", "passive", "critical"];
const BARK_ARCHIVE_MODES = ["default", "always", "never"];
const BARK_VOLUME_MIN = 0;
const BARK_VOLUME_MAX = 10;
const BARK_VOLUME_DEFAULT = 5;
const BARK_TTL_MAX = 31536000;
const BARK_LINE_MAX = 100;
const BARK_IMAGE_MAX = 2048;
const BARK_SOUND_PATTERN = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
const BARK_NUMBER_PATTERN = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i;
const BARK_TRUE_WORDS = ["1", "true", "yes", "y", "on"];
const BARK_FALSE_WORDS = ["0", "false", "no", "n", "off"];

// The white space that Python's split() and strip() know, which bark_options.py uses.  JavaScript's
// own \s has U+FEFF besides and lacks U+001C to U+001F and U+0085, so a line pasted with one of them
// would be cut in a different place on the page and on the server.
const BARK_SPACE =
  "\\t-\\r\\x1c-\\x20\\x85\\xa0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000";
const BARK_SPACE_RUN = new RegExp(`[${BARK_SPACE}]+`, "u");
const BARK_SPACE_EDGES = new RegExp(`^[${BARK_SPACE}]+|[${BARK_SPACE}]+$`, "gu");
const BARK_SPACE_END = new RegExp(`[${BARK_SPACE}]+$`, "u");
const BARK_IMAGE_PATTERN = new RegExp(`^https?://[^${BARK_SPACE}]+$`, "iu");

function _barkText(value) {
  if (typeof value === "string") return value;
  if (typeof value === "number" && Number.isFinite(value)) return String(value);
  return "";
}

function _barkStrip(text) {
  return text.replace(BARK_SPACE_EDGES, "");
}

function _barkNumber(value) {
  const text = _barkStrip(_barkText(value));
  if (!BARK_NUMBER_PATTERN.test(text)) return null;
  const number = Number(text);
  return Number.isFinite(number) ? number : null;
}

function _barkChoice(choices) {
  return (value) => {
    const folded = _barkStrip(_barkText(value)).toLowerCase();
    if (folded === "") return choices[0];
    return choices.find((choice) => choice.toLowerCase() === folded);
  };
}

// ``true``, ``1``, ``yes``, ``y`` and ``on`` mean "always"; ``false``, ``0``, ``no``, ``n`` and
// ``off`` mean "never" (what a hand-written file may say).
function _barkArchive(value) {
  if (typeof value === "boolean") return value ? "always" : "never";
  const folded = _barkStrip(_barkText(value)).toLowerCase();
  if (folded === "") return BARK_ARCHIVE_MODES[0];
  if (BARK_ARCHIVE_MODES.includes(folded)) return folded;
  if (BARK_TRUE_WORDS.includes(folded)) return "always";
  if (BARK_FALSE_WORDS.includes(folded)) return "never";
  return undefined;
}

function _barkFlag(value) {
  if (typeof value === "boolean") return value;
  if (typeof value === "number") return value !== 0 && !Number.isNaN(value);
  return BARK_TRUE_WORDS.includes(_barkStrip(_barkText(value)).toLowerCase());
}

function _barkVolume(value) {
  const number = _barkNumber(value);
  if (number === null) return BARK_VOLUME_DEFAULT;
  return Math.max(BARK_VOLUME_MIN, Math.min(BARK_VOLUME_MAX, Math.trunc(number)));
}

function _barkTtl(value) {
  const number = _barkNumber(value);
  if (number === null || number <= 0) return 0;
  return Math.min(BARK_TTL_MAX, Math.trunc(number));
}

// One line: runs of white space become one space, control characters go, the length is cut.
function _barkLine(value) {
  const folded = _barkText(value).split(BARK_SPACE_RUN).filter(Boolean).join(" ");
  const clean = Array.from(folded)
    .filter((character) => !/\p{Cc}/u.test(character))
    .join("");
  return Array.from(clean)
    .slice(0, BARK_LINE_MAX)
    .join("")
    .replace(BARK_SPACE_END, "");
}

function _barkSound(value) {
  const text = _barkStrip(_barkText(value));
  if (text === "") return "";
  return BARK_SOUND_PATTERN.test(text) ? text : undefined;
}

function _barkImage(value) {
  const text = _barkStrip(_barkText(value));
  if (text === "") return "";
  const fits = Array.from(text).length <= BARK_IMAGE_MAX;
  return fits && BARK_IMAGE_PATTERN.test(text) ? text : undefined;
}

// ``key``: the name the page keeps the value under, and sends to /api/update-notification-config.
// ``server``: the name in the configuration file, in /api/get-notification-config and in
// /api/test-bark.  ``id``: the box.  ``flag``: the box is a check box.  ``sendOnTest``: whether the
// test push carries the value.  ``invalid``: the words for a value that was refused.
function _barkOption(key, server, id, read, extra = {}) {
  return { key, server, id, read, flag: false, sendOnTest: true, ...extra };
}

const BARK_OPTIONS = [
  _barkOption("barkLevel", "bark_level", "bark-level", _barkChoice(BARK_LEVELS)),
  _barkOption("barkVolume", "bark_volume", "bark-volume", _barkVolume),
  _barkOption("barkSound", "bark_sound", "bark-sound", _barkSound, {
    invalid: () => t("status.barkSoundInvalid"),
  }),
  _barkOption("barkCall", "bark_call", "bark-call", _barkFlag, { flag: true }),
  _barkOption("barkGroup", "bark_group", "bark-group", _barkLine),
  _barkOption("barkIsArchive", "bark_is_archive", "bark-is-archive", _barkArchive),
  _barkOption("barkTtl", "bark_ttl", "bark-ttl", _barkTtl),
  _barkOption("barkSubtitle", "bark_subtitle", "bark-subtitle", _barkLine),
  _barkOption("barkImage", "bark_image", "bark-image", _barkImage, {
    invalid: () => t("status.barkImageInvalid"),
  }),
  _barkOption("barkMarkdown", "bark_markdown", "bark-markdown", _barkFlag, {
    flag: true,
  }),
  // Not a parameter of the push: it decides whether the push of a task is taken back when the task
  // ends.  The test push belongs to no task, so it does not carry it.
  _barkOption("barkRetract", "bark_retract", "bark-retract", _barkFlag, {
    flag: true,
    sendOnTest: false,
  }),
];

const BARK_OPTION_BY_ID = new Map(
  BARK_OPTIONS.map((option) => [option.id, option]),
);

// The sentences of the loop that change with the rounds nobody answered and with the kind of
// task (prompt_switching.py).  As with the Bark options, one function reads each value, whether it
// comes from a box, from /api/get-feedback-prompts or from the copy kept in the page, and the rules are
// those of the Python readers: the page holds what the server keeps and sends nothing else.  The limits
// count characters as Python does (code points); a text that is not longer than the limit in UTF-16
// units cannot be longer in code points, so only a long text is walked.
const RESUBMIT_MODES = ["escalate", "rotate"];
const RESUBMIT_FOLLOWUPS_MAX = 20;
const SUFFIX_PRESETS_MAX = 20;
const PROMPT_TEXT_MAX = 100000;
const PRESET_PHASE_MAX = 32;
const PRESET_LABEL_MAX = 16;

function _promptCut(text, max) {
  return text.length <= max ? text : Array.from(text).slice(0, max).join("");
}

function _promptMode(value) {
  if (typeof value === "string") {
    const word = _barkStrip(value).toLowerCase();
    if (RESUBMIT_MODES.includes(word)) return word;
  }
  return RESUBMIT_MODES[0];
}

// Blank sentences go, the others stay as they are (a sentence may begin with a line break), 20 at most.
function _promptFollowups(value) {
  const items = typeof value === "string" ? [value] : value;
  if (!Array.isArray(items)) return [];
  const sentences = [];
  for (const item of items) {
    if (typeof item !== "string" || _barkStrip(item) === "") continue;
    sentences.push(_promptCut(item, PROMPT_TEXT_MAX));
    if (sentences.length >= RESUBMIT_FOLLOWUPS_MAX) break;
  }
  return sentences;
}

function _promptCondition(value, max) {
  return typeof value === "string" ? _promptCut(_barkStrip(value), max) : "";
}

function _isPlainObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

// A line with no phase, no tab name and no suffix is no line: it would only let an empty row of the
// editor swallow the default suffix.
function _promptPresets(value) {
  const items = _isPlainObject(value) ? [value] : value;
  if (!Array.isArray(items)) return [];
  const presets = [];
  for (const item of items) {
    if (!_isPlainObject(item)) continue;
    const preset = {
      phase: _promptCondition(item.phase, PRESET_PHASE_MAX),
      label: _promptCondition(item.label, PRESET_LABEL_MAX),
      suffix:
        typeof item.suffix === "string"
          ? _promptCut(item.suffix, PROMPT_TEXT_MAX)
          : "",
    };
    if (!preset.phase && !preset.label && !preset.suffix) continue;
    presets.push(preset);
    if (presets.length >= SUFFIX_PRESETS_MAX) break;
  }
  return presets;
}

// The two lists of the settings page.  ``key``: the name on the server.  ``read``: the reader above.
// ``max``: how many rows the server keeps.  ``first``: the number the first row has in its title (the
// resubmit prompt is round 1, so the first sentence is round 2).  ``ids``: the elements of the fold.
const PROMPT_LISTS = {
  followups: {
    key: "resubmit_followups",
    read: _promptFollowups,
    max: RESUBMIT_FOLLOWUPS_MAX,
    first: 2,
    ids: {
      list: "resubmit-followups-list",
      empty: "resubmit-followups-empty",
      add: "resubmit-followups-add",
      count: "resubmit-followups-count",
      badge: "resubmit-followups-badge",
    },
  },
  presets: {
    key: "prompt_suffix_presets",
    read: _promptPresets,
    max: SUFFIX_PRESETS_MAX,
    first: 1,
    ids: {
      list: "suffix-presets-list",
      empty: "suffix-presets-empty",
      add: "suffix-presets-add",
      count: "suffix-presets-count",
      badge: "suffix-presets-badge",
    },
  },
};

// What a built row holds (its boxes, its captions, its buttons), found again by the row.
const PROMPT_ROW_PARTS = new WeakMap();

const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
const PROMPT_ROW_ICONS = {
  up: [["polyline", { points: "18 15 12 9 6 15" }]],
  down: [["polyline", { points: "6 9 12 15 18 9" }]],
  remove: [
    ["line", { x1: "18", y1: "6", x2: "6", y2: "18" }],
    ["line", { x1: "6", y1: "6", x2: "18", y2: "18" }],
  ],
};

class SettingsManager {
  constructor() {
    this.storageKey = "ai-intervention-agent-settings";
    this.defaultSettings = {
      enabled: true,
      webEnabled: true,
      autoRequestPermission: true,
      soundEnabled: true,
      soundMute: false,
      soundVolume: 80,
      mobileOptimized: true,
      mobileVibrate: true,
      barkEnabled: false,
      barkUrl: "https://api.day.app/push",
      barkDeviceKey: "",
      barkIcon: "",
      barkAction: "none",
      barkUrlTemplate: "{base_url}/?task_id={task_id}",
      barkLevel: "default",
      barkVolume: BARK_VOLUME_DEFAULT,
      barkSound: "",
      barkCall: false,
      barkGroup: "",
      barkIsArchive: "default",
      barkTtl: 0,
      barkSubtitle: "",
      barkImage: "",
      barkMarkdown: false,
      barkRetract: false,
    };
    this.initialized = false;
    this._initPromise = null;
    this._eventListenersInitialized = false;
    this._settingsEscHandler = null;
    this._previouslyFocusedElement = null;
    this._backendSyncPromise = null;
    this._pendingBackendSyncSettings = null;
    this._settingsEditEpoch = 0;
    this._feedbackConfigSavePromise = null;
    this._pendingFeedbackConfigUpdates = null;
    this._feedbackConfigDebounceTimer = null;
    this._pendingDebouncedFeedbackConfigUpdates = null;
    this._feedbackConfigSaveEpoch = 0;
    this._feedbackConfigEditEpoch = 0;
    this._languageChangeEpoch = 0;
    this._languagePersistPromise = null;
    this._pendingLanguagePreference = null;
    this._renderBarkBaseUrlStatus = null;

  }

  // A blank Push URL or click-link template means the default, here and in the VS Code
  // panel alike. The page puts the default into the Push URL input when it loads the settings
  // (the placeholder shows the same address while the input is empty), and it sends the default
  // when it saves or tests with a blank one.
  // The server keeps what it is given: with no URL it sends nothing, with no template it adds no
  // link, so the page never hands it a blank one. Whitespace alone is blank: the server strips
  // a URL, and a URL that is only spaces would be no URL at all.
  _barkUrlOrDefault(value) {
    return (
      (typeof value === "string" ? value.trim() : "") ||
      this.defaultSettings.barkUrl
    );
  }

  _barkUrlTemplateOrDefault(value) {
    return (
      (typeof value === "string" ? value.trim() : "") ||
      this.defaultSettings.barkUrlTemplate
    );
  }

  // The Bark push options, read by the rules at the top of this file. ``name`` says
  // which spelling ``source`` uses: ``server`` (the configuration file, ``bark_level``) or ``key``
  // (the page, ``barkLevel``).  A value that is missing or cannot be used is the default.
  _barkOptionsFrom(source, name) {
    const options = {};
    for (const option of BARK_OPTIONS) {
      const value = option.read(source ? source[option[name]] : undefined);
      options[option.key] =
        value === undefined ? this.defaultSettings[option.key] : value;
    }
    return options;
  }

  // What the test push carries: the boxes as they stand, under the names of /api/test-bark.
  _barkOptionsForTest() {
    const kept = this._barkOptionsFrom(this.settings, "key");
    const body = {};
    for (const option of BARK_OPTIONS) {
      if (option.sendOnTest) {
        body[option.server] = kept[option.key];
      }
    }
    return body;
  }

  _showBarkOption(option) {
    const kept = this.settings ? this.settings[option.key] : undefined;
    if (option.flag) {
      this._setElementPropertyById(option.id, "checked", Boolean(kept));
    } else {
      this._setElementPropertyById(option.id, "value", String(kept ?? ""));
    }
  }

  // The volume applies to the Critical level only, so its box is shown only then.
  _syncBarkVolumeVisibility(level) {
    const item = document.getElementById("bark-volume-item");
    if (item) {
      item.hidden = level !== "critical";
    }
  }

  // A box was changed.  The box shows what the server will keep (a number cut to its range, a line
  // with its spaces folded); a value that the server would refuse goes back to what was kept, and
  // for the two boxes with a strict format the person is told what the format is.
  _handleBarkOptionChange(option, input) {
    const value = option.read(option.flag ? input.checked : input.value);
    if (value === undefined) {
      this._showBarkOption(option);
      if (typeof option.invalid === "function") {
        showStatus(option.invalid(), "warning");
      }
      return;
    }
    if (!option.flag && input.value !== String(value)) {
      input.value = String(value);
    }
    this.updateSetting(option.key, value);
    if (option.key === "barkLevel") {
      this._syncBarkVolumeVisibility(value);
    }
  }

  _setElementPropertyById(id, propertyName, value) {
    const element = document.getElementById(id);
    if (element) {
      element[propertyName] = value;
    }
    return element;
  }

  _setFirstMatchText(selector, value) {
    const element = document.querySelector(selector);
    if (element) {
      element.textContent = value;
    }
    return element;
  }

  // The link to open and the check that a phone can reach this page matter only when a tap opens a link.
  _syncBarkLinkFieldsVisibility(action) {
    const fields = document.getElementById("bark-link-fields");
    if (fields) fields.hidden = action !== "url";
  }

  _syncBarkFieldsVisibility(enabled) {
    const fields = document.getElementById("bark-settings-fields");
    if (!fields) return;
    fields.hidden = !enabled;
    if (!enabled) {
      this._setBarkDeviceKeyRevealed(false);
    }
  }

  _setBarkDeviceKeyRevealed(revealed) {
    const input = document.getElementById("bark-device-key");
    const toggle = document.getElementById("bark-device-key-toggle");
    if (input) {
      input.type = revealed ? "text" : "password";
    }
    if (!toggle) return;
    const key = revealed
      ? "settings.barkDeviceKeyHide"
      : "settings.barkDeviceKeyShow";
    const label = revealed
      ? _tl("settings.barkDeviceKeyHide", "Hide Device Key")
      : _tl("settings.barkDeviceKeyShow", "Show Device Key");
    toggle.setAttribute("data-state", revealed ? "shown" : "hidden");
    toggle.setAttribute("data-i18n-title", key);
    toggle.setAttribute("data-i18n-aria-label", key);
    toggle.setAttribute("title", label);
    toggle.setAttribute("aria-label", label);
  }

  init() {
    if (this.initialized) {
      return Promise.resolve();
    }
    if (this._initPromise) {
      return this._initPromise;
    }

    this._initPromise = (async () => {
      try {
        this.settings = await this.loadSettings();
        this.feedbackConfig = await this.loadFeedbackConfig();
        this.initEventListeners();
        this.initOpenConfigFileButton();
        this.initBarkBaseUrlStatus();
        this.initialized = true;
        console.debug("SettingsManager initialized");
      } finally {

        this._initPromise = null;
      }
    })();

    return this._initPromise;
  }

  async loadSettings() {
    try {

      const response = await fetch("/api/get-notification-config");
      if (response.ok) {
        const result = await response.json();
        if (result.status === "success") {

          const serverConfig = result.config;
          const settings = {
            enabled: serverConfig.enabled ?? this.defaultSettings.enabled,
            webEnabled:
              serverConfig.web_enabled ?? this.defaultSettings.webEnabled,
            autoRequestPermission:
              serverConfig.auto_request_permission ??
              this.defaultSettings.autoRequestPermission,
            soundEnabled:
              serverConfig.sound_enabled ?? this.defaultSettings.soundEnabled,
            soundMute:
              serverConfig.sound_mute ?? this.defaultSettings.soundMute,
            soundVolume:
              serverConfig.sound_volume ?? this.defaultSettings.soundVolume,
            mobileOptimized:
              serverConfig.mobile_optimized ??
              this.defaultSettings.mobileOptimized,
            mobileVibrate:
              serverConfig.mobile_vibrate ?? this.defaultSettings.mobileVibrate,
            barkEnabled:
              serverConfig.bark_enabled ?? this.defaultSettings.barkEnabled,
            barkUrl: this._barkUrlOrDefault(serverConfig.bark_url),
            barkDeviceKey:
              serverConfig.bark_device_key ??
              this.defaultSettings.barkDeviceKey,
            barkIcon: serverConfig.bark_icon ?? this.defaultSettings.barkIcon,
            barkAction:
              serverConfig.bark_action ?? this.defaultSettings.barkAction,
            barkUrlTemplate: this._barkUrlTemplateOrDefault(
              serverConfig.bark_url_template,
            ),
            ...this._barkOptionsFrom(serverConfig, "server"),
          };
          console.debug("Loaded settings from server");
          return settings;
        }
      }
    } catch (error) {
      console.warn(
        "Load settings from server failed; falling back to localStorage:",
        error,
      );
    }

    try {
      const stored = localStorage.getItem(this.storageKey);
      if (stored) {
        const parsed = JSON.parse(stored);
        const merged = { ...this.defaultSettings, ...parsed };
        merged.barkUrl = this._barkUrlOrDefault(merged.barkUrl);
        merged.barkUrlTemplate = this._barkUrlTemplateOrDefault(
          merged.barkUrlTemplate,
        );
        Object.assign(merged, this._barkOptionsFrom(merged, "key"));
        return merged;
      }
    } catch (error) {
      console.warn("Load settings failed; using defaults:", error);
    }
    return { ...this.defaultSettings };
  }

  saveSettings() {
    try {
      localStorage.setItem(this.storageKey, JSON.stringify(this.settings));
      console.debug("Settings saved");
    } catch (error) {
      console.error("Save settings failed:", error);
    }
  }

  updateSetting(key, value) {
    this._settingsEditEpoch += 1;
    this.settings[key] = value;
    this.saveSettings();
    this.applySettings();
    console.debug(`Setting updated: ${key} = ${value}`);
  }

  applySettings(options = {}) {
    const { syncBackend = true } = options;

    if (notificationManager) {
      notificationManager.updateConfig({
        enabled: this.settings.enabled,
        webEnabled: this.settings.webEnabled,
        autoRequestPermission: this.settings.autoRequestPermission,
        soundEnabled: this.settings.soundEnabled,
        soundMute: this.settings.soundMute,
        soundVolume: this.settings.soundVolume / 100,
        mobileOptimized: this.settings.mobileOptimized,
        mobileVibrate: this.settings.mobileVibrate,
        barkEnabled: this.settings.barkEnabled,
        barkUrl: this.settings.barkUrl,
        barkDeviceKey: this.settings.barkDeviceKey,
        barkIcon: this.settings.barkIcon,
        barkAction: this.settings.barkAction,
        barkUrlTemplate: this.settings.barkUrlTemplate,
      });
    }

    if (syncBackend) {
      this.syncConfigToBackend();
    }
  }

  syncConfigToBackend() {
    this._pendingBackendSyncSettings = {
      ...(this.settings || this.defaultSettings),
    };
    if (!this._backendSyncPromise) {
      this._backendSyncPromise = this._drainBackendConfigSyncQueue();
    }
    return this._backendSyncPromise;
  }

  async _drainBackendConfigSyncQueue() {
    let last = { ok: true, persisted: true };
    try {
      while (this._pendingBackendSyncSettings) {
        const settingsSnapshot = this._pendingBackendSyncSettings;
        this._pendingBackendSyncSettings = null;
        last = await this._postNotificationConfigToBackend(settingsSnapshot);
      }
    } finally {

      this._backendSyncPromise = null;
    }
    if (!last.ok) {
      showStatus(t("settings.notificationConfigSaveFailed"), "error");
    } else if (!last.persisted) {
      // The server took the change but could not write it (the config file cannot be
      // parsed): it holds until the server restarts, and the person should know.
      showStatus(t("settings.configNotPersisted"), "error");
    }
  }

  async _postNotificationConfigToBackend(settingsSnapshot) {
    try {
      _suppressConfigChangedEchoIfAvailable();
      const response = await fetch("/api/update-notification-config", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
        },
        body: JSON.stringify({
          ...settingsSnapshot,
          barkUrl: this._barkUrlOrDefault(settingsSnapshot.barkUrl),
          barkUrlTemplate: this._barkUrlTemplateOrDefault(
            settingsSnapshot.barkUrlTemplate,
          ),
          ...this._barkOptionsFrom(settingsSnapshot, "key"),
        }),
      });

      const result = await response.json();
      if (response.ok && result.status === "success") {
        console.debug("Notification config synced to server");
        // ``persisted: false`` is only ever sent as false.
        return { ok: true, persisted: result.persisted !== false };
      }
      console.warn(
        "Sync notification config to server failed:",
        result.message,
      );
    } catch (error) {
      console.error("Sync notification config to server failed:", error);
    }
    return { ok: false, persisted: false };
  }

  resetSettings() {
    var confirmMsg = _tl(
      "settings.resetConfirm",
      "Reset the notification settings to their defaults? Bark is switched off, but its Device Key and server address are kept. Reply settings stay as they are. This browser's custom sound is removed. The settings live on the server, so other browsers and the VS Code panel get the change too.",
    );
    if (
      typeof window !== "undefined" &&
      typeof window.confirm === "function" &&
      !window.confirm(confirmMsg)
    ) {
      console.debug(
        _tl("settings.resetCancelled", "Notification reset cancelled"),
      );
      return;
    }
    // The Bark Device Key comes from the phone and the push URL may be a server of one's
    // own; a reset keeps both (Bark itself goes back to off).
    const kept = this.settings || {};
    this.settings = {
      ...this.defaultSettings,
      barkUrl: kept.barkUrl ?? this.defaultSettings.barkUrl,
      barkDeviceKey: kept.barkDeviceKey ?? this.defaultSettings.barkDeviceKey,
    };
    this.saveSettings();
    this.updateUI();
    this.applySettings();

    try {
      notificationManager.clearCustomSound();
      this._wireCustomSoundControls();
    } catch (_e) {

    }
    console.debug("Settings reset to defaults");
  }

  updateUI() {

    this._setElementPropertyById(
      "notification-enabled",
      "checked",
      this.settings.enabled,
    );
    this._setElementPropertyById(
      "web-notification-enabled",
      "checked",
      this.settings.webEnabled,
    );
    this._setElementPropertyById(
      "auto-request-permission",
      "checked",
      this.settings.autoRequestPermission,
    );
    this._setElementPropertyById(
      "sound-notification-enabled",
      "checked",
      this.settings.soundEnabled,
    );
    this._setElementPropertyById(
      "sound-mute",
      "checked",
      this.settings.soundMute,
    );
    this._setElementPropertyById(
      "sound-volume",
      "value",
      this.settings.soundVolume,
    );
    this._setFirstMatchText(".volume-value", `${this.settings.soundVolume}%`);
    this._setElementPropertyById(
      "mobile-vibrate",
      "checked",
      this.settings.mobileVibrate,
    );

    const langSelect = document.getElementById("language-select");
    if (langSelect) {
      // The box shows the saved preference, ``auto`` included. ``AIIA_CONFIG_LANG`` is what the
      // template wrote at load; ``_handleLanguageSelectChange`` keeps it current so a reopened panel
      // shows the switch. A saved value the box does not offer (hand-edited config) falls back to the
      // language the page shows, or ``auto`` when that is not offered.
      const saved = window.AIIA_CONFIG_LANG || "auto";
      const offered = langSelect.options
        ? Array.from(langSelect.options, (option) => option.value)
        : [];
      if (offered.length === 0 || offered.includes(saved)) {
        langSelect.value = saved;
      } else {
        const currentLang = window.AIIA_I18N
          ? window.AIIA_I18N.getLang()
          : "auto";
        langSelect.value = offered.includes(currentLang) ? currentLang : "auto";
      }
    }

    this._setElementPropertyById(
      "bark-notification-enabled",
      "checked",
      this.settings.barkEnabled,
    );
    this._setElementPropertyById("bark-url", "value", this.settings.barkUrl);
    this._setElementPropertyById(
      "bark-device-key",
      "value",
      this.settings.barkDeviceKey,
    );
    this._setElementPropertyById("bark-icon", "value", this.settings.barkIcon);
    this._setElementPropertyById(
      "bark-action",
      "value",
      this.settings.barkAction,
    );
    this._syncBarkLinkFieldsVisibility(this.settings.barkAction);
    const barkUrlTplEl = document.getElementById("bark-url-template");
    if (barkUrlTplEl) {
      barkUrlTplEl.value = this.settings.barkUrlTemplate || "";
    }
    for (const option of BARK_OPTIONS) {
      this._showBarkOption(option);
    }
    this._syncBarkVolumeVisibility(this.settings.barkLevel);
    this._syncBarkFieldsVisibility(Boolean(this.settings.barkEnabled));
  }

  getStatusIcon(type) {
    const icons = {

      success: `<svg class="status-icon status-icon-success" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="width: 16px; height: 16px; vertical-align: middle; margin-right: 4px; color: #4CAF50;"><polyline points="20 6 9 17 4 12"></polyline></svg>`,

      error: `<svg class="status-icon status-icon-error" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="width: 16px; height: 16px; vertical-align: middle; margin-right: 4px; color: #F44336;"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>`,

      warning: `<svg class="status-icon status-icon-warning" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="width: 16px; height: 16px; vertical-align: middle; margin-right: 4px; color: #FF9800;"><path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"></path><line x1="12" y1="9" x2="12" y2="13"></line><line x1="12" y1="17" x2="12.01" y2="17"></line></svg>`,

      paused: `<svg class="status-icon status-icon-paused" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="width: 16px; height: 16px; vertical-align: middle; margin-right: 4px; color: #9E9E9E;"><rect x="6" y="4" width="4" height="16"></rect><rect x="14" y="4" width="4" height="16"></rect></svg>`,
    };

    return icons[type] || icons.warning;
  }

  updateStatus() {

    const secureContext =
      typeof window !== "undefined" &&
      typeof window.isSecureContext === "boolean"
        ? window.isSecureContext
        : null;
    const origin =
      typeof window !== "undefined" &&
      window.location &&
      typeof window.location.origin === "string"
        ? window.location.origin
        : "";

    const browserSupportHtml = notificationManager.isSupported
      ? secureContext === false
        ? this.getStatusIcon("warning") + t("env.supportedLimited")
        : this.getStatusIcon("success") + t("env.supported")
      : this.getStatusIcon("error") + t("env.notSupported");

    let secureContextHtml;
    if (secureContext === true) {
      secureContextHtml =
        this.getStatusIcon("success") +
        (origin ? t("env.secureOrigin", { origin: origin }) : t("env.secure"));
    } else if (secureContext === false) {
      secureContextHtml =
        this.getStatusIcon("warning") +
        (origin
          ? t("env.insecureOrigin", { origin: origin })
          : t("env.insecure"));
    } else {
      secureContextHtml = this.getStatusIcon("warning") + t("env.unknown");
    }

    let permissionHtml;
    if (secureContext === false) {
      permissionHtml = this.getStatusIcon("warning") + t("env.permLimited");
    } else if (notificationManager.permission === "granted") {
      permissionHtml = this.getStatusIcon("success") + t("env.permGranted");
    } else if (notificationManager.permission === "denied") {
      permissionHtml = this.getStatusIcon("error") + t("env.permDenied");
    } else {
      permissionHtml =
        this.getStatusIcon("warning") + t("env.permNotRequested");
    }

    let audioStateHtml =
      this.getStatusIcon("error") + t("env.audioUnavailable");
    if (notificationManager.audioContext) {
      const state = notificationManager.audioContext.state;
      switch (state) {
        case "running":
          audioStateHtml =
            this.getStatusIcon("success") + t("env.audioRunning");
          break;
        case "suspended":
          audioStateHtml = this.getStatusIcon("paused") + t("env.audioPaused");
          break;
        case "closed":
          audioStateHtml = this.getStatusIcon("error") + t("env.audioClosed");
          break;
        default:
          audioStateHtml = this.getStatusIcon("warning") + state;
      }
    }

    this._setElementPropertyById(
      "browser-support-status",
      "innerHTML",
      browserSupportHtml,
    );
    this._setElementPropertyById(
      "notification-permission-status",
      "innerHTML",
      permissionHtml,
    );
    this._setElementPropertyById("audio-status", "innerHTML", audioStateHtml);
    const secureEl = document.getElementById(
      "notification-secure-context-status",
    );
    if (secureEl) {
      secureEl.innerHTML = secureContextHtml;
    }
  }

  initEventListeners() {
    if (this._eventListenersInitialized) {
      return;
    }
    this._eventListenersInitialized = true;

    const settingsBtn = document.getElementById("settings-btn");
    const settingsCloseBtn = document.getElementById("settings-close-btn");
    const testNotificationBtn = document.getElementById(
      "test-notification-btn",
    );
    const testBarkNotificationBtn = document.getElementById(
      "test-bark-notification-btn",
    );
    const resetSettingsBtn = document.getElementById("reset-settings-btn");

    if (settingsBtn) {
      settingsBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        this.showSettings();
      });
    }
    if (settingsCloseBtn) {
      settingsCloseBtn.addEventListener("click", () => this.hideSettings());
    }

    const settingsPanel = document.getElementById("settings-panel");
    if (settingsPanel && !settingsPanel.dataset.aiiaBackdropWired) {
      settingsPanel.addEventListener("click", (e) => {
        if (e.target === settingsPanel) {
          this.hideSettings();
        }
      });
      settingsPanel.dataset.aiiaBackdropWired = "1";
    }
    if (testNotificationBtn) {
      testNotificationBtn.addEventListener("click", () =>
        this.testNotification(),
      );
    }
    if (testBarkNotificationBtn) {
      testBarkNotificationBtn.addEventListener("click", () =>
        this.testBarkNotification(),
      );
    }
    const barkKeyToggleBtn = document.getElementById("bark-device-key-toggle");
    if (barkKeyToggleBtn) {
      barkKeyToggleBtn.addEventListener("click", () => {
        const barkKeyInput = document.getElementById("bark-device-key");
        this._setBarkDeviceKeyRevealed(
          Boolean(barkKeyInput) && barkKeyInput.type === "password",
        );
      });
    }
    if (resetSettingsBtn) {
      resetSettingsBtn.addEventListener("click", () => this.resetSettings());
    }

    const resetFeedbackBtn = document.getElementById(
      "reset-feedback-config-btn",
    );
    if (resetFeedbackBtn) {
      resetFeedbackBtn.addEventListener("click", () =>
        this.resetFeedbackConfig(),
      );
    }

    const openConfigBtn = document.getElementById("open-config-file-btn");
    if (openConfigBtn) {
      openConfigBtn.addEventListener("click", () => this.openConfigFileInIde());
    }

    const feedbackCountdown = document.getElementById("feedback-countdown");
    const feedbackPrompt = document.getElementById("feedback-resubmit-prompt");
    const feedbackSuffix = document.getElementById("feedback-prompt-suffix");

    if (feedbackCountdown) {
      feedbackCountdown.addEventListener("change", () => {
        const val = this._normalizeFeedbackCountdown(feedbackCountdown.value);
        if (val === null) {
          const kept = this.feedbackConfig && this.feedbackConfig.frontend_countdown;
          feedbackCountdown.value = String(kept ?? 240);
          return;
        }
        // The field shows what the server keeps, not what was typed.
        if (feedbackCountdown.value !== String(val)) {
          feedbackCountdown.value = String(val);
        }
        this._queueFeedbackConfigSaveFromUi({ frontend_countdown: val });
      });
    }
    if (feedbackPrompt) {
      feedbackPrompt.addEventListener("input", () => {
        this._queueFeedbackConfigSaveFromUi({
          resubmit_prompt: feedbackPrompt.value,
        });
      });
    }
    if (feedbackSuffix) {
      feedbackSuffix.addEventListener("input", () => {
        this._queueFeedbackConfigSaveFromUi({
          prompt_suffix: feedbackSuffix.value,
        });
      });
    }
    this._initPromptSwitching();

    const langSelect = document.getElementById("language-select");
    if (langSelect) {
      langSelect.addEventListener("change", () => {
        return this._handleLanguageSelectChange(langSelect.value);
      });
    }
    if (typeof window.addEventListener === "function") {
      window.addEventListener("aiia:langchange", () => {
        this._refreshLanguageDependentTexts();
      });
    }

    document.addEventListener("click", (e) => {
      if (e.target.id === "settings-panel") {
        this.hideSettings();
      }
    });

    // The number beside the slider follows it while it is dragged. ``change`` comes once, when
    // the slider is let go, so a number set there alone stood at the old value for the whole drag.
    // Storing and sending stay with ``change``: a drag fires ``input`` dozens of times a second.
    document.addEventListener("input", (e) => {
      if (e.target && e.target.id === "sound-volume") {
        this._setFirstMatchText(".volume-value", `${e.target.value}%`);
      }
    });

    document.addEventListener("change", (e) => {
      const settingMap = {
        "notification-enabled": "enabled",
        "web-notification-enabled": "webEnabled",
        "auto-request-permission": "autoRequestPermission",
        "sound-notification-enabled": "soundEnabled",
        "sound-mute": "soundMute",
        "mobile-vibrate": "mobileVibrate",
        "bark-notification-enabled": "barkEnabled",
      };

      if (settingMap[e.target.id]) {
        if (e.target.id === "bark-notification-enabled") {
          this._syncBarkFieldsVisibility(e.target.checked);
        }
        this.updateSetting(settingMap[e.target.id], e.target.checked);
      } else if (e.target.id === "sound-volume") {
        this.updateSetting("soundVolume", parseInt(e.target.value));
        this._setFirstMatchText(".volume-value", `${e.target.value}%`);
      } else if (e.target.id === "bark-url") {
        this.updateSetting("barkUrl", e.target.value);
      } else if (e.target.id === "bark-device-key") {
        this.updateSetting("barkDeviceKey", e.target.value);
      } else if (e.target.id === "bark-icon") {
        this.updateSetting("barkIcon", e.target.value);
      } else if (e.target.id === "bark-action") {
        this._syncBarkLinkFieldsVisibility(e.target.value);
        this.updateSetting("barkAction", e.target.value);
      } else if (e.target.id === "bark-url-template") {
        this.updateSetting("barkUrlTemplate", e.target.value);
      } else if (BARK_OPTION_BY_ID.has(e.target.id)) {
        this._handleBarkOptionChange(BARK_OPTION_BY_ID.get(e.target.id), e.target);
      }
    });

    window.addEventListener("notification-permission-changed", () => {
      this.updateStatus();
    });

    this._wireCustomSoundControls();

  }

  _wireCustomSoundControls() {
    const fileInput = document.getElementById("custom-sound-input");
    const testBtn = document.getElementById("custom-sound-test");
    const clearBtn = document.getElementById("custom-sound-clear");
    const statusEl = document.getElementById("custom-sound-status");
    if (!fileInput || !testBtn || !clearBtn || !statusEl) return;

    const t =
      typeof window !== "undefined" && window.AIIA_I18N && typeof window.AIIA_I18N.t === "function"
        ? window.AIIA_I18N.t
        : (k) => k;

    const refresh = () => {
      const meta = notificationManager.getCustomSoundMeta();
      if (meta) {
        const kb = Math.round((meta.size || 0) / 1024);

        statusEl.removeAttribute("data-i18n");
        statusEl.textContent = `${meta.name} (${kb} KB)`;
        statusEl.setAttribute("data-status", "uploaded");
        testBtn.disabled = false;
        clearBtn.disabled = false;
      } else {

        statusEl.setAttribute("data-i18n", "settings.customSound.notUploaded");
        statusEl.textContent = t("settings.customSound.notUploaded");
        statusEl.setAttribute("data-status", "empty");
        testBtn.disabled = true;
        clearBtn.disabled = true;
      }
    };

    const resetFileInput = (input) => {
      if (!input) return;
      try {
        input.value = "";
      } catch (_e) {

      }
    };

    if (!fileInput.dataset.aiiaWired) {
      fileInput.dataset.aiiaWired = "1";
      fileInput.addEventListener("change", async (e) => {
        const target = e && e.target ? e.target : fileInput;
        const file = target.files && target.files[0];
        if (!file) {
          resetFileInput(target);
          return;
        }
        try {
          const result = await notificationManager.saveCustomSoundFromFile(file);
          if (result.success) {
            refresh();

            try {
              await notificationManager.playSound("custom");
            } catch (_e) {

            }
          } else {
            const code = String(result.error || "unknown");
            let msgKey = "settings.customSound.errors.generic";
            if (code === "invalid_mime") msgKey = "settings.customSound.errors.invalidMime";
            else if (code === "too_large") msgKey = "settings.customSound.errors.tooLarge";
            else if (code === "read_failed") msgKey = "settings.customSound.errors.readFailed";
            else if (code === "storage_failed") msgKey = "settings.customSound.errors.storageFailed";
            else if (code === "decode_failed") msgKey = "settings.customSound.errors.decodeFailed";
            else if (code === "duration_too_long") msgKey = "settings.customSound.errors.durationTooLong";

            statusEl.setAttribute("data-i18n", msgKey);
            statusEl.textContent = t(msgKey);
            statusEl.setAttribute("data-status", "error");
          }
        } catch (_e) {
          statusEl.setAttribute(
            "data-i18n",
            "settings.customSound.errors.generic",
          );
          statusEl.textContent = t("settings.customSound.errors.generic");
          statusEl.setAttribute("data-status", "error");
        } finally {

          resetFileInput(target);
        }
      });

      testBtn.addEventListener("click", () => {
        notificationManager.playSound("custom").catch(() => {});
      });

      clearBtn.addEventListener("click", () => {
        notificationManager.clearCustomSound();
        refresh();
      });
    }

    refresh();
  }

  async initOpenConfigFileButton() {
    const btn = document.getElementById("open-config-file-btn");
    const status = document.getElementById("open-config-file-status");
    if (!btn) return;

    const setDisabledWithReason = (reason) => {
      btn.disabled = true;
      btn.setAttribute("aria-disabled", "true");
      btn.title = reason;
      if (status) {
        status.textContent = reason;
        status.classList.remove("is-error", "is-success");
      }
    };

    try {
      const resp = await fetch("/api/system/open-config-file/info", {
        method: "GET",
        credentials: "same-origin",
      });
      if (resp.status === 403) {
        const remoteFallback =
          "For safety, you can open the file in an editor only on the computer that runs the service.";
        setDisabledWithReason(
          _tl("settings.openConfigInIdeRemoteBlocked", remoteFallback),
        );
        return;
      }
      if (!resp.ok) {
        setDisabledWithReason(
          _tl(
            "settings.openConfigInIdeUnavailable",
            "No editor is available.",
          ),
        );
        return;
      }
      const data = await resp.json();
      if (!data || data.success === false) {
        setDisabledWithReason(
          _tl(
            "settings.openConfigInIdeUnavailable",
            "No editor is available.",
          ),
        );
        return;
      }

      const editor = data.editor;
      const hasEditor = !!data.editor_available;
      const hasFallback = !!data.system_fallback_available;

      if (!hasEditor && !hasFallback) {
        const noEditorFallback =
          "No supported editor found (Cursor, VS Code, Sublime and others). Install one and add its command line tool to PATH.";
        setDisabledWithReason(
          _tl("settings.openConfigInIdeNoEditor", noEditorFallback),
        );
        return;
      }

      btn.disabled = false;
      btn.removeAttribute("aria-disabled");
      const verb = hasEditor && editor ? editor : "system default";
      btn.title = _tl(
        "settings.openConfigInIdeReady",
        `Open with ${verb}`,
      ).replace("{editor}", verb);
      if (status) {
        status.classList.remove("is-error", "is-success");
        status.textContent = "";
      }
    } catch (e) {
      console.warn("open-config-file info fetch failed:", e);
      setDisabledWithReason(
        _tl(
          "settings.openConfigInIdeUnavailable",
          "No editor is available.",
        ),
      );
    }
  }

  async openConfigFileInIde() {
    const btn = document.getElementById("open-config-file-btn");
    const status = document.getElementById("open-config-file-status");
    const pathInput = document.getElementById("config-file-path");
    if (!btn) return;

    const originalDisabled = btn.disabled;
    btn.disabled = true;
    if (status) {
      status.classList.remove("is-error", "is-success");
      status.textContent = _tl(
        "settings.openConfigInIdeRequesting",
        "Opening…",
      );
    }

    try {
      const resp = await fetch("/api/system/open-config-file", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },

        body: JSON.stringify({}),
      });
      const data = await resp.json().catch(() => ({}));
      if (!resp.ok || data.success === false) {
        const errMsg =
          (data && data.error) ||
          _tl("settings.openConfigInIdeFailed", "Could not open the config file.");
        if (status) {
          status.classList.add("is-error");
          status.textContent = errMsg;
        }
        return;
      }

      if (pathInput && data.path) {
        pathInput.value = data.path;
        pathInput.removeAttribute("data-i18n-value");
      }
      if (status) {
        status.classList.add("is-success");
        const editor = data.editor || "system";
        const tpl = _tl(
          "settings.openConfigInIdeOpened",
          "Opened with {editor}.",
        );
        status.textContent = tpl.replace("{editor}", editor);
      }
    } catch (e) {
      console.error("Open config file failed:", e);
      if (status) {
        status.classList.add("is-error");
        status.textContent = _tl(
          "settings.openConfigInIdeFailed",
          "Could not open the config file.",
        );
      }
    } finally {

      const btnNow = document.getElementById("open-config-file-btn");
      if (btnNow) {
        btnNow.disabled = originalDisabled;
      }
    }
  }

  async initBarkBaseUrlStatus() {
    const item = document.getElementById("bark-base-url-status-item");
    const message = document.getElementById("bark-base-url-status-message");
    const suggestion = document.getElementById(
      "bark-base-url-status-suggestion",
    );
    const copyBtn = document.getElementById("bark-base-url-copy-btn");
    const recheckBtn = document.getElementById("bark-base-url-recheck-btn");

    if (!item || !message || !suggestion) return;

    const renderStatus = async () => {
      try {
        const resp = await fetch("/api/system/network-base-url-status", {
          method: "GET",
          credentials: "same-origin",
        });
        if (!resp.ok) {
          item.hidden = true;
          return;
        }
        const data = await resp.json();
        if (!data || data.success === false) {
          item.hidden = true;
          return;
        }

        const isLoopback = data.is_loopback === true;
        const effective = data.effective_base_url || "";
        const suggested = data.suggested_lan_base_url || "";
        const recommendation = data.recommendation || "ok";

        if (recommendation === "ok") {
          message.textContent = (
            _tl("settings.baseUrlStatusOk", "Your phone can open this page from the push ({url}).") || ""
          ).replace("{url}", effective);
          suggestion.textContent = "";
          item.hidden = false;
          item.classList.remove("is-warning");
          item.classList.add("is-ok");
          if (copyBtn) copyBtn.hidden = true;
          return;
        }

        item.hidden = false;
        item.classList.remove("is-ok");
        item.classList.add("is-warning");

        if (isLoopback && effective) {
          message.textContent = (
            _tl(
              "settings.baseUrlStatusLoopback",
              "The link in the push points to this computer ({url}). A phone would open itself, so the link fails.",
            ) || ""
          ).replace("{url}", effective);
        } else {
          message.textContent = _tl(
            "settings.baseUrlStatusUnreachable",
            "No address that your phone can reach was found. The push will have no link.",
          );
        }

        if (suggested) {
          suggestion.textContent = _tl(
            "settings.baseUrlSuggestLan",
            "Put the address below in web_ui.external_base_url, or set network_security.bind_interface to 0.0.0.0 or this computer's LAN IP.",
          );
          if (copyBtn) {
            copyBtn.hidden = false;
            copyBtn.dataset.lanUrl = suggested;
            copyBtn.title = suggested;
          }
        } else {
          suggestion.textContent = _tl(
            "settings.baseUrlSuggestNoLan",
            "No usable LAN address was found. You may be offline, or a VPN blocks the network. Set web_ui.external_base_url to an address your phone can reach, for example https://ai.example.com.",
          );
          if (copyBtn) {
            copyBtn.hidden = true;
            copyBtn.dataset.lanUrl = "";
          }
        }
      } catch (e) {
        console.warn("network-base-url-status fetch failed:", e);
        item.hidden = true;
      }
    };

    this._renderBarkBaseUrlStatus = renderStatus;

    if (recheckBtn) {
      recheckBtn.addEventListener("click", () => {
        renderStatus();
      });
    }
    if (copyBtn) {
      let feedbackTimer = null;
      copyBtn.addEventListener("click", async () => {
        const url = copyBtn.dataset.lanUrl || "";
        if (!url) return;
        let copied = false;
        try {
          copied = await window.DOMSecurity.writeTextToClipboard(url);
        } catch (e) {
          console.warn("Copy LAN url failed:", e);
        }
        const span = copyBtn.querySelector("span");
        if (!span) return;
        span.textContent = copied
          ? _tl("settings.baseUrlCopied", "Copied")
          : _tl("status.copyFailed", "Copy failed");
        clearTimeout(feedbackTimer);
        feedbackTimer = setTimeout(() => {
          feedbackTimer = null;
          span.textContent = _tl("settings.baseUrlCopyLan", "Copy LAN address");
        }, 1500);
      });
    }

    await renderStatus();
  }

  async showSettings() {

    if (!this.initialized) {
      try {
        await this.init();
      } catch (e) {
        console.warn(
          "SettingsManager init failed while opening settings panel:",
          e,
        );
      }
    }

    const panel = document.getElementById("settings-panel");
    if (panel) {
      const wasAlreadyOpen = this._settingsEscHandler !== null;

      if (!wasAlreadyOpen) {
        this._previouslyFocusedElement = document.activeElement;
      }

      const container = document.querySelector(".container");
      if (container) {
        container.style.overflow = "visible";
        this._setContainerSiblingsInert(panel, true);
      }

      panel.classList.remove("hidden");
      panel.style.display = "flex";

      this._attachSettingsKeydownHandler(panel);

      const firstFocusable = panel.querySelector(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      );
      if (!wasAlreadyOpen && firstFocusable) {
        setTimeout(() => {
          this._focusSettingsPanelControl(firstFocusable, panel);
        }, 50);
      }
    }

    let shouldUpdateSettingsUI = true;
    try {
      shouldUpdateSettingsUI = await this._refreshSettingsForOpen();
    } catch (e) {
      console.warn("Refresh settings on open failed; keeping current:", e);
    }
    let shouldUpdateFeedbackUI = true;
    try {
      shouldUpdateFeedbackUI = await this._refreshFeedbackConfigForOpen();
    } catch (e) {
      console.warn("Refresh feedback config on open failed:", e);
    }

    if (shouldUpdateSettingsUI) {
      this.updateUI();
    }
    if (shouldUpdateFeedbackUI) {
      this.updateFeedbackUI();
    }
    this.updateStatus();
  }

  _setContainerSiblingsInert(openModalEl, value) {
    const container = document.querySelector(".container");
    if (!container) return;
    if (!openModalEl || !container.contains(openModalEl)) {
      for (const child of container.children) {
        if (child === openModalEl) continue;
        this._safelySetInert(child, value);
      }
      return;
    }
    let pathNode = openModalEl;
    while (pathNode !== container) {
      const parent = pathNode.parentElement;
      for (const sibling of parent.children) {
        if (sibling === pathNode) continue;
        this._safelySetInert(sibling, value);
      }
      pathNode = parent;
    }
  }

  _safelySetInert(el, value) {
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

  _attachSettingsKeydownHandler(panel) {
    if (this._settingsEscHandler) return;
    this._settingsEscHandler = (e) => {
      // While an input method composes a word (a Chinese prompt typed into the boxes
      // below), Escape cancels the composition and Tab moves among its candidates; neither is
      // meant for the panel. Safari reports the key code 229 right after compositionend.
      if (e.isComposing || e.keyCode === 229) return;
      if (e.key === "Escape") {
        this.hideSettings();
        return;
      }
      window.DOMSecurity.trapTabFocus(panel, e);
    };
    document.addEventListener("keydown", this._settingsEscHandler);
  }

  _focusSettingsPanelControl(element, panel) {
    if (!element || typeof element.focus !== "function") return false;

    try {
      if (panel) {
        if (
          typeof document.contains === "function" &&
          !document.contains(panel)
        ) {
          return false;
        }
        if (typeof panel.contains === "function" && !panel.contains(element)) {
          return false;
        }
        if (
          panel.classList &&
          typeof panel.classList.contains === "function" &&
          panel.classList.contains("hidden")
        ) {
          return false;
        }
        if (
          typeof panel.getAttribute === "function" &&
          panel.getAttribute("aria-hidden") === "true"
        ) {
          return false;
        }
        if (panel.style && panel.style.display === "none") {
          return false;
        }
      }
      if (
        typeof document.contains === "function" &&
        !document.contains(element)
      ) {
        return false;
      }
    } catch (_e) {
      return false;
    }

    return this._focusElementWithoutScroll(element);
  }

  _focusElementWithoutScroll(element) {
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

  async _refreshSettingsForOpen() {
    const editEpoch = this._settingsEditEpoch;
    const nextSettings = await this.loadSettings();
    if (editEpoch !== this._settingsEditEpoch) {
      return false;
    }
    this.settings = nextSettings;
    return true;
  }

  hideSettings() {
    const panel = document.getElementById("settings-panel");
    if (panel) {
      const container = document.querySelector(".container");
      if (container) {
        container.style.overflow = "";
        this._setContainerSiblingsInert(panel, false);
      }

      panel.classList.add("hidden");
      panel.style.display = "none";
    }

    if (this._settingsEscHandler) {
      document.removeEventListener("keydown", this._settingsEscHandler);
      this._settingsEscHandler = null;
    }

    this._setBarkDeviceKeyRevealed(false);

    const prev = this._previouslyFocusedElement;
    this._previouslyFocusedElement = null;
    if (prev && document.contains(prev) && this._focusElementWithoutScroll(prev)) {
      return;
    }
    const settingsBtn = document.getElementById("settings-btn");
    this._focusElementWithoutScroll(settingsBtn);
  }

  async testNotification() {
    try {
      const results = await notificationManager.sendNotification(
        t("notify.testTitle"),
        t("notify.testBody"),
        {
          tag: "settings-test",
          requireInteraction: false,
        },
      );
      // See app.js ``testNotification``: "sent" only when something was delivered.
      const outcome = notificationManager.describeTestResult(results);
      if (outcome.ok) {
        showStatus(t("status.testNotifySent"), "success");
      } else {
        showStatus(outcome.hint || t("status.testNotifyNotShown"), "error");
      }
    } catch (error) {
      console.error("Test notification failed:", error);
      showStatus(t("status.testNotifyFailed") + ": " + error.message, "error");
    }
  }

  async testBarkNotification() {
    try {
      if (!this.settings.barkEnabled) {
        showStatus(t("status.enableBarkFirst"), "warning");
        return;
      }

      // Only the Device Key has no default; a blank Push URL is the default one.
      if (!this.settings.barkDeviceKey) {
        showStatus(t("status.configureBark"), "warning");
        return;
      }

      showStatus(t("status.sendingBark"), "info");

      const response = await fetch("/api/test-bark", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
        },
        body: JSON.stringify({
          bark_url: this._barkUrlOrDefault(this.settings.barkUrl),
          bark_device_key: this.settings.barkDeviceKey,
          bark_icon: this.settings.barkIcon,
          bark_action: this.settings.barkAction,
          bark_url_template: this._barkUrlTemplateOrDefault(
            this.settings.barkUrlTemplate,
          ),
          ...this._barkOptionsForTest(),
        }),
      });

      const result = await response.json();

      if (response.ok && result.status === "success") {
        showStatus(result.message, "success");
        console.debug("Bark notification sent:", result);
      } else {
        showStatus(result.message || t("status.barkFailed"), "error");
        console.error("Bark notification send failed:", result);
      }
    } catch (error) {
      console.error("Bark test notification failed:", error);
      showStatus(
        t("status.barkTestFailed", { reason: error.message }),
        "error",
      );
    }
  }

  async loadFeedbackConfig() {
    try {
      const resp = await fetch("/api/get-feedback-prompts", {
        cache: "no-store",
      });
      if (resp.ok) {
        const data = await resp.json();
        if (data.status === "success" && data.config) {
          return {
            frontend_countdown: data.config.frontend_countdown ?? 240,
            resubmit_prompt: data.config.resubmit_prompt ?? "",
            prompt_suffix: data.config.prompt_suffix ?? "",
            resubmit_followups: _promptFollowups(data.config.resubmit_followups),
            resubmit_mode: _promptMode(data.config.resubmit_mode),
            prompt_suffix_presets: _promptPresets(
              data.config.prompt_suffix_presets,
            ),
          };
        }
      }
    } catch (e) {
      console.warn("Load feedback config failed:", e);
    }
    return {
      frontend_countdown: 240,
      resubmit_prompt: "",
      prompt_suffix: "",
      resubmit_followups: [],
      resubmit_mode: RESUBMIT_MODES[0],
      prompt_suffix_presets: [],
    };
  }

  updateFeedbackUI() {
    const fc = this.feedbackConfig || {};
    const countdownEl = document.getElementById("feedback-countdown");
    const promptEl = document.getElementById("feedback-resubmit-prompt");
    const suffixEl = document.getElementById("feedback-prompt-suffix");
    if (countdownEl) countdownEl.value = fc.frontend_countdown ?? 240;
    if (promptEl) promptEl.value = fc.resubmit_prompt ?? "";
    if (suffixEl) suffixEl.value = fc.prompt_suffix ?? "";
    this._renderPromptSwitching();
  }

  // The two lists and the mode, drawn from the copy of the server's settings. The rows are
  // built here and nowhere else; a row the person added and left empty is gone after this (the
  // server does not keep it either).
  _renderPromptSwitching() {
    const fc = this.feedbackConfig || {};
    this._setElementPropertyById(
      "feedback-resubmit-mode",
      "value",
      _promptMode(fc.resubmit_mode),
    );
    this._fillPromptList("followups", _promptFollowups(fc.resubmit_followups));
    this._fillPromptList("presets", _promptPresets(fc.prompt_suffix_presets));
  }

  _fillPromptList(kind, values) {
    const list = document.getElementById(PROMPT_LISTS[kind].ids.list);
    if (!list) return;
    while (list.firstChild) {
      list.removeChild(list.firstChild);
    }
    for (const value of values) {
      list.appendChild(this._buildPromptRow(kind, value));
    }
    this._syncPromptList(kind);
  }

  _initPromptSwitching() {
    const mode = document.getElementById("feedback-resubmit-mode");
    if (mode) {
      mode.addEventListener("change", () => {
        const value = _promptMode(mode.value);
        if (mode.value !== value) mode.value = value;
        this._queueFeedbackConfigSaveFromUi({ resubmit_mode: value });
      });
    }
    for (const kind of Object.keys(PROMPT_LISTS)) {
      const add = document.getElementById(PROMPT_LISTS[kind].ids.add);
      if (add) {
        add.addEventListener("click", () => this._addPromptRow(kind));
      }
    }
  }

  _promptButton(action) {
    const button = document.createElement("button");
    button.setAttribute("type", "button");
    button.className = "prompt-row-btn";
    button.setAttribute("data-action", action);
    const icon = document.createElementNS(SVG_NAMESPACE, "svg");
    for (const [name, value] of Object.entries({
      class: "prompt-row-icon",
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

  // One row: a head (the title and the three buttons that move the row up, move it down and remove
  // it) above its boxes.  The texts that depend on the language and on the place of the row are set
  // by _syncPromptList.
  _buildPromptRow(kind, value) {
    const row = document.createElement("li");
    row.className = "prompt-row";
    const parts = { title: null, group: null, boxes: {}, captions: {}, buttons: {} };
    const head = document.createElement("div");
    head.className = "prompt-row-head";
    parts.title = document.createElement("span");
    parts.title.className = "prompt-row-title";
    head.appendChild(parts.title);
    const actions = document.createElement("div");
    actions.className = "prompt-row-actions";
    for (const action of ["up", "down", "remove"]) {
      const button = this._promptButton(action);
      button.addEventListener("click", () => this._actOnPromptRow(kind, row, action));
      parts.buttons[action] = button;
      actions.appendChild(button);
    }
    head.appendChild(actions);
    row.appendChild(head);

    const boxes = document.createElement("div");
    boxes.className = "prompt-row-boxes";
    parts.group = boxes;
    const describedBy = kind === "followups" ? "resubmit-followups-intro" : "suffix-presets-intro";
    const makeBox = (field, tag, limit) => {
      const box = document.createElement(tag);
      box.className = "setting-input";
      if (tag === "textarea") box.setAttribute("rows", "2");
      else box.setAttribute("type", "text");
      box.setAttribute("maxlength", String(limit));
      box.setAttribute("aria-describedby", describedBy);
      if (tag === "input") {
        for (const name of ["autocomplete", "autocapitalize", "autocorrect"]) {
          box.setAttribute(name, "off");
        }
        box.setAttribute("spellcheck", "false");
      }
      box.addEventListener("input", () => this._savePromptList(kind));
      parts.boxes[field] = box;
      return box;
    };
    const caption = (field, box) => {
      const label = document.createElement("label");
      label.className = "prompt-field";
      const text = document.createElement("span");
      text.className = "prompt-field-title";
      label.appendChild(text);
      label.appendChild(box);
      parts.captions[field] = text;
      return label;
    };
    if (kind === "followups") {
      const box = makeBox("text", "textarea", PROMPT_TEXT_MAX);
      box.value = value;
      boxes.appendChild(box);
    } else {
      boxes.setAttribute("role", "group");
      const conditions = document.createElement("div");
      conditions.className = "prompt-preset-conditions";
      const phase = makeBox("phase", "input", PRESET_PHASE_MAX);
      const tab = makeBox("label", "input", PRESET_LABEL_MAX);
      for (const [field, box, max] of [
        ["phase", phase, PRESET_PHASE_MAX],
        ["label", tab, PRESET_LABEL_MAX],
      ]) {
        // The box shows what the server keeps: the spaces at both ends go when it is left.
        box.addEventListener("change", () => {
          const kept = _promptCondition(box.value, max);
          if (box.value !== kept) box.value = kept;
          this._savePromptList(kind);
        });
        box.value = value[field];
        conditions.appendChild(caption(field, box));
      }
      boxes.appendChild(conditions);
      const suffix = makeBox("suffix", "textarea", PROMPT_TEXT_MAX);
      suffix.value = value.suffix;
      boxes.appendChild(caption("suffix", suffix));
    }
    row.appendChild(boxes);
    PROMPT_ROW_PARTS.set(row, parts);
    return row;
  }

  // The title of a row and the labels of its three buttons, with the number of the row in them.  The
  // keys are written out here, not looked up in a table, so that the checks of the locale files can
  // find where each one is used.
  _promptRowTexts(kind, number) {
    if (kind === "followups") {
      return {
        title: t("settings.followupRound", { number }),
        up: t("settings.followupMoveUp", { number }),
        down: t("settings.followupMoveDown", { number }),
        remove: t("settings.followupRemove", { number }),
      };
    }
    return {
      title: t("settings.presetLine", { number }),
      up: t("settings.presetMoveUp", { number }),
      down: t("settings.presetMoveDown", { number }),
      remove: t("settings.presetRemove", { number }),
    };
  }

  // Everything in the two lists that is a text for the person: the title of a row, its captions and
  // placeholders, the labels of its buttons (with the number of the row, which changes when a row moves),
  // the count and the empty note, and whether a button can still be used.
  _syncPromptList(kind) {
    const spec = PROMPT_LISTS[kind];
    const list = document.getElementById(spec.ids.list);
    if (!list) return;
    const rows = Array.from(list.children || []);
    rows.forEach((row, index) => {
      const parts = PROMPT_ROW_PARTS.get(row);
      if (!parts) return;
      const texts = this._promptRowTexts(kind, index + spec.first);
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
        sentence.setAttribute("placeholder", t("settings.followupPlaceholder"));
      } else {
        parts.group.setAttribute("aria-label", parts.title.textContent);
        parts.captions.phase.textContent = t("settings.presetPhase");
        parts.captions.label.textContent = t("settings.presetLabel");
        parts.captions.suffix.textContent = t("settings.presetSuffix");
        parts.boxes.phase.setAttribute("placeholder", t("settings.presetPhasePlaceholder"));
        parts.boxes.label.setAttribute("placeholder", t("settings.presetLabelPlaceholder"));
        parts.boxes.suffix.setAttribute("placeholder", t("settings.presetSuffixPlaceholder"));
      }
    });
    const count = rows.length;
    this._setElementPropertyById(
      spec.ids.count,
      "textContent",
      t("settings.promptListCount", { count, max: spec.max }),
    );
    this._setElementPropertyById(spec.ids.empty, "hidden", count > 0);
    this._setElementPropertyById(spec.ids.add, "disabled", count >= spec.max);
    const badge = this._setElementPropertyById(spec.ids.badge, "textContent", String(count));
    if (badge) badge.hidden = count === 0;
  }

  // The rows as the boxes hold them; the readers decide what of it is kept.  null when the list is not
  // in the page: nothing was read, which is not the same as no rows (that would empty the server's list).
  _promptRowValues(kind) {
    const list = document.getElementById(PROMPT_LISTS[kind].ids.list);
    if (!list) return null;
    return Array.from(list.children).map((row) => {
      const parts = PROMPT_ROW_PARTS.get(row);
      if (!parts) return kind === "followups" ? "" : {};
      if (kind === "followups") return parts.boxes.text.value;
      return {
        phase: parts.boxes.phase.value,
        label: parts.boxes.label.value,
        suffix: parts.boxes.suffix.value,
      };
    });
  }

  _savePromptList(kind) {
    const spec = PROMPT_LISTS[kind];
    const values = this._promptRowValues(kind);
    if (values === null) return;
    this._queueFeedbackConfigSaveFromUi({ [spec.key]: spec.read(values) });
  }

  _firstPromptBox(row) {
    const parts = PROMPT_ROW_PARTS.get(row);
    if (!parts) return null;
    return parts.boxes.text || parts.boxes.phase || null;
  }

  // A new row is empty and changes nothing that is saved; the person is put in its first box.
  _addPromptRow(kind) {
    const spec = PROMPT_LISTS[kind];
    const list = document.getElementById(spec.ids.list);
    if (!list || list.children.length >= spec.max) return;
    const row = this._buildPromptRow(
      kind,
      kind === "followups" ? "" : { phase: "", label: "", suffix: "" },
    );
    list.appendChild(row);
    this._syncPromptList(kind);
    const box = this._firstPromptBox(row);
    if (box && typeof box.focus === "function") box.focus();
  }

  // The buttons of a row.  A move button at the end of the list stays in the tab order (aria-disabled,
  // not disabled) so that focus is not lost when the row reaches the end; it does nothing.  Moving a
  // node drops its focus in some browsers, so the button is focused again.
  _actOnPromptRow(kind, row, action) {
    const spec = PROMPT_LISTS[kind];
    const list = document.getElementById(spec.ids.list);
    if (!list) return;
    const rows = Array.from(list.children);
    const index = rows.indexOf(row);
    if (index < 0) return;
    const parts = PROMPT_ROW_PARTS.get(row);
    if (action === "remove") {
      list.removeChild(row);
      this._syncPromptList(kind);
      this._savePromptList(kind);
      const rest = Array.from(list.children);
      const next = rest.length ? rest[Math.min(index, rest.length - 1)] : null;
      const target = next
        ? this._firstPromptBox(next)
        : document.getElementById(spec.ids.add);
      if (target && typeof target.focus === "function") target.focus();
      return;
    }
    const to = action === "up" ? index - 1 : index + 1;
    if (to < 0 || to >= rows.length) return;
    list.insertBefore(row, action === "up" ? rows[to] : rows[to].nextSibling);
    this._syncPromptList(kind);
    this._savePromptList(kind);
    const button = parts && parts.buttons[action];
    if (button && typeof button.focus === "function") button.focus();
  }

  // The server keeps 0 (countdown off) for any value that is not positive and clamps the others to
  // [AUTO_RESUBMIT_TIMEOUT_MIN, AUTO_RESUBMIT_TIMEOUT_MAX], as the VS Code panel does. Returns null
  // for an empty value and for a value that is no number.
  _normalizeFeedbackCountdown(raw) {
    const FEEDBACK_COUNTDOWN_MIN = 10;
    const FEEDBACK_COUNTDOWN_MAX = 3600;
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

  _queueFeedbackConfigSaveFromUi(updates) {
    this._feedbackConfigEditEpoch += 1;
    if (this._feedbackConfigDebounceTimer) {
      clearTimeout(this._feedbackConfigDebounceTimer);
    }
    this._pendingDebouncedFeedbackConfigUpdates = Object.assign(
      this._pendingDebouncedFeedbackConfigUpdates || {},
      updates || {},
    );
    this._feedbackConfigDebounceTimer = setTimeout(() => {
      const merged = this._pendingDebouncedFeedbackConfigUpdates;
      this._pendingDebouncedFeedbackConfigUpdates = null;
      this._feedbackConfigDebounceTimer = null;
      this.saveFeedbackConfig(merged);
    }, 800);
  }

  _cancelPendingFeedbackConfigUiSave() {
    if (this._feedbackConfigDebounceTimer) {
      clearTimeout(this._feedbackConfigDebounceTimer);
    }
    this._feedbackConfigDebounceTimer = null;
    this._pendingDebouncedFeedbackConfigUpdates = null;
  }

  async _flushStaleFeedbackConfigSaveBeforeReset() {
    this._cancelPendingFeedbackConfigUiSave();
    this._pendingFeedbackConfigUpdates = null;
    this._feedbackConfigSaveEpoch += 1;
    this._feedbackConfigEditEpoch += 1;
    const savePromise = this._feedbackConfigSavePromise;
    if (!savePromise) return;
    try {
      await savePromise;
    } catch (_e) {

    }
  }

  async _refreshFeedbackConfigForOpen() {
    const editEpoch = this._feedbackConfigEditEpoch;
    const nextFeedbackConfig = await this.loadFeedbackConfig();
    if (editEpoch !== this._feedbackConfigEditEpoch) {
      return false;
    }
    this.feedbackConfig = nextFeedbackConfig;
    return true;
  }

  async _handleLanguageSelectChange(newLang) {
    const changeEpoch = this._languageChangeEpoch + 1;
    this._languageChangeEpoch = changeEpoch;

    try {
      if (window.AIIA_I18N) {
        const i18n = window.AIIA_I18N;
        const targetLang =
          newLang === "auto" ? i18n.detectLang() : i18n.normalizeLang(newLang);

        if (!i18n.getAvailableLangs().includes(targetLang)) {
          await i18n.loadLocale(targetLang);
          if (changeEpoch !== this._languageChangeEpoch) return;
        }
        if (
          targetLang !== "en" &&
          !i18n.getAvailableLangs().includes("en")
        ) {
          await i18n.loadLocale("en");
          if (changeEpoch !== this._languageChangeEpoch) return;
        }

        if (changeEpoch !== this._languageChangeEpoch) return;
        i18n.setLang(targetLang);
        i18n.translateDOM();
        this._announceLanguageChange(targetLang);
      }

      if (changeEpoch !== this._languageChangeEpoch) return;
      // From here on this page holds the new preference (the box shows it when the panel is
      // opened again).  Only a selection that is still the newest gets here, so one that a newer
      // selection has overtaken can never become the preference.
      window.AIIA_CONFIG_LANG = newLang;
      this._queueLanguagePreferenceSave(newLang);
    } catch (e) {
      if (changeEpoch === this._languageChangeEpoch) {
        console.warn("Apply language preference failed:", e);
      }
    }
  }

  // ``translateDOM()`` only knows the strings that carry a ``data-i18n*`` attribute, and it
  // writes the *static* text of each one.  Everything the page builds by script (the tab
  // tooltips, the theme button's "Theme: Dark", the Bark and open-in-IDE texts that come from a
  // server answer) was left in the old language, or, where an attribute did name it, put back
  // to the generic sentence.  A page loaded in the new language builds them in that language, so
  // the page that has just switched language was a different page from the one a load gives.
  // This is sent once, after ``translateDOM()``, for each of those owners to write its own text
  // again.
  _announceLanguageChange(lang) {
    try {
      window.dispatchEvent(
        new CustomEvent("aiia:langchange", { detail: { lang } }),
      );
    } catch (_e) {

    }
  }

  // The two panels here that show a server answer: ask again, through the code that painted them
  // on page load, so that a switched page and a freshly loaded one cannot differ.
  _refreshLanguageDependentTexts() {
    Promise.resolve(this.initOpenConfigFileButton()).catch(() => {});
    if (typeof this._renderBarkBaseUrlStatus === "function") {
      Promise.resolve(this._renderBarkBaseUrlStatus()).catch(() => {});
    }
    // The four rows under "Notification check" are built by script, but they also carry
    // ``data-i18n`` for the first paint.  ``translateDOM()`` has just put the generic "Detecting…"
    // back into them.  Nothing else would build them again before the panel is opened the next time,
    // so this call does it.
    try {
      this.updateStatus();
    } catch (e) {
      console.warn("Refresh status rows failed:", e);
    }
    // The rows of the two prompt lists were built in the old language; they are text of the
    // page, not of a server answer, so they are written again here, last, in their own right.
    for (const kind of Object.keys(PROMPT_LISTS)) {
      this._syncPromptList(kind);
    }
  }

  _queueLanguagePreferenceSave(language) {
    this._pendingLanguagePreference = language;
    if (!this._languagePersistPromise) {
      this._languagePersistPromise = this._drainLanguagePreferenceSaveQueue();
    }
    return this._languagePersistPromise;
  }

  async _drainLanguagePreferenceSaveQueue() {
    let last = { ok: true, persisted: true };
    try {
      while (this._pendingLanguagePreference !== null) {
        const language = this._pendingLanguagePreference;
        this._pendingLanguagePreference = null;
        last = await this._postLanguagePreference(language);
      }
    } finally {

      this._languagePersistPromise = null;
    }
    // The server took the language but could not write it (the config file cannot be parsed): the
    // page is in the new language now and will not be after a restart. Said once for the last answer
    // of a run of selections, same as for other settings saves. A request that failed says nothing here.
    if (last.ok && !last.persisted) {
      showStatus(t("settings.configNotPersisted"), "error");
    }
  }

  async _postLanguagePreference(language) {
    try {
      _suppressConfigChangedEchoIfAvailable();
      const resp = await fetch("/api/update-language", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ language: language }),
      });
      if (!resp.ok) {
        console.warn("Persist language preference failed:", resp.status);
        return { ok: false, persisted: false };
      }
      // The answer is only read for ``persisted``; one that cannot be read is a normal answer.
      let data = null;
      try {
        data = await resp.json();
      } catch (_e) {
        data = null;
      }
      // ``persisted: false`` is only ever sent as false.
      return { ok: true, persisted: !data || data.persisted !== false };
    } catch (e) {
      console.warn("Persist language preference failed:", e);
      return { ok: false, persisted: false };
    }
  }

  saveFeedbackConfig(updates) {
    this._pendingFeedbackConfigUpdates = Object.assign(
      this._pendingFeedbackConfigUpdates || {},
      updates || {},
    );
    if (!this._feedbackConfigSavePromise) {
      this._feedbackConfigSavePromise = this._drainFeedbackConfigSaveQueue();
    }
    return this._feedbackConfigSavePromise;
  }

  async _drainFeedbackConfigSaveQueue() {
    const saveEpoch = this._feedbackConfigSaveEpoch;
    const acknowledgedUpdates = {};
    let hasAcknowledgedUpdates = false;
    let finalResult = null;

    try {
      while (this._pendingFeedbackConfigUpdates) {
        const updates = this._pendingFeedbackConfigUpdates;
        this._pendingFeedbackConfigUpdates = null;
        finalResult = await this._postFeedbackConfigUpdates(updates);
        if (saveEpoch !== this._feedbackConfigSaveEpoch) {
          return;
        }
        if (finalResult.ok) {
          Object.assign(acknowledgedUpdates, updates);
          hasAcknowledgedUpdates = true;
        } else if (!this._pendingFeedbackConfigUpdates) {
          if (hasAcknowledgedUpdates) {
            Object.assign(
              this.feedbackConfig || (this.feedbackConfig = {}),
              acknowledgedUpdates,
            );
          }
          this._showFeedbackConfigSaveResult(finalResult);
          return;
        }
      }

      if (saveEpoch !== this._feedbackConfigSaveEpoch) {
        return;
      }
      if (hasAcknowledgedUpdates) {
        Object.assign(
          this.feedbackConfig || (this.feedbackConfig = {}),
          acknowledgedUpdates,
        );
      }
      if (finalResult) {
        this._showFeedbackConfigSaveResult(finalResult);
      }
    } finally {

      this._feedbackConfigSavePromise = null;
    }
  }

  async _postFeedbackConfigUpdates(updates) {
    try {
      _suppressConfigChangedEchoIfAvailable();
      const resp = await fetch("/api/update-feedback-config", {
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
        message: data.message || t("settings.feedbackConfigSaveFailed"),
      };
    } catch (e) {
      console.error("Save feedback config failed:", e);
      return {
        ok: false,
        message: t("settings.feedbackConfigSaveFailed"),
      };
    }
  }

  _showFeedbackConfigSaveResult(result) {
    if (result && result.ok && result.persisted === false) {
      // Taken by the server, not written to the file: not "saved".
      showStatus(t("settings.configNotPersisted"), "error");
    } else if (result && result.ok) {
      showStatus(t("settings.feedbackConfigSaved"), "success");
    } else {
      showStatus(
        (result && result.message) || t("settings.feedbackConfigSaveFailed"),
        "error",
      );
    }
  }

  async resetFeedbackConfig() {

    const confirmMsg = _tl(
      "settings.resetFeedbackConfirm",
      "Reset the reply settings to their defaults? This covers the auto-reply countdown and text, the wording from the 2nd auto-reply and what happens after the last sentence, the text added to every reply, and the different text for some questions. It also resets three settings that this page does not show: the maximum wait, the skill folders and the local image folders. Every open page and VS Code panel gets the change.",
    );
    if (
      typeof window !== "undefined" &&
      typeof window.confirm === "function" &&
      !window.confirm(confirmMsg)
    ) {
      console.debug(
        _tl(
          "settings.resetFeedbackCancelled",
          "Reply reset cancelled",
        ),
      );
      return;
    }
    await this._flushStaleFeedbackConfigSaveBeforeReset();

    let notPersisted = false;
    try {
      _suppressConfigChangedEchoIfAvailable();
      const resp = await fetch("/api/reset-feedback-config", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
      });
      const data = await resp.json().catch(() => ({}));
      if (!resp.ok || data.status !== "success") {
        showStatus(
          data.message || t("settings.feedbackConfigResetFailed"),
          "error",
        );
        return;
      }
      notPersisted = data.persisted === false;
      if (data.defaults && typeof data.defaults === "object") {
        Object.assign(
          this.feedbackConfig || (this.feedbackConfig = {}),
          data.defaults,
        );
      } else {
        this.feedbackConfig = await this.loadFeedbackConfig();
      }
    } catch (e) {
      console.error("Reset feedback config failed:", e);
      showStatus(t("settings.feedbackConfigResetFailed"), "error");
      return;
    }
    this.updateFeedbackUI();
    if (notPersisted) {
      // Reset in the running server, not written to the file.
      showStatus(t("settings.configNotPersisted"), "error");
    } else {
      showStatus(t("settings.feedbackConfigReset"), "success");
    }
  }
}

const settingsManager = new SettingsManager();

if (typeof module !== "undefined" && module.exports) {
  module.exports = {
    SettingsManager,
    settingsManager,
    _tl,
    _suppressConfigChangedEchoIfAvailable,
    BARK_OPTIONS,
    BARK_LEVELS,
    BARK_ARCHIVE_MODES,
    BARK_VOLUME_MIN,
    BARK_VOLUME_MAX,
    BARK_VOLUME_DEFAULT,
    BARK_TTL_MAX,
    BARK_LINE_MAX,
    BARK_IMAGE_MAX,
    RESUBMIT_MODES,
    RESUBMIT_FOLLOWUPS_MAX,
    SUFFIX_PRESETS_MAX,
    PROMPT_TEXT_MAX,
    PRESET_PHASE_MAX,
    PRESET_LABEL_MAX,
    PROMPT_LISTS,
    _promptMode,
    _promptFollowups,
    _promptPresets,
  };
}
