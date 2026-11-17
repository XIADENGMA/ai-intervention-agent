const KeyboardShortcuts = (function () {
  'use strict';

  const MODIFIER_KEYS = {
    ctrl: 'ctrlKey',
    alt: 'altKey',
    shift: 'shiftKey',
    meta: 'metaKey',
    cmd: 'metaKey',
    command: 'metaKey',
    option: 'altKey'
  };

  const KEY_ALIASES = {
    'esc': 'Escape',
    'escape': 'Escape',
    'enter': 'Enter',
    'return': 'Enter',
    'space': ' ',
    'spacebar': ' ',
    'up': 'ArrowUp',
    'down': 'ArrowDown',
    'left': 'ArrowLeft',
    'right': 'ArrowRight',
    'delete': 'Delete',
    'del': 'Delete',
    'backspace': 'Backspace',
    'tab': 'Tab',
    'home': 'Home',
    'end': 'End',
    'pageup': 'PageUp',
    'pagedown': 'PageDown'
  };

  const IGNORED_ELEMENTS = ['INPUT', 'TEXTAREA', 'SELECT'];

  const shortcuts = new Map();

  let initialized = false;

  function parseShortcut(shortcut) {
    const normalized = shortcut.toLowerCase();
    const modifiers = new Set();
    let key = '';

    for (let start = 0, i = 0; i <= normalized.length; i += 1) {
      if (i < normalized.length && normalized.charCodeAt(i) !== 43) continue;
      const part = normalized.slice(start, i).trim();
      start = i + 1;
      if (MODIFIER_KEYS[part]) {
        modifiers.add(MODIFIER_KEYS[part]);
      } else {
        key = KEY_ALIASES[part] || part;
      }
    }

    return { modifiers, key };
  }

  function normalizeKeyForId(key) {
    const normalized = String(key || '').toLowerCase();
    const aliased = KEY_ALIASES[normalized] || normalized;
    if (aliased === ' ') return 'space';
    return String(aliased).toLowerCase();
  }

  function buildShortcutId(modifiers, key) {
    const parts = [];
    if (modifiers.has('ctrlKey')) parts.push('ctrl');
    if (modifiers.has('altKey')) parts.push('alt');
    if (modifiers.has('shiftKey')) parts.push('shift');
    if (modifiers.has('metaKey')) parts.push('meta');
    parts.push(normalizeKeyForId(key));
    return parts.join('+');
  }

  function getShortcutId(event) {
    const parts = [];

    if (event.ctrlKey) parts.push('ctrl');
    if (event.altKey) parts.push('alt');
    if (event.shiftKey) parts.push('shift');
    if (event.metaKey) parts.push('meta');

    parts.push(normalizeKeyForId(event.key));

    return parts.join('+');
  }

  function getActiveTaskTabIndex(tabs) {
    for (let i = 0; i < tabs.length; i += 1) {
      if (tabs[i].classList.contains('active')) {
        return i;
      }
    }
    return -1;
  }

  function isModalDialogOpen() {
    return (
      document.querySelector('[aria-modal="true"]:not([hidden]):not(.hidden)') !==
      null
    );
  }

  function shouldIgnore(event, options) {

    if (!options.allowInInputs) {
      const target = event.target;
      if (!target) {
        return false;
      }
      const tagName = typeof target.tagName === 'string' ? target.tagName.toUpperCase() : '';
      if (IGNORED_ELEMENTS.includes(tagName)) {
        return true;
      }
      if (target.isContentEditable) {
        return true;
      }
    }
    return false;
  }

  function handleKeydown(event) {
    const id = getShortcutId(event);
    const shortcutData = shortcuts.get(id);

    if (!shortcutData) return;

    const { callback, options } = shortcutData;

    if (shouldIgnore(event, options)) return;

    if (options.preventDefault) {
      event.preventDefault();
    }

    if (options.stopPropagation) {
      event.stopPropagation();
    }

    // A held key repeats (event.repeat) about 30 times a second. A shortcut runs once per press
    // unless its registration sets allowRepeat. preventDefault above still applies, so held-key
    // repeats do not type or trigger the browser's own shortcuts.
    if (event.repeat && !options.allowRepeat) return;

    try {
      callback(event);
    } catch (error) {
      console.error(`[KeyboardShortcuts] Error while executing shortcut "${id}":`, error);
    }
  }

  return {

    init: function () {
      if (initialized) return;

      document.addEventListener('keydown', handleKeydown);
      initialized = true;

      this.registerDefaults();

      console.debug('[KeyboardShortcuts] initialized');
    },

    register: function (shortcut, callback, options = {}) {
      const defaultOptions = {
        preventDefault: true,
        stopPropagation: false,
        allowInInputs: false,
        allowRepeat: false
      };

      const mergedOptions = { ...defaultOptions, ...options };
      const { modifiers, key } = parseShortcut(shortcut);
      const id = buildShortcutId(modifiers, key);

      if (shortcuts.has(id)) {
        console.warn(`[KeyboardShortcuts] Shortcut "${shortcut}" already exists, will be overridden`);
      }

      shortcuts.set(id, { callback, options: mergedOptions });
      console.debug(`[KeyboardShortcuts] registered: ${id}`);
    },

    unregister: function (shortcut) {
      const { modifiers, key } = parseShortcut(shortcut);
      const id = buildShortcutId(modifiers, key);

      if (shortcuts.delete(id)) {
        console.debug(`[KeyboardShortcuts] unregistered: ${id}`);
      }
    },

    registerDefaults: function () {

      // The settings panel closes itself on Escape (settings-manager _settingsEscHandler).
      this.register('escape', () => {
        const imageModal = document.getElementById('image-modal');
        if (imageModal && imageModal.classList.contains('show')) {
          if (typeof closeImageModal === 'function') {
            closeImageModal();
          } else {

            imageModal.classList.remove('show');
          }
          return;
        }
      });

      const submitShortcut = navigator.platform.includes('Mac') ? 'meta+enter' : 'ctrl+enter';
      this.register(submitShortcut, (event) => {
        // Ignore key repeat so one press does not submit the next task's draft.
        if (event && event.repeat) return;
        // Do not submit through a modal (inert blocks clicks, not scripted clicks).
        if (isModalDialogOpen()) return;
        const submitBtn = document.getElementById('submit-btn');
        if (submitBtn && !submitBtn.disabled) {
          submitBtn.click();
        }
      }, { allowInInputs: true });

      // Works in inputs; meta+/ or ctrl+/ does not insert "/" (unlike "?" alone).
      const helpShortcut = navigator.platform.includes('Mac') ? 'meta+/' : 'ctrl+/';
      this.register(helpShortcut, () => {
        this.showHelp();
      }, { allowInInputs: true });

      const settingsShortcut = navigator.platform.includes('Mac') ? 'meta+,' : 'ctrl+,';
      this.register(settingsShortcut, () => {
        const settingsBtn = document.getElementById('settings-btn');
        if (settingsBtn) settingsBtn.click();
      });

      this.register('t', () => {
        if (typeof ThemeManager !== 'undefined') {
          ThemeManager.toggle();
        }
      });

      // [ and ] switch tasks; Tab still moves focus. Outside text fields only. On layouts where
      // brackets need Option or AltGr (German, French, ...), also register alt+ and ctrl+alt+.
      const switchTask = (step) => (event) => {
        if (isModalDialogOpen()) return;
        const tabs = document.querySelectorAll('.task-tab:not(.hidden)');
        if (tabs.length > 1) {
          event.preventDefault();
          const currentIndex = getActiveTaskTabIndex(tabs);
          tabs[(currentIndex + step + tabs.length) % tabs.length].click();
        }
      };
      // Bracket shortcuts do not repeat on hold. Each press calls task activation (60/min limit).
      for (const prefix of ['', 'alt+', 'ctrl+alt+']) {
        this.register(prefix + ']', switchTask(1), { preventDefault: false });
        this.register(prefix + '[', switchTask(-1), { preventDefault: false });
      }
    },

    showHelp: function () {

      if (
        typeof window !== 'undefined' &&
        window.AIIA_KEYBOARD_SHORTCUT_HELP &&
        typeof window.AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay === 'function'
      ) {
        try {
          window.AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay();
          return;
        } catch (_e) {

        }
      }

      const isMac = navigator.platform.includes('Mac');
      const mod = isMac ? '⌘' : 'Ctrl';

      const t = (key, params) => window.AIIA_I18N ? window.AIIA_I18N.t(key, params) : key;
      const helpText = [
        '╔══════════════════════════════════════╗',
        `║  ${t('shortcuts.helpTitle')}  ║`.padEnd(42, ' ') + '║',
        '╠══════════════════════════════════════╣',
        `║  ${mod}+Enter    ${t('shortcuts.submitFeedback')}`,
        `║  ${mod}+,        ${t('shortcuts.openSettings')}`,
        `║  ${mod}+/        ${t('shortcuts.showHelp')}`,
        `║  T             ${t('shortcuts.toggleTheme')}`,
        `║  ]             ${t('shortcuts.nextTask')}`,
        `║  [             ${t('shortcuts.prevTask')}`,
        `║  Escape        ${t('shortcuts.closeModal')}`,
        '╚══════════════════════════════════════╝'
      ].join('\n');

      console.debug(helpText);

      if (typeof notificationManager !== 'undefined') {
        notificationManager.sendNotification(
          t('shortcuts.notifyTitle'),
          t('shortcuts.notifyBody', { mod }),
          { tag: 'keyboard-help', requireInteraction: false }
        );
      }
    },

    getAll: function () {
      return new Map(shortcuts);
    },

    destroy: function () {
      document.removeEventListener('keydown', handleKeydown);
      shortcuts.clear();
      initialized = false;
      console.debug('[KeyboardShortcuts] destroyed');
    }
  };
})();

if (typeof window !== 'undefined') {
  window.KeyboardShortcuts = KeyboardShortcuts;
}

document.addEventListener('DOMContentLoaded', () => {
  KeyboardShortcuts.init();
});

if (typeof module !== 'undefined' && module.exports) {
  module.exports = KeyboardShortcuts;
}
