import * as vscode from "vscode";
import * as fs from "fs";
import * as crypto from "crypto";
import { createLogger } from "./logger";
import type { Logger } from "./logger";
import type { I18nKey } from "./i18n-keys";
import { normalizeUiLang, resolveUiLang } from "./lang";
import { formatMessage, lookupMessage } from "./message-format";
import type { MessageParams } from "./message-format";
import { discardResponseBody } from "./net-utils";
import { AppleScriptExecutor } from "./applescript-executor";
import { NotificationCenter } from "./notification-center";
import { NotificationType } from "./notification-models";
import {
  VSCodeApiNotificationProvider,
  MacOSNativeNotificationProvider,
} from "./notification-providers";

const EXT_GITHUB_URL = "https://github.com/XIADENGMA/ai-intervention-agent";
const WEBVIEW_READY_TIMEOUT_MS = 2500;

const NO_CONTENT_LOTTIE_FILES = [
  "sprout.json",
  "confetti.json",
  "fireworks.json",
  "shapes.json",
  "windows.json",
  "checkmark.json",
];

function getNonce(): string {
  return crypto.randomBytes(16).toString("base64");
}

function safeReadTextFile(uri: vscode.Uri): string {
  try {
    if (!uri || !uri.fsPath) return "";
    return fs.readFileSync(uri.fsPath, "utf8");
  } catch {
    return "";
  }
}

function safeJsonForInlineScript(value: unknown): string {
  try {
    return JSON.stringify(value).replace(/</g, "\\u003c");
  } catch {
    return "null";
  }
}

function safeStringForInlineScript(value: unknown): string {
  try {
    return JSON.stringify(String(value ?? "")).replace(/</g, "\\u003c");
  } catch {
    return '""';
  }
}

// The task list holds only the first 100 characters of a prompt and nothing marks the cut, so a
// prompt of 100 characters or more was probably cut there, and the summary ends in an ellipsis. A
// longer text is cut to 100 characters here and ends in an ellipsis too. Counted by code point,
// so a surrogate pair is never split. The page and the panel say a prompt the same way.
const NEW_TASK_SUMMARY_MAX_CHARS = 100;

// R1127: same strip as the Web UI notification path (see strip-markdown.js).
// eslint-disable-next-line @typescript-eslint/no-require-imports
// Resolved from dist/webview.js → ../strip-markdown.js at the package root (also shipped).
const { stripMarkdown } = require("../strip-markdown.js") as {
  stripMarkdown: (raw: unknown) => string;
};

function summarizeNewTask(raw: unknown): string {
  if (typeof raw !== "string") return "";
  const plain = stripMarkdown(raw);
  const text = plain.replace(/\s+/g, " ").trim();
  if (!text) return "";
  const chars = Array.from(text);
  if (chars.length > NEW_TASK_SUMMARY_MAX_CHARS) {
    return chars.slice(0, NEW_TASK_SUMMARY_MAX_CHARS).join("") + "\u2026";
  }
  // Ellipsis when the *raw* prompt was already at the task-list cut, counted before strip.
  return Array.from(raw).length >= NEW_TASK_SUMMARY_MAX_CHARS
    ? text + "\u2026"
    : text;
}

interface WebviewMessage {
  type: string;
  [key: string]: unknown;
}

interface KeptImage {
  name: string;
  data: string;
}

// The images attached in the panel, kept per task while VS Code may dispose the hidden
// panel. Bounded: the panel itself takes at most 10 images per task (MAX_IMAGE_COUNT).
const KEPT_IMAGES_MAX_TASKS = 20;
const KEPT_IMAGES_PER_TASK = 10;
const KEPT_IMAGES_MAX_CHARS = 64 * 1024 * 1024;

export function keptImagesFrom(value: unknown): Record<string, KeptImage[]> {
  const out: Record<string, KeptImage[]> = {};
  if (!value || typeof value !== "object" || Array.isArray(value)) return out;
  let chars = 0;
  let tasks = 0;
  for (const [taskId, images] of Object.entries(value)) {
    if (tasks >= KEPT_IMAGES_MAX_TASKS) break;
    if (!taskId || !Array.isArray(images)) continue;
    const kept: KeptImage[] = [];
    for (const image of images) {
      if (kept.length >= KEPT_IMAGES_PER_TASK) break;
      const data: unknown = image && typeof image === "object" ? image.data : undefined;
      if (typeof data !== "string" || !data.startsWith("data:image/")) continue;
      if (chars + data.length > KEPT_IMAGES_MAX_CHARS) continue;
      const name: unknown = image.name;
      kept.push({
        name: typeof name === "string" && name ? name.slice(0, 255) : "image",
        data,
      });
      chars += data.length;
    }
    if (kept.length > 0) {
      out[taskId] = kept;
      tasks += 1;
    }
  }
  return out;
}

interface TaskStatsState {
  connected: boolean;
  active: number;
  pending: number;
  total?: number;
}

interface NotificationConfig {
  enabled: boolean;
  macosNativeEnabled: boolean;
}

const NOTIFICATION_CONFIG_TTL_MS = 5000;

interface TaskData {
  id: string;
  prompt: string;
}

type VisibilityCallback = (visible: boolean) => void;
type TaskStatsCallback = (stats: TaskStatsState) => void;
type TaskIdsCallback = (ids: string[]) => void;

export class WebviewProvider implements vscode.WebviewViewProvider {
  private _extensionUri: vscode.Uri;
  private _logger: Logger;
  private _appleScriptLogger: Logger;
  private _appleScriptExecutor: AppleScriptExecutor;
  private _notificationLogger: Logger;
  private _notificationCenter: NotificationCenter;
  private _vscodeNotificationProvider: VSCodeApiNotificationProvider;
  private _macosNativeNotificationProvider: MacOSNativeNotificationProvider;
  private _serverUrl: string;
  private _extensionVersion: string;
  private _onVisibilityChanged: VisibilityCallback | null;
  private _onTasksStatsChanged: TaskStatsCallback | null;
  private _onNewTaskIdsFromWebview: TaskIdsCallback | null;
  private _onLanguageChanged: ((lang: string) => void) | null;
  private _view: vscode.WebviewView | null;
  private _disposables: vscode.Disposable[];
  private _lastServerStatus: boolean | null;
  private _hasEverConnected: boolean;
  private _webviewReady: boolean;
  private _webviewReadyTimer: ReturnType<typeof setTimeout> | null;
  private _pendingMessages: WebviewMessage[];
  private _pendingMessageLimit: number;
  private _revealPanelUntilMs: number;
  private _notificationConfig: NotificationConfig | null;
  private _notificationConfigFetchedAt: number;
  private _notificationConfigFetchPromise: Promise<NotificationConfig | null> | null;
  private _cachedServerLang: string | null;
  private _cachedLocales: Record<string, Record<string, unknown>>;
  private _cachedStaticAssets: {
    activityIconSvg: string;
  } | null;

  private _cachedInlineAllLocalesJson: string | null;
  private _cachedInlineAllLocalesKey: string | null;
  private _prefetchServerLangPromise: Promise<void> | null;
  private _prefetchServerLangAbortController: AbortController | null;
  private _visibilityBenchmarkSeq: number;
  private _retainContextWhenHidden: boolean;
  private _webviewServerUrl: string;

  private _pendingNotifiedTaskId: string;
  private _pendingNotifiedTaskAtMs: number;
  private _keptImages: Record<string, KeptImage[]>;

  constructor(
    extensionUri: vscode.Uri,
    outputChannel: vscode.OutputChannel,
    serverUrl = "http://localhost:8080",
    extensionVersion: string = "0.0.0",
    onVisibilityChanged?: VisibilityCallback,
    onTasksStatsChanged?: TaskStatsCallback,
    onNewTaskIdsFromWebview?: TaskIdsCallback,
    onLanguageChanged?: (lang: string) => void,
    retainContextWhenHidden = false,
  ) {
    this._extensionUri = extensionUri;
    this._logger = createLogger(outputChannel, {
      component: "ext:webview",
      getLevel: () => {
        try {
          const cfg = vscode.workspace.getConfiguration(
            "ai-intervention-agent",
          );
          return cfg.get<string>("logLevel", "info") ?? "info";
        } catch {
          return "info";
        }
      },
    });
    this._appleScriptLogger = this._logger.child("applescript");
    this._appleScriptExecutor = new AppleScriptExecutor({
      logger: this._appleScriptLogger,
    });
    this._notificationLogger = this._logger.child("notify");
    this._notificationCenter = new NotificationCenter({
      logger: this._notificationLogger,
      dedupeWindowMs: 10000,
    });
    this._vscodeNotificationProvider = new VSCodeApiNotificationProvider({
      logger: this._notificationLogger.child("vscode"),
    });
    this._macosNativeNotificationProvider = new MacOSNativeNotificationProvider(
      {
        logger: this._appleScriptLogger,
        executor: this._appleScriptExecutor,
        vscodeApi: vscode,
      },
    );
    this._notificationCenter.registerProvider(
      NotificationType.VSCODE,
      this._vscodeNotificationProvider,
    );
    this._notificationCenter.registerProvider(
      NotificationType.MACOS_NATIVE,
      this._macosNativeNotificationProvider,
    );
    this._serverUrl = serverUrl;
    this._webviewServerUrl = this._normalizeWebviewServerUrl(serverUrl);

    this._extensionVersion =
      typeof extensionVersion === "string" && extensionVersion
        ? extensionVersion
        : "0.0.0";
    this._onVisibilityChanged =
      typeof onVisibilityChanged === "function" ? onVisibilityChanged : null;
    this._onTasksStatsChanged =
      typeof onTasksStatsChanged === "function" ? onTasksStatsChanged : null;
    this._onNewTaskIdsFromWebview =
      typeof onNewTaskIdsFromWebview === "function"
        ? onNewTaskIdsFromWebview
        : null;
    this._onLanguageChanged =
      typeof onLanguageChanged === "function" ? onLanguageChanged : null;
    this._view = null;
    this._disposables = [];
    this._lastServerStatus = null;
    this._hasEverConnected = false;
    this._webviewReady = false;
    this._webviewReadyTimer = null;
    this._pendingMessages = [];
    this._pendingMessageLimit = 50;
    this._revealPanelUntilMs = 0;
    this._pendingNotifiedTaskId = "";
    this._pendingNotifiedTaskAtMs = 0;
    this._keptImages = {};
    this._notificationConfig = null;
    this._notificationConfigFetchedAt = 0;
    this._notificationConfigFetchPromise = null;
    this._cachedServerLang = null;
    this._cachedLocales = {};
    this._cachedStaticAssets = null;
    this._cachedInlineAllLocalesJson = null;
    this._cachedInlineAllLocalesKey = null;
    this._prefetchServerLangPromise = null;
    this._prefetchServerLangAbortController = null;
    this._visibilityBenchmarkSeq = 0;
    this._retainContextWhenHidden = retainContextWhenHidden === true;
  }

  private _normalizeWebviewServerUrl(serverUrl: string): string {
    const fallback = "http://localhost:8080";
    const raw =
      typeof serverUrl === "string" && serverUrl.trim()
        ? serverUrl.trim()
        : fallback;
    return raw.replace(/\/+$/, "");
  }

  private async _refreshWebviewServerUrl(): Promise<void> {
    const fallback = this._normalizeWebviewServerUrl(this._serverUrl);
    this._webviewServerUrl = fallback;

    try {
      const forwarded = await vscode.env.asExternalUri(vscode.Uri.parse(fallback));
      const forwardedText = forwarded.toString();
      if (forwardedText) {
        this._webviewServerUrl = this._normalizeWebviewServerUrl(forwardedText);
      }
    } catch {
      this._webviewServerUrl = fallback;
    }
  }

  private async _preloadResources(): Promise<void> {

    const decoder = new TextDecoder("utf-8");

    const loadLocale = async (loc: string): Promise<void> => {
      if (this._cachedLocales[loc]) return;
      try {
        const uri = vscode.Uri.joinPath(
          this._extensionUri,
          "locales",
          loc + ".json",
        );
        const bytes = await vscode.workspace.fs.readFile(uri);
        const text = decoder.decode(bytes);
        if (text)
          this._cachedLocales[loc] = JSON.parse(text) as Record<
            string,
            unknown
          >;
      } catch {
        try {
          const text = safeReadTextFile(
            vscode.Uri.joinPath(this._extensionUri, "locales", loc + ".json"),
          );
          if (text)
            this._cachedLocales[loc] = JSON.parse(text) as Record<
              string,
              unknown
            >;
        } catch {

        }
      }
    };

    const loadStaticAssets = async (): Promise<void> => {
      if (this._cachedStaticAssets) return;
      let svgText = "";
      try {
        const svgBytes = await vscode.workspace.fs.readFile(
          vscode.Uri.joinPath(this._extensionUri, "activity-icon.svg"),
        );
        svgText = decoder.decode(svgBytes);
      } catch {
        svgText = safeReadTextFile(
          vscode.Uri.joinPath(this._extensionUri, "activity-icon.svg"),
        );
      }
      this._cachedStaticAssets = { activityIconSvg: svgText };
    };

    await Promise.all([
      loadLocale("en"),
      loadLocale("zh-CN"),
      loadLocale("zh-TW"),
      loadStaticAssets(),
    ]);
  }

  private _abortPrefetchServerLanguage(): void {
    const controller = this._prefetchServerLangAbortController;
    this._prefetchServerLangAbortController = null;
    this._prefetchServerLangPromise = null;
    if (controller && typeof controller.abort === "function") {
      try {
        controller.abort();
      } catch {

      }
    }
  }

  syncServerLanguage(): Promise<void> {
    this._abortPrefetchServerLanguage();
    return this._prefetchServerLanguage(true);
  }

  private _prefetchServerLanguage(force = false): Promise<void> {

    if (!force && this._cachedServerLang) {
      return Promise.resolve();
    }

    if (this._prefetchServerLangPromise) {
      return this._prefetchServerLangPromise;
    }
    const requestServerUrl = this._serverUrl;
    const task = (async (): Promise<void> => {
      let timer: ReturnType<typeof setTimeout> | null = null;
      let controller: AbortController | null = null;
      try {
        controller =
          typeof AbortController !== "undefined" ? new AbortController() : null;

        if (controller) {
          this._prefetchServerLangAbortController = controller;
          const activeController = controller;
          timer = setTimeout(() => {
            try {
              activeController.abort();
            } catch {

            }
          }, 1000);
        }
        const resp = await fetch(`${requestServerUrl}/api/config`, {
          signal: controller ? controller.signal : undefined,
          headers: { Accept: "application/json" },
        });
        if (timer) {
          clearTimeout(timer);
          timer = null;
        }
        if (this._serverUrl !== requestServerUrl) {
          discardResponseBody(resp);
          return;
        }
        if (resp.ok) {
          const data = (await resp.json()) as Record<string, unknown>;
          if (this._serverUrl !== requestServerUrl) {
            return;
          }
          if (
            data.language &&
            typeof data.language === "string" &&
            data.language !== "auto"
          ) {
            this._cachedServerLang = data.language;
            this._log(
              vscode.l10n.t(
                "[i18n] Server language prefetch succeeded: {0}",
                String(data.language),
              ),
            );
            if (this._onLanguageChanged) {
              try {
                this._onLanguageChanged(data.language as string);
              } catch {

              }
            }
            return;
          }
          if (data.language === "auto") {
            this._cachedServerLang = null;
            if (this._onLanguageChanged) {
              try {
                this._onLanguageChanged("auto");
              } catch {

              }
            }
          }
          this._log(
            vscode.l10n.t(
              "[i18n] Server returned language=auto or empty, using vscode.env.language",
            ),
          );
          return;
        }
        discardResponseBody(resp);
        this._log(
          vscode.l10n.t(
            "[i18n] Server non-200 response: {0}",
            String(resp.status),
          ),
        );
      } catch {
        if (this._serverUrl === requestServerUrl) {
          this._log(
            vscode.l10n.t(
              "[i18n] Language prefetch failed, waiting for front-end langDetected",
            ),
          );
        }
      } finally {
        if (timer) clearTimeout(timer);
        if (this._prefetchServerLangAbortController === controller) {
          this._prefetchServerLangAbortController = null;
        }
      }
    })();
    this._prefetchServerLangPromise = task;

    task.finally(() => {
      if (this._prefetchServerLangPromise === task) {
        this._prefetchServerLangPromise = null;
      }
    });
    return task;
  }

  _log(message: string): void {
    try {
      if (this._logger && typeof this._logger.info === "function") {
        this._logger.info(String(message));
      }
    } catch {

    }
  }

  private _sendVisibilityBenchmarkProbe(): void {
    try {
      this._visibilityBenchmarkSeq += 1;
      this._sendMessage({
        type: "visibility-benchmark-probe",
        seq: this._visibilityBenchmarkSeq,
        hostSentAtMs: Date.now(),
        retainContextWhenHidden: this._retainContextWhenHidden,
      });
    } catch {

    }
  }

  private _recordVisibilityBenchmark(message: WebviewMessage): void {
    try {
      const hostReceivedAtMs = Date.now();
      const seq =
        typeof message.seq === "number" && Number.isFinite(message.seq)
          ? Math.max(0, Math.floor(message.seq))
          : 0;
      const hostSentAtMs =
        typeof message.hostSentAtMs === "number" &&
        Number.isFinite(message.hostSentAtMs)
          ? message.hostSentAtMs
          : 0;
      const webviewReceivedAtMs =
        typeof message.webviewReceivedAtMs === "number" &&
        Number.isFinite(message.webviewReceivedAtMs)
          ? message.webviewReceivedAtMs
          : 0;
      const webviewPaintedAtMs =
        typeof message.webviewPaintedAtMs === "number" &&
        Number.isFinite(message.webviewPaintedAtMs)
          ? message.webviewPaintedAtMs
          : 0;
      const paintLatencyMs =
        typeof message.paintLatencyMs === "number" &&
        Number.isFinite(message.paintLatencyMs)
          ? message.paintLatencyMs
          : webviewPaintedAtMs && webviewReceivedAtMs
            ? webviewPaintedAtMs - webviewReceivedAtMs
            : null;
      const roundTripMs = hostSentAtMs ? hostReceivedAtMs - hostSentAtMs : null;
      const usedJSHeapSize =
        typeof message.usedJSHeapSize === "number" &&
        Number.isFinite(message.usedJSHeapSize)
          ? Math.max(0, Math.floor(message.usedJSHeapSize))
          : null;
      const totalJSHeapSize =
        typeof message.totalJSHeapSize === "number" &&
        Number.isFinite(message.totalJSHeapSize)
          ? Math.max(0, Math.floor(message.totalJSHeapSize))
          : null;
      const payload = {
        seq,
        retainContextWhenHidden: this._retainContextWhenHidden,
        hostSentAtMs,
        hostReceivedAtMs,
        webviewReceivedAtMs,
        webviewPaintedAtMs,
        roundTripMs,
        paintLatencyMs,
        usedJSHeapSize,
        totalJSHeapSize,
      };

      if (this._logger && typeof this._logger.event === "function") {
        this._logger.event("webview.visibility_benchmark", payload, {
          level: "debug",
        });
      } else if (this._logger && typeof this._logger.debug === "function") {
        this._logger.debug(
          `webview.visibility_benchmark ${JSON.stringify(payload)}`,
        );
      }

      const outputPath =
        typeof process !== "undefined" &&
        process &&
        process.env &&
        process.env.AIIA_WEBVIEW_BENCH_OUTPUT
          ? String(process.env.AIIA_WEBVIEW_BENCH_OUTPUT)
          : "";
      if (outputPath) {
        fs.appendFileSync(outputPath, JSON.stringify(payload) + "\n", "utf8");
      }
    } catch {

    }
  }

  dispose(): void {
    try {
      this._webviewReady = false;
      if (this._webviewReadyTimer) {
        clearTimeout(this._webviewReadyTimer);
        this._webviewReadyTimer = null;
      }
    } catch {

    }
    try {
      this._pendingMessages = [];
    } catch {

    }
    try {
      this._abortPrefetchServerLanguage();
    } catch {

    }

    try {
      for (const d of this._disposables) {
        try {
          d.dispose();
        } catch {

        }
      }
    } finally {
      this._disposables = [];
    }

    try {
      if (this._onVisibilityChanged) {
        this._onVisibilityChanged(false);
      }
    } catch {

    }

    this._view = null;
    this._lastServerStatus = null;
  }

  private _armWebviewReadyTimer(reason?: string): void {
    if (this._webviewReadyTimer) {
      clearTimeout(this._webviewReadyTimer);
    }
    this._webviewReadyTimer = setTimeout(() => {
      this._webviewReadyTimer = null;
      if (this._webviewReady) return;
      if (this._view && this._view.visible === false) return;
      const fields: Record<string, unknown> = {
        timeoutMs: WEBVIEW_READY_TIMEOUT_MS,
        webviewReady: false,
      };
      if (reason) fields.reason = reason;
      try {
        this._logger.event("webview.ready_timeout", fields, {
          level: "warn",
          message: vscode.l10n.t(
            "Webview not ready: script may not have executed (CSP / injection / HTML structure broken)",
          ),
        });
      } catch {

      }
    }, WEBVIEW_READY_TIMEOUT_MS);
  }

  async resolveWebviewView(webviewView: vscode.WebviewView): Promise<void> {

    await Promise.all([this._preloadResources(), this._refreshWebviewServerUrl()]);
    this._prefetchServerLanguage().catch(() => {

    });
    this._view = webviewView;
    // Whatever is still queued was meant for an earlier view: this one starts with nothing. Emptied here,
    // before anything can be queued for the new view (the visibility callback below does that).
    this._pendingMessages = [];

    webviewView.webview.options = {
      enableScripts: true,
      localResourceRoots: [this._extensionUri],
    };

    webviewView.onDidChangeVisibility(() => {
      try {
        if (this._logger && typeof this._logger.event === "function") {
          this._logger.event(
            "webview.visibility",
            { visible: !!webviewView.visible },
            { level: "debug" },
          );
        } else {
          this._log(
            vscode.l10n.t(
              "[event] Webview visibility changed: visible={0}",
              String(!!webviewView.visible),
            ),
          );
        }
      } catch {
        this._log(
          vscode.l10n.t(
            "[event] Webview visibility changed: visible={0}",
            String(!!webviewView.visible),
          ),
        );
      }
      if (this._onVisibilityChanged) {
        this._onVisibilityChanged(!!webviewView.visible);
      }
      if (webviewView.visible) {
        this._armWebviewReadyTimer("shown");
        this._sendMessage({ type: "refresh" });
        this._sendWindowFocus();

        this._sendMessage({ type: "force-repaint" });
        this._sendVisibilityBenchmarkProbe();

        const PENDING_NOTIFY_DEEPLINK_FRESH_MS = 120 * 1000;
        if (
          this._pendingNotifiedTaskId &&
          Date.now() - this._pendingNotifiedTaskAtMs <=
            PENDING_NOTIFY_DEEPLINK_FRESH_MS
        ) {
          this._sendMessage({
            type: "switchToTask",
            taskId: this._pendingNotifiedTaskId,
          });
        }
        this._pendingNotifiedTaskId = "";
        this._pendingNotifiedTaskAtMs = 0;
      }
    });

    webviewView.onDidDispose(() => {
      try {
        if (this._logger && typeof this._logger.event === "function") {
          this._logger.event("webview.disposed", {}, { level: "info" });
        } else {
          this._log(vscode.l10n.t("[event] Webview disposed"));
        }
      } catch {
        this._log(vscode.l10n.t("[event] Webview disposed"));
      }
      if (this._onVisibilityChanged) {
        this._onVisibilityChanged(false);
      }

      try {
        this._webviewReady = false;
        // What was queued for a page that is gone is not for the next one.
        this._pendingMessages = [];
        if (this._webviewReadyTimer) {
          clearTimeout(this._webviewReadyTimer);
          this._webviewReadyTimer = null;
        }
        this._abortPrefetchServerLanguage();
      } catch {

      }

      try {
        for (const d of this._disposables) {
          try {
            d.dispose();
          } catch {

          }
        }
      } finally {
        this._disposables = [];
      }

      this._view = null;
      this._lastServerStatus = null;
    });

    if (this._onVisibilityChanged) {
      this._onVisibilityChanged(!!webviewView.visible);
    }

    const html = this._getHtmlContent(webviewView.webview);

    webviewView.webview.html = html;

    try {
      const scriptCount = (html.match(/<script\b/gi) || []).length;
      if (this._logger && typeof this._logger.debug === "function") {
        this._logger.debug(
          vscode.l10n.t(
            "Webview HTML script tag count: {0}",
            String(scriptCount),
          ),
        );
      }
    } catch {

    }

    this._webviewReady = false;
    this._armWebviewReadyTimer();

    webviewView.webview.onDidReceiveMessage(
      (message: WebviewMessage) => {
        this._handleMessage(message);
      },
      null,
      this._disposables,
    );

    try {
      if (this._logger && typeof this._logger.debug === "function") {
        this._logger.debug(
          vscode.l10n.t("Webview page created; waiting for its script"),
        );
      }
    } catch {

    }
  }

  updateServerUrl(serverUrl: string): void {
    this._serverUrl = serverUrl;
    this._webviewServerUrl = this._normalizeWebviewServerUrl(serverUrl);
    this._notificationConfig = null;
    this._notificationConfigFetchedAt = 0;
    this._notificationConfigFetchPromise = null;
    this._cachedServerLang = null;
    this._abortPrefetchServerLanguage();
    if (this._view && this._view.webview) {
      try {
        this._webviewReady = false;
        if (this._webviewReadyTimer) {
          clearTimeout(this._webviewReadyTimer);
          this._webviewReadyTimer = null;
        }
        this._pendingMessages = [];
      } catch {

      }

      const view = this._view;

      this._prefetchServerLanguage().catch(() => {

      });
      Promise.all([this._preloadResources(), this._refreshWebviewServerUrl()])
        .catch(() => {})
        .finally(() => {

          if (this._view !== view) return;
          if (view.webview)
            view.webview.html = this._getHtmlContent(view.webview);
          this._armWebviewReadyTimer("serverUrl_changed");
        });
    }
  }

  _handleMessage(message: WebviewMessage): void {
    switch (message.type) {
      case "log":
        try {
          const levelRaw =
            message && message.level ? String(message.level) : "debug";
          const level = levelRaw.toLowerCase();
          const text =
            message && message.message ? String(message.message) : "";
          if (!text) break;

          if (
            level === "error" &&
            this._logger &&
            typeof this._logger.error === "function"
          ) {
            this._logger.error(text);
          } else if (
            (level === "warn" || level === "warning") &&
            this._logger &&
            typeof this._logger.warn === "function"
          ) {
            this._logger.warn(text);
          } else if (
            level === "info" &&
            this._logger &&
            typeof this._logger.info === "function"
          ) {
            this._logger.info(text);
          } else if (this._logger && typeof this._logger.debug === "function") {
            this._logger.debug(text);
          }
        } catch {

        }
        break;
      case "error":
        try {
          if (this._logger && typeof this._logger.error === "function") {
            this._logger.error(String(message.message));
          } else {
            this._log(vscode.l10n.t("[error] {0}", String(message.message)));
          }
        } catch {

        }
        break;
      case "ready":
        this._webviewReady = true;
        if (this._webviewReadyTimer) {
          clearTimeout(this._webviewReadyTimer);
          this._webviewReadyTimer = null;
        }
        try {
          this._flushPendingMessages();
        } catch {

        }
        this._sendMessage({ type: "restoreImages", images: this._keptImages });
        this._sendWindowFocus();
        try {
          if (this._logger && typeof this._logger.event === "function") {
            this._logger.event(
              "webview.ready",
              { ready: true },
              { level: "info" },
            );
          } else {
            this._log(vscode.l10n.t("Webview script ready"));
          }
        } catch {
          this._log(vscode.l10n.t("Webview script ready"));
        }
        break;
      case "keepImages":
        this._keptImages = keptImagesFrom(message.images);
        break;
      case "tasksStats":
        try {
          const connected = !!(message && message.connected);
          const active =
            message &&
            typeof message.active === "number" &&
            Number.isFinite(message.active)
              ? Math.max(0, Math.floor(message.active))
              : 0;
          const pending =
            message &&
            typeof message.pending === "number" &&
            Number.isFinite(message.pending)
              ? Math.max(0, Math.floor(message.pending))
              : 0;
          const total =
            message &&
            typeof message.total === "number" &&
            Number.isFinite(message.total)
              ? Math.max(0, Math.floor(message.total))
              : active + pending;

          if (this._onTasksStatsChanged) {
            this._onTasksStatsChanged({ connected, active, pending, total });
          }
        } catch {

        }
        break;
      case "serverStatus":
        try {
          const connected = !!(message && message.connected);
          if (connected !== this._lastServerStatus) {
            const prev = this._lastServerStatus;
            this._lastServerStatus = connected;
            if (connected) {
              this._hasEverConnected = true;
              if (this._logger && typeof this._logger.event === "function") {
                this._logger.event(
                  "webview.server_status",
                  { connected: true, prev: prev === null ? "null" : prev },
                  { level: prev === false ? "info" : "debug" },
                );
              } else {
                this._log(
                  vscode.l10n.t("[event] Webview server status: connected"),
                );
              }
            } else if (this._hasEverConnected) {
              if (this._logger && typeof this._logger.event === "function") {
                this._logger.event(
                  "webview.server_status",
                  { connected: false, prev: prev === null ? "null" : prev },
                  { level: "warn" },
                );
              } else if (
                this._logger &&
                typeof this._logger.warn === "function"
              ) {
                this._logger.warn(
                  vscode.l10n.t("[event] Webview server status: disconnected"),
                );
              } else {
                this._log(
                  vscode.l10n.t("[event] Webview server status: disconnected"),
                );
              }
            } else if (
              this._logger &&
              typeof this._logger.debug === "function"
            ) {
              if (typeof this._logger.event === "function") {
                this._logger.event(
                  "webview.server_status",
                  { connected: false, prev: prev === null ? "null" : prev },
                  { level: "debug" },
                );
              } else {
                this._logger.debug(
                  vscode.l10n.t("[event] Webview server status: disconnected"),
                );
              }
            }
          }
        } catch {

        }
        break;
      case "notify":
        this._handleNotify(message);
        break;
      case "notificationSettingsChanged":
        this._notificationConfig = null;
        this._notificationConfigFetchedAt = 0;
        break;
      case "showInfo":
        this._dispatchNotificationEvent({
          title: "AI Intervention Agent",
          message: message && message.message ? String(message.message) : "",
          trigger: "immediate",
          types: [NotificationType.VSCODE],
          metadata: {
            presentation: "statusBar",
            severity: "info",
            timeoutMs: 3000,
          },
          source: "webview",
          dedupeKey:
            message && message.message
              ? `status:${String(message.message).slice(0, 200)}`
              : "",
        });
        break;
      case "requestClipboardText":
        this._handleRequestClipboardText(message);
        break;
      case "openExternal":
        this._handleOpenExternal(message);
        break;
      case "openConfigFile":
        this._handleOpenConfigFile(message);
        break;
      case "langDetected":
        try {
          const lang =
            message &&
            typeof (message as Record<string, unknown>).language === "string"
              ? String((message as Record<string, unknown>).language)
              : "";
          if (lang === "auto") {
            this._cachedServerLang = null;
            this._log(
              vscode.l10n.t(
                "[i18n] Client detected language: {0}",
                String(lang),
              ),
            );
            if (this._onLanguageChanged) {
              try {
                this._onLanguageChanged(lang);
              } catch {

              }
            }
          } else if (lang && lang !== this._cachedServerLang) {
            this._cachedServerLang = lang;
            this._log(
              vscode.l10n.t(
                "[i18n] Client detected language: {0}",
                String(lang),
              ),
            );
            if (this._onLanguageChanged) {
              try {
                this._onLanguageChanged(lang);
              } catch {

              }
            }

          }
        } catch {

        }
        break;
      case "visibilityBenchmarkResult":
        this._recordVisibilityBenchmark(message);
        break;
      default:
        break;
    }
  }

  _dispatchNotificationEvent(rawEvent: Record<string, unknown>): void {
    try {
      if (
        !this._notificationCenter ||
        typeof this._notificationCenter.dispatch !== "function"
      )
        return;
      const event = this._resolveNotificationDelivery(rawEvent);
      try {
        this._armRevealPanelOnNextFocus(event);
      } catch {

      }
      Promise.resolve()
        .then(() => this._notificationCenter.dispatch(event))
        .then((result) => {
          this._toastWhenTheBannerFailed(rawEvent, event, result);
          try {
            if (
              !this._notificationLogger ||
              typeof this._notificationLogger.event !== "function"
            )
              return;
            const evt =
              result && result.event
                ? (result.event as unknown as Record<string, unknown>)
                : event;
            const types =
              evt && Array.isArray(evt.types)
                ? (evt.types as unknown[]).map((t) => String(t))
                : [];
            const delivered =
              result && result.delivered ? result.delivered : {};
            const skipped = !!(result && result.skipped);
            const reason = result && result.reason ? String(result.reason) : "";
            const eventId = evt && evt.id ? String(evt.id) : "";
            this._notificationLogger.event(
              "notify.dispatch",
              {
                eventId,
                types,
                skipped,
                reason,
                delivered,
              },
              { level: "debug" },
            );
          } catch {

          }
        })
        .catch((e: unknown) => {
          try {
            if (
              !this._notificationLogger ||
              typeof this._notificationLogger.event !== "function"
            )
              return;
            const msg = e instanceof Error ? e.message : String(e);
            this._notificationLogger.event(
              "notify.dispatch_failed",
              { error: msg },
              { level: "warn" },
            );
          } catch {

          }
        });
    } catch {

    }
  }

  _nativeNotificationsAvailable(): boolean {
    return process.platform === "darwin";
  }

  /**
   * New-task and test notifications ask for `presentation: "auto"`; only the host knows the platform,
   * so only the host can say what the in-editor part should look like:
   *  - the macOS banner will be shown (it is switched on and this host runs on macOS): the in-editor
   *    part stays the quiet status-bar message, the banner is what the user is meant to notice;
   *  - otherwise the in-editor part is all the user gets, so it is a real VS Code notification (a
   *    toast), not a three-second status-bar message that is easy to miss. On a host that is not
   *    macOS, `macos_native` is also taken out of the list, because it cannot be delivered from there.
   */
  _resolveNotificationDelivery(
    event: Record<string, unknown>,
  ): Record<string, unknown> {
    try {
      const md =
        event && event.metadata && typeof event.metadata === "object"
          ? (event.metadata as Record<string, unknown>)
          : null;
      if (!md || md.presentation !== "auto") return event;
      const types = Array.isArray(event.types)
        ? (event.types as unknown[]).map((t) => String(t))
        : [];
      const native =
        types.includes(NotificationType.MACOS_NATIVE) &&
        this._nativeNotificationsAvailable();
      return {
        ...event,
        types: native
          ? types
          : types.filter((t) => t !== NotificationType.MACOS_NATIVE),
        metadata: { ...md, presentation: native ? "statusBar" : "toast" },
      };
    } catch {
      return event;
    }
  }

  /**
   * `_resolveNotificationDelivery` left the in-editor part a quiet status-bar message because
   * the macOS banner was going to be shown. When the banner could not be shown, that message is all
   * the user got, so the notification goes out once more, as a toast.
   */
  _toastWhenTheBannerFailed(
    rawEvent: Record<string, unknown>,
    event: Record<string, unknown>,
    result: { delivered?: Record<string, boolean>; skipped?: boolean } | null,
  ): void {
    try {
      const rawMd =
        rawEvent && rawEvent.metadata && typeof rawEvent.metadata === "object"
          ? (rawEvent.metadata as Record<string, unknown>)
          : null;
      const md =
        event && event.metadata && typeof event.metadata === "object"
          ? (event.metadata as Record<string, unknown>)
          : null;
      if (!rawMd || rawMd.presentation !== "auto") return;
      if (!md || md.presentation !== "statusBar") return;
      if (!result || result.skipped || !result.delivered) return;
      if (result.delivered[NotificationType.MACOS_NATIVE] !== false) return;
      const toast: Record<string, unknown> = {
        ...event,
        types: [NotificationType.VSCODE],
        metadata: { ...md, presentation: "toast" },
      };
      delete toast.id;
      if (typeof event.dedupeKey === "string" && event.dedupeKey) {
        toast.dedupeKey = event.dedupeKey + ":no-banner";
      }
      Promise.resolve()
        .then(() => this._notificationCenter.dispatch(toast))
        .catch(() => {});
    } catch {

    }
  }

  _armRevealPanelOnNextFocus(event: Record<string, unknown>): void {
    try {
      const evt =
        event && typeof event === "object"
          ? event
          : ({} as Record<string, unknown>);
      const types =
        evt && Array.isArray(evt.types)
          ? (evt.types as unknown[]).map((t) => String(t))
          : [];
      if (!types.includes(NotificationType.MACOS_NATIVE)) return;

      const md =
        evt && evt.metadata && typeof evt.metadata === "object"
          ? (evt.metadata as Record<string, unknown>)
          : {};
      const isTest = !!(md && md.isTest);
      const kind = md && md.kind ? String(md.kind) : "";
      if (isTest) return;
      if (kind !== "new_tasks") return;

      const focused = !!(
        vscode &&
        vscode.window &&
        vscode.window.state &&
        vscode.window.state.focused
      );
      if (focused) return;

      this._revealPanelUntilMs = Date.now() + 30000;
    } catch {

    }
  }

  async onWindowFocusChanged(focused: boolean): Promise<void> {
    this._sendWindowFocus(focused);
    try {
      if (!focused) return;
      const until =
        typeof this._revealPanelUntilMs === "number"
          ? this._revealPanelUntilMs
          : 0;
      if (!until || Date.now() > until) return;
      this._revealPanelUntilMs = 0;
      await vscode.commands.executeCommand("ai-intervention-agent.openPanel");
    } catch {

    }
  }

  _handleNotify(message: WebviewMessage): void {
    const event =
      message && message.event
        ? (message.event as Record<string, unknown>)
        : null;
    if (!event) return;
    try {
      if (this._logger && typeof this._logger.debug === "function") {
        const dk = event.dedupeKey ? String(event.dedupeKey) : "";
        const src = event.source ? String(event.source) : "webview";
        this._logger.debug(`_handleNotify: source=${src} dedupeKey=${dk}`);
      }
    } catch {

    }
    this._dispatchNotificationEvent(event);
    try {
      const md =
        event && event.metadata && typeof event.metadata === "object"
          ? (event.metadata as Record<string, unknown>)
          : {};
      if (
        md.kind === "new_tasks" &&
        Array.isArray(md.taskIds) &&
        this._onNewTaskIdsFromWebview
      ) {
        this._onNewTaskIdsFromWebview(md.taskIds as string[]);
      }
    } catch {

    }
  }

  _handleRequestClipboardText(message: WebviewMessage): void {
    const requestId =
      message && message.requestId ? String(message.requestId) : "";
    Promise.resolve()
      .then(() => vscode.env.clipboard.readText())
      .then((text) => {
        const clip = text ? String(text) : "";
        if (!clip.trim()) {
          this._sendMessage({
            type: "clipboardText",
            success: false,
            requestId,
            error: vscode.l10n.t("Clipboard is empty. Copy some code first."),
          });
          return;
        }

        this._sendMessage({
          type: "clipboardText",
          success: true,
          requestId,
          text: clip,
        });
      })
      .catch((e: unknown) => {
        this._sendMessage({
          type: "clipboardText",
          success: false,
          requestId,
          error: e instanceof Error ? e.message : String(e),
        });
      });
  }

  _handleOpenExternal(message: WebviewMessage): void {
    try {
      const rawUrl = message && (message as Record<string, unknown>).url;
      const url = typeof rawUrl === "string" ? rawUrl.trim() : "";
      if (!url) return;

      if (!/^(?:https?|mailto):/i.test(url)) {
        try {
          if (this._logger && typeof this._logger.warn === "function") {
            this._logger.warn(
              `Refused openExternal for non-http(s)/mailto URL: ${url.slice(0, 120)}`,
            );
          }
        } catch {

        }
        return;
      }

      let parsed: vscode.Uri;
      try {
        parsed = vscode.Uri.parse(url, true);
      } catch {
        try {
          if (this._logger && typeof this._logger.warn === "function") {
            this._logger.warn(
              `Refused openExternal for a URL that cannot be parsed: ${url.slice(0, 120)}`,
            );
          }
        } catch {

        }
        return;
      }

      void Promise.resolve(vscode.env.openExternal(parsed)).catch((e) => {
        try {
          if (this._logger && typeof this._logger.warn === "function") {
            this._logger.warn(
              `vscode.env.openExternal failed: ${e instanceof Error ? e.message : String(e)}`,
            );
          }
        } catch {

        }
      });
    } catch {

    }
  }

  _handleOpenConfigFile(message: WebviewMessage): void {
    try {
      const rawPath = message && (message as Record<string, unknown>).path;
      const filePath = typeof rawPath === "string" ? rawPath.trim() : "";

      const isAbsolute =
        filePath.startsWith("/") || /^[a-zA-Z]:[\\/]/.test(filePath);
      if (!filePath || !isAbsolute) {
        try {
          if (this._logger && typeof this._logger.warn === "function") {
            this._logger.warn(
              `Refused openConfigFile for non-absolute path: ${filePath.slice(0, 120)}`,
            );
          }
        } catch {

        }
        return;
      }
      const uri = vscode.Uri.file(filePath);
      void Promise.resolve(
        vscode.window.showTextDocument(uri, { preview: false }),
      ).catch((e) => {
        try {
          if (this._logger && typeof this._logger.warn === "function") {
            this._logger.warn(
              `showTextDocument failed for config file: ${e instanceof Error ? e.message : String(e)}`,
            );
          }
        } catch {

        }
        void vscode.window.showErrorMessage(
          vscode.l10n.t("Could not open the config file: {0}", filePath),
        );
      });
    } catch {

    }
  }

  _sendMessage(message: WebviewMessage): void {
    if (!this._view || !this._view.webview) return;

    if (!this._webviewReady) {
      try {
        this._pendingMessages.push(message);
        if (this._pendingMessages.length > this._pendingMessageLimit) {
          this._pendingMessages.splice(
            0,
            this._pendingMessages.length - this._pendingMessageLimit,
          );
        }
      } catch {

      }
      return;
    }

    this._postMessage(message);
  }

  _windowIsFocused(): boolean {
    try {
      return vscode.window.state.focused !== false;
    } catch {
      return true;
    }
  }

  // A webview cannot see the window: its own focus and blur follow the element that has the focus (the editor, the
  // panel), not the VS Code window, so the page is told whether the window is in front and pauses what only decorates
  // while it is not. Without an argument: how things stand right now.
  _sendWindowFocus(focused: boolean = this._windowIsFocused()): void {
    this._sendMessage({ type: "window-focus", focused: focused });
  }

  _postMessage(message: WebviewMessage): void {
    try {
      if (
        this._view &&
        this._view.webview &&
        typeof this._view.webview.postMessage === "function"
      ) {
        this._view.webview.postMessage(message);
      }
    } catch {

    }
  }

  _flushPendingMessages(): void {
    if (!this._webviewReady) return;
    if (!this._pendingMessages || this._pendingMessages.length === 0) return;
    const batch = this._pendingMessages.slice(0);
    this._pendingMessages = [];
    for (const msg of batch) {
      this._postMessage(msg);
    }
  }

  async _fetchNotificationConfig(
    force?: boolean,
  ): Promise<NotificationConfig | null> {
    const now = Date.now();
    if (
      !force &&
      this._notificationConfig &&
      now - this._notificationConfigFetchedAt < NOTIFICATION_CONFIG_TTL_MS
    ) {
      return this._notificationConfig;
    }
    if (this._notificationConfigFetchPromise)
      return this._notificationConfigFetchPromise;

    const requestServerUrl = this._serverUrl;
    let fetchPromise: Promise<NotificationConfig | null> | null = null;
    fetchPromise = (async (): Promise<NotificationConfig | null> => {
      let timeoutId: ReturnType<typeof setTimeout> | null = null;
      try {
        const controller =
          typeof AbortController !== "undefined" ? new AbortController() : null;
        timeoutId = controller
          ? setTimeout(() => {
              try {
                controller.abort();
              } catch {

              }
            }, 2500)
          : null;
        const resp = await fetch(
          `${requestServerUrl}/api/get-notification-config`,
          {
            signal: controller ? controller.signal : undefined,
            headers: {
              Accept: "application/json",
              "Cache-Control": "no-cache",
            },
          } as RequestInit,
        );
        if (timeoutId) {
          clearTimeout(timeoutId);
          timeoutId = null;
        }
        if (!resp.ok) {
          discardResponseBody(resp);
          return this._notificationConfig;
        }
        const data = (await resp.json()) as Record<string, unknown>;
        const config = data.config as Record<string, unknown> | undefined;
        if (this._serverUrl !== requestServerUrl) {
          return this._notificationConfig;
        }
        if (data && data.status === "success" && config) {
          this._notificationConfig = {
            enabled: config.enabled !== false,
            macosNativeEnabled: config.macos_native_enabled !== false,
          };
          this._notificationConfigFetchedAt = Date.now();
        }
        return this._notificationConfig;
      } catch {
        return this._notificationConfig;
      } finally {
        if (timeoutId) {
          clearTimeout(timeoutId);
        }
        if (this._notificationConfigFetchPromise === fetchPromise) {
          this._notificationConfigFetchPromise = null;
        }
      }
    })();
    this._notificationConfigFetchPromise = fetchPromise;
    return fetchPromise;
  }

  private _localeData(lang: string): Record<string, unknown> | null {
    if (!this._cachedLocales[lang]) {
      try {
        const text = safeReadTextFile(
          vscode.Uri.joinPath(this._extensionUri, "locales", lang + ".json"),
        );
        if (text) {
          this._cachedLocales[lang] = JSON.parse(text) as Record<
            string,
            unknown
          >;
        }
      } catch {

      }
    }
    return this._cachedLocales[lang] || null;
  }

  private _displayLanguage(): string {
    try {
      return vscode.env.language || "";
    } catch {
      return "";
    }
  }

  private _localizedText(key: I18nKey, params: MessageParams = {}): string {
    const lang = resolveUiLang(this._cachedServerLang, this._displayLanguage());
    for (const candidate of lang === "en" ? ["en"] : [lang, "en"]) {
      const template = lookupMessage(this._localeData(candidate), key);
      if (template !== null) return formatMessage(template, params, candidate);
    }
    return key;
  }

  async dispatchNewTaskNotification(taskData: TaskData[]): Promise<void> {
    try {
      const items: TaskData[] = [];
      const ids: string[] = [];
      if (Array.isArray(taskData)) {
        for (const item of taskData) {
          if (!item) continue;
          items.push(item);
          const taskId = item.id || "";
          if (taskId) {
            ids.push(taskId);
          }
        }
      }
      if (items.length === 0) return;
      if (ids.length === 0) return;

      try {
        if (this._logger && typeof this._logger.event === "function") {
          this._logger.event(
            "ext.dispatch_entry",
            {
              ids,
              hasCenter: !!this._notificationCenter,
              serverUrl: this._serverUrl ? "set" : "empty",
            },
            { level: "info" },
          );
        }
      } catch {

      }

      const config = await this._fetchNotificationConfig();
      const settings = config || { enabled: true, macosNativeEnabled: true };

      try {
        if (this._logger && typeof this._logger.event === "function") {
          this._logger.event(
            "ext.dispatch_config",
            {
              enabled: settings.enabled,
              macosNative: settings.macosNativeEnabled,
              configCached: !!config,
            },
            { level: "info" },
          );
        }
      } catch {

      }

      if (settings.enabled === false) {
        try {
          if (this._logger && typeof this._logger.debug === "function") {
            this._logger.debug("ext.new_task_notify: skipped (enabled=false)");
          }
        } catch {

        }
        return;
      }

      const summary = summarizeNewTask(items[0] && items[0].prompt);
      let msg: string;
      if (summary) {
        msg =
          ids.length === 1
            ? summary
            : summary +
              " " +
              this._localizedText("ui.notification.taskCountSuffix", {
                count: ids.length,
              });
      } else {
        msg =
          ids.length === 1
            ? this._localizedText("ui.notification.newTask", { id: ids[0] })
            : this._localizedText("ui.notification.newTasks", {
                count: ids.length,
              });
      }

      const types: string[] = [NotificationType.VSCODE];
      if (settings.macosNativeEnabled) {
        types.push(NotificationType.MACOS_NATIVE);
      }

      try {
        if (this._logger && typeof this._logger.event === "function") {
          this._logger.event(
            "ext.new_task_notify",
            {
              count: ids.length,
              types: types.join(","),
              macosNative: !!settings.macosNativeEnabled,
            },
            { level: "info" },
          );
        }
      } catch {

      }

      this._pendingNotifiedTaskId = ids[0] || "";
      this._pendingNotifiedTaskAtMs = Date.now();

      this._dispatchNotificationEvent({
        title: this._localizedText("ui.notification.title"),
        message: msg,
        trigger: "immediate",
        types: types,
        metadata: {
          presentation: "auto",
          severity: "info",
          timeoutMs: 3000,
          isTest: false,
          kind: "new_tasks",
          taskIds: ids,
          source: "extension",
        },
        source: "extension",
        dedupeKey: "new_tasks:" + ids.join("|"),
      });
    } catch (e: unknown) {
      try {
        if (this._logger && typeof this._logger.warn === "function") {
          this._logger.warn(
            "ext.new_task_notify failed: " +
              (e instanceof Error ? e.message : String(e)),
          );
        }
      } catch {

      }
    }
  }

  _getHtmlContent(webview: vscode.Webview): string {
    const serverUrl =
      this._webviewServerUrl ||
      this._normalizeWebviewServerUrl(this._serverUrl) ||
      "http://localhost:8080";
    const cspSource = webview.cspSource;
    const markedJsUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "marked.min.js"),
    );
    const prismBootstrapUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "prism-bootstrap.js"),
    );
    const prismJsUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "prism.min.js"),
    );
    const codeHighlightUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "code-highlight.js"),
    );
    const prismComponentsUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "prism-components"),
    );
    const prismCssUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "prism.min.css"),
    );
    const webviewCssUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "webview.css"),
    );
    const mathjaxScriptUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "mathjax", "tex-mml-svg.js"),
    );
    const webviewStateUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "webview-state.js"),
    );
    const webviewHelpersUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "webview-helpers.js"),
    );
    const webviewUiUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "webview-ui.js"),
    );
    const slashCommandsUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "slash-commands.js"),
    );
    const activityIconUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "activity-icon.svg"),
    );
    const stripMarkdownUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "strip-markdown.js"),
    );
    const webviewNotifyCoreUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "webview-notify-core.js"),
    );
    const webviewSettingsUiUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "webview-settings-ui.js"),
    );
    const i18nJsUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "i18n.js"),
    );

    const triStatePanelJsUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "tri-state-panel.js"),
    );
    const triStatePanelLoaderUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "tri-state-panel-loader.js"),
    );
    const triStatePanelBootstrapUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "tri-state-panel-bootstrap.js"),
    );

    const extensionVersion = this._extensionVersion;
    const githubUrl = EXT_GITHUB_URL || "";
    const lottieJsUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "lottie.min.js"),
    );
    const noContentLottieJsonUri = webview.asWebviewUri(
      vscode.Uri.joinPath(this._extensionUri, "lottie", "sprout.json"),
    );
    const noContentLottieJsonUris = NO_CONTENT_LOTTIE_FILES.map((name) =>
      webview.asWebviewUri(
        vscode.Uri.joinPath(this._extensionUri, "lottie", name),
      ),
    );
    const nonce = getNonce();

    const activityIconSvgText =
      this._cachedStaticAssets?.activityIconSvg ||
      safeReadTextFile(
        vscode.Uri.joinPath(this._extensionUri, "activity-icon.svg"),
      );
    const inlineNoContentFallbackSvgLiteral =
      safeStringForInlineScript(activityIconSvgText);

    const inlineNoContentLottieDataLiteral = "null";

    let i18nLang = "en";

    let pseudoLocaleEnabled = false;
    try {
      pseudoLocaleEnabled = Boolean(
        vscode.workspace
          .getConfiguration("ai-intervention-agent")
          .get<boolean>("i18n.pseudoLocale", false),
      );
    } catch {
      pseudoLocaleEnabled = false;
    }

    const vsLang = this._displayLanguage();
    const autoLang = normalizeUiLang(vsLang);

    if (pseudoLocaleEnabled) {
      i18nLang = "pseudo";
    } else {
      i18nLang = resolveUiLang(this._cachedServerLang, vsLang);
    }
    let i18nLocaleData: Record<string, unknown> | null =
      this._cachedLocales[i18nLang] || null;
    if (!i18nLocaleData) {
      try {
        const relPath =
          i18nLang === "pseudo"
            ? ["locales", "_pseudo", "pseudo.json"]
            : ["locales", i18nLang + ".json"];
        const localeText = safeReadTextFile(
          vscode.Uri.joinPath(this._extensionUri, ...relPath),
        );
        i18nLocaleData = localeText
          ? (JSON.parse(localeText) as Record<string, unknown>)
          : null;
      } catch {

      }
    }
    if (!i18nLocaleData) {
      i18nLocaleData = this._cachedLocales["en"] || null;
      if (!i18nLocaleData) {
        try {
          const fallbackText = safeReadTextFile(
            vscode.Uri.joinPath(this._extensionUri, "locales", "en.json"),
          );
          i18nLocaleData = fallbackText
            ? (JSON.parse(fallbackText) as Record<string, unknown>)
            : null;
        } catch {

        }
      }
      if (i18nLocaleData) i18nLang = "en";
    }
    const allLocales: Record<string, Record<string, unknown>> = {
      ...this._cachedLocales,
    };

    if (
      !allLocales["en"] ||
      !allLocales["zh-CN"] ||
      !allLocales["zh-TW"]
    ) {
      for (const loc of ["en", "zh-CN", "zh-TW"]) {
        if (allLocales[loc]) continue;
        try {
          const text = safeReadTextFile(
            vscode.Uri.joinPath(this._extensionUri, "locales", loc + ".json"),
          );
          if (text)
            allLocales[loc] = JSON.parse(text) as Record<string, unknown>;
        } catch {

        }
      }
    }

    if (pseudoLocaleEnabled && !allLocales["pseudo"]) {
      try {
        const text = safeReadTextFile(
          vscode.Uri.joinPath(
            this._extensionUri,
            "locales",
            "_pseudo",
            "pseudo.json",
          ),
        );
        if (text)
          allLocales["pseudo"] = JSON.parse(text) as Record<string, unknown>;
      } catch {

      }
    }

    const localeNames = Object.keys(allLocales).sort();
    let localeSignature = "";
    for (let i = 0; i < localeNames.length; i += 1) {
      const name = localeNames[i];
      if (i > 0) localeSignature += "|";
      localeSignature += `${name}:${Object.keys(allLocales[name] || {}).length}`;
    }
    let inlineAllLocalesLiteral: string;
    if (
      localeNames.length > 0 &&
      this._cachedInlineAllLocalesKey === localeSignature &&
      this._cachedInlineAllLocalesJson !== null
    ) {
      inlineAllLocalesLiteral = this._cachedInlineAllLocalesJson;
    } else if (localeNames.length === 0) {
      inlineAllLocalesLiteral = "null";
      this._cachedInlineAllLocalesJson = null;
      this._cachedInlineAllLocalesKey = null;
    } else {
      inlineAllLocalesLiteral = safeJsonForInlineScript(allLocales);
      this._cachedInlineAllLocalesJson = inlineAllLocalesLiteral;
      this._cachedInlineAllLocalesKey = localeSignature;
    }
    const inlineI18nLocaleLiteral = i18nLocaleData
      ? safeJsonForInlineScript(i18nLocaleData)
      : "null";
    const inlineI18nLangLiteral = safeStringForInlineScript(i18nLang);
    const inlineAutoLangLiteral = safeStringForInlineScript(autoLang);

    const tl = (
      key: string,
      params?: Record<string, string | number>,
    ): string => {
      if (!i18nLocaleData) return key;
      const parts = String(key).split(".");
      let node: unknown = i18nLocaleData;
      for (const p of parts) {
        if (!node || typeof node !== "object") return key;
        node = (node as Record<string, unknown>)[p];
      }
      if (typeof node !== "string") return key;
      if (!params) return node;
      return node.replace(/\{\{(\w+)\}\}/g, (match, name) =>
        Object.prototype.hasOwnProperty.call(params, name)
          ? String(params[name])
          : match,
      );
    };

    const htmlLang = i18nLang === "pseudo" ? "en-x-pseudo" : i18nLang;

    const rtlPrefixes = [
      "ar",
      "fa",
      "he",
      "iw",
      "ps",
      "ur",
      "yi",
      "ug",
      "ckb",
      "ku",
      "dv",
      "sd",
    ];
    const hostPlatform = String(process.platform).replace(/[^a-z0-9]/gi, "");
    const macosRowHidden = hostPlatform === "darwin" ? "" : " hidden";
    const htmlLangLower = htmlLang.toLowerCase();
    const htmlDir = rtlPrefixes.some(
      (p) => htmlLangLower === p || htmlLangLower.startsWith(p + "-"),
    )
      ? "rtl"
      : "ltr";

    return `<!DOCTYPE html>
<html lang="${htmlLang}" dir="${htmlDir}">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; connect-src ${serverUrl} ${cspSource} 'self'; style-src ${cspSource} 'nonce-${nonce}'; script-src 'nonce-${nonce}'; img-src data: ${serverUrl} ${cspSource}; font-src ${serverUrl} data: ${cspSource}; object-src 'none'; frame-src 'none';">
    <meta id="aiia-config" data-server-url="${serverUrl}" data-host-platform="${hostPlatform}" data-csp-nonce="${nonce}" data-lottie-lib-url="${lottieJsUri}" data-no-content-lottie-json-url="${noContentLottieJsonUri}" data-no-content-lottie-json-urls="${noContentLottieJsonUris.join(" ")}" data-no-content-fallback-svg-url="${activityIconUri}" data-mathjax-script-url="${mathjaxScriptUri}" data-marked-js-url="${markedJsUri}" data-prism-js-url="${prismJsUri}" data-code-highlight-js-url="${codeHighlightUri}" data-prism-components-url="${prismComponentsUri}" data-strip-markdown-js-url="${stripMarkdownUri}" data-notify-core-js-url="${webviewNotifyCoreUri}" data-settings-ui-js-url="${webviewSettingsUiUri}">
    <script nonce="${nonce}">window.__AIIA_NO_CONTENT_FALLBACK_SVG=${inlineNoContentFallbackSvgLiteral};window.__AIIA_NO_CONTENT_LOTTIE_DATA=${inlineNoContentLottieDataLiteral};window.__AIIA_I18N_LANG=${inlineI18nLangLiteral};window.__AIIA_I18N_AUTO_LANG=${inlineAutoLangLiteral};window.__AIIA_I18N_LOCALE=${inlineI18nLocaleLiteral};window.__AIIA_I18N_ALL_LOCALES=${inlineAllLocalesLiteral};</script>
    <title>AI Intervention Agent</title>
    <link rel="stylesheet" href="${prismCssUri}">
    <link rel="stylesheet" href="${webviewCssUri}">
</head>
<body>
    <div id="aiiaBootSkeleton" class="aiia-boot-skeleton" role="presentation" aria-hidden="true">
        <div class="aiia-boot-skeleton__bar aiia-boot-skeleton__bar--title"></div>
        <div class="aiia-boot-skeleton__bar"></div>
        <div class="aiia-boot-skeleton__bar"></div>
        <div class="aiia-boot-skeleton__bar aiia-boot-skeleton__bar--short"></div>
        <div class="aiia-boot-skeleton__spacer"></div>
        <div class="aiia-boot-skeleton__bar aiia-boot-skeleton__bar--button"></div>
    </div>

    <div class="container">
        <div class="tabs-container hidden" id="tasksTabsContainer">
            <div class="status-indicator">
                <div class="breathing-light" id="statusLight" title="${tl("ui.status.serverStatus")}" data-i18n-title="ui.status.serverStatus"></div>
            </div>
            <div class="tabs-scroll" id="tasksTabsScroll" role="tablist"></div>
            <button class="settings-btn" id="settingsBtn" title="${tl("ui.settingsBtn")}" aria-label="${tl("ui.settingsBtn")}" data-i18n-title="ui.settingsBtn" data-i18n-aria-label="ui.settingsBtn">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
                    <circle cx="12" cy="12" r="3"></circle>
                    <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06A1.65 1.65 0 0 0 9 4.6a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82 1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z"></path>
                </svg>
            </button>
        </div>

        <div
            id="aiia-tri-state-panel"
            class="aiia-tri-state-panel"
            data-state="ready"
            data-error-mode="unknown"
            data-empty-mode="default"
            role="status"
            aria-live="polite"
            aria-busy="false"
        >
            <div class="aiia-tsp-branch" data-tsp-branch="skeleton">
                <span class="aiia-tsp-skeleton-placeholder" aria-hidden="true"></span>
                <span class="aiia-tsp-skeleton-placeholder" aria-hidden="true"></span>
            </div>
            <div class="aiia-tsp-branch" data-tsp-branch="loading">
                <h2 class="aiia-tsp-title" data-i18n="aiia.state.loading.title">${tl("aiia.state.loading.title")}</h2>
                <p class="aiia-tsp-message" data-i18n="aiia.state.loading.message">${tl("aiia.state.loading.message")}</p>
            </div>
            <div class="aiia-tsp-branch" data-tsp-branch="empty">
                <h2 class="aiia-tsp-title" data-i18n="aiia.state.empty.title">${tl("aiia.state.empty.title")}</h2>
                <p class="aiia-tsp-empty-detail" data-tsp-empty-detail="default" data-i18n="aiia.state.empty.message.default">${tl("aiia.state.empty.message.default")}</p>
                <p class="aiia-tsp-empty-detail" data-tsp-empty-detail="filtered" data-i18n="aiia.state.empty.message.filtered">${tl("aiia.state.empty.message.filtered")}</p>
            </div>
            <div class="aiia-tsp-branch" data-tsp-branch="error">
                <h2 class="aiia-tsp-title" data-i18n="aiia.state.error.title">${tl("aiia.state.error.title")}</h2>
                <p class="aiia-tsp-error-detail" data-tsp-error-detail="network" data-i18n="aiia.state.error.message.network">${tl("aiia.state.error.message.network")}</p>
                <p class="aiia-tsp-error-detail" data-tsp-error-detail="server_500" data-i18n="aiia.state.error.message.server_500">${tl("aiia.state.error.message.server_500")}</p>
                <p class="aiia-tsp-error-detail" data-tsp-error-detail="timeout" data-i18n="aiia.state.error.message.timeout">${tl("aiia.state.error.message.timeout")}</p>
                <p class="aiia-tsp-error-detail" data-tsp-error-detail="unknown" data-i18n="aiia.state.error.message.unknown">${tl("aiia.state.error.message.unknown")}</p>
                <div class="aiia-tsp-actions">
                    <button type="button" class="aiia-tsp-action" data-tsp-action="retry" data-i18n="aiia.state.error.action.retry">${tl("aiia.state.error.action.retry")}</button>
                    <button type="button" class="aiia-tsp-action" data-tsp-action="open_log" data-i18n="aiia.state.error.action.open_log">${tl("aiia.state.error.action.open_log")}</button>
                    <button type="button" class="aiia-tsp-action" data-tsp-action="copy_diagnostics" data-i18n="aiia.state.error.action.copy_diagnostics">${tl("aiia.state.error.action.copy_diagnostics")}</button>
                </div>
            </div>
        </div>

        <div class="content" id="mainContent">
            <div class="loading hidden" id="loadingState">
                <div class="spinner"></div>
                <div data-i18n="ui.connecting">${tl("ui.connecting")}</div>
            </div>

            <div class="no-content" id="noContentState">
                <button class="settings-btn no-content-settings-btn" id="settingsBtnNoContent" title="${tl("ui.settingsBtn")}" aria-label="${tl("ui.settingsBtn")}" data-i18n-title="ui.settingsBtn" data-i18n-aria-label="ui.settingsBtn">
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
                        <circle cx="12" cy="12" r="3"></circle>
                        <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06A1.65 1.65 0 0 0 9 4.6a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82 1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z"></path>
                    </svg>
                </button>
                <div class="no-content-icon" id="hourglass-lottie" aria-hidden="true">\ud83c\udf31</div>
                <div class="title" data-i18n="ui.noContent.title">${tl("ui.noContent.title")}</div>
                <div class="status-indicator-standalone">
                    <div class="breathing-light" id="statusLightStandalone" title="${tl("ui.status.serverStatus")}" data-i18n-title="ui.status.serverStatus"></div>
                    <span id="statusTextStandalone" data-i18n="ui.noContent.connecting">${tl("ui.noContent.connecting")}</span>
                </div>
                <div class="no-content-progress" id="noContentProgress" aria-hidden="true">
                    <span class="no-content-progress-dot"></span>
                    <span class="no-content-progress-dot"></span>
                    <span class="no-content-progress-dot"></span>
                </div>
            </div>

            <div class="feedback-form hidden" id="feedbackForm">
                <div class="scrollable-content">
                    <div class="markdown-content" id="markdownContent"></div>
                </div>

                <div class="options-dock hidden" id="optionsSection">
                    <div class="options-resize-handle" id="optionsResizeHandle" role="separator" aria-orientation="horizontal" aria-controls="optionsContainer" tabindex="0" title="${tl("ui.form.optionsResizeHint")}" aria-label="${tl("ui.form.optionsResize")}" data-i18n-title="ui.form.optionsResizeHint" data-i18n-aria-label="ui.form.optionsResize"></div>
                    <div class="options-head">
                        <div class="form-label" data-i18n="ui.form.optionsLabel">${tl("ui.form.optionsLabel")}</div>
                        <button type="button" class="options-pin-btn" id="optionsPinBtn" aria-pressed="true" title="${tl("ui.form.optionsPinHint")}" aria-label="${tl("ui.form.optionsPin")}" data-i18n-title="ui.form.optionsPinHint" data-i18n-aria-label="ui.form.optionsPin">
                            <svg class="options-pin-icon" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
                                <line x1="12" y1="17" x2="12" y2="22"></line>
                                <path d="M5 17h14v-1.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1a2 2 0 0 0 0-4H8a2 2 0 0 0 0 4h1v4.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24Z"></path>
                            </svg>
                        </button>
                    </div>
                    <div class="options-container" id="optionsContainer"></div>
                </div>

                <div class="fixed-input-area">
                    <div class="unsent-text-bar" id="unsentTextBar" role="status" hidden>
                        <span class="unsent-text-message"><span data-i18n="ui.unsentText.message">${tl("ui.unsentText.message")}</span> <span class="unsent-text-preview" id="unsentTextPreview"></span></span>
                        <button type="button" class="unsent-text-btn" id="unsentTextRestoreBtn" data-i18n="ui.unsentText.restore">${tl("ui.unsentText.restore")}</button>
                        <button type="button" class="unsent-text-btn" id="unsentTextDismissBtn" data-i18n="ui.unsentText.dismiss">${tl("ui.unsentText.dismiss")}</button>
                    </div>
                    <div class="uploaded-images" id="uploadedImages"></div>

                    <div class="textarea-wrapper">
                        <div class="textarea-resize-handle" id="resizeHandle"></div>
                        <textarea
                            class="feedback-textarea"
                            id="feedbackText"
                            data-aiia-slash-commands
                            placeholder="${tl("ui.form.placeholder")}"
                            data-i18n-placeholder="ui.form.placeholder"
                        ></textarea>

                        <input type="file" id="imageInput" accept="image/*" multiple class="hidden">

                        <div class="input-buttons">
                            <button type="button" class="insert-code-btn" id="insertCodeBtn" title="${tl("ui.form.insertCode")}" aria-label="${tl("ui.form.insertCode")}" data-i18n-title="ui.form.insertCode" data-i18n-aria-label="ui.form.insertCode">
                                <svg class="btn-icon" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
                                    <polyline points="16 18 22 12 16 6"></polyline>
                                    <polyline points="8 6 2 12 8 18"></polyline>
                                    <line x1="14" y1="4" x2="10" y2="20"></line>
                                </svg>
                            </button>
                            <button type="button" class="upload-btn" id="uploadBtn" title="${tl("ui.form.uploadImage")}" aria-label="${tl("ui.form.uploadImage")}" data-i18n-title="ui.form.uploadImage" data-i18n-aria-label="ui.form.uploadImage">
                                <svg class="btn-icon" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none" aria-hidden="true" focusable="false">
                                    <path fill-rule="evenodd" clip-rule="evenodd" d="M3 4.5C3 3.67157 3.67157 3 4.5 3H15.5C16.3284 3 17 3.67157 17 4.5V15.5C17 16.3284 16.3284 17 15.5 17H4.5C3.67157 17 3 16.3284 3 15.5V4.5ZM4.5 4C4.22386 4 4 4.22386 4 4.5V12.2929L6.64645 9.64645C6.84171 9.45118 7.15829 9.45118 7.35355 9.64645L10 12.2929L13.1464 9.14645C13.3417 8.95118 13.6583 8.95118 13.8536 9.14645L16 11.2929V4.5C16 4.22386 15.7761 4 15.5 4H4.5ZM16 12.7071L13.5 10.2071L10.3536 13.3536C10.1583 13.5488 9.84171 13.5488 9.64645 13.3536L7 10.7071L4 13.7071V15.5C4 15.7761 4.22386 16 4.5 16H15.5C15.7761 16 16 15.7761 16 15.5V12.7071ZM7 7.5C7 6.94772 7.44772 6.5 8 6.5C8.55228 6.5 9 6.94772 9 7.5C9 8.05228 8.55228 8.5 8 8.5C7.44772 8.5 7 8.05228 7 7.5Z" fill="currentColor" />
                                </svg>
                            </button>
                            <button type="button" class="submit-btn-embedded" id="submitBtn" title="${tl("ui.form.submit")}" aria-label="${tl("ui.form.submit")}" data-i18n-title="ui.form.submit" data-i18n-aria-label="ui.form.submit">
                                <svg class="btn-icon submit-icon" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none" aria-hidden="true" focusable="false">
                                    <path d="M19.26 9.77C19.91 9.08 20.92 8.91 21.73 9.32L21.89 9.40L21.94 9.43L22.19 9.63C22.20 9.64 22.22 9.65 22.23 9.66L44.63 30.46C45.05 30.86 45.30 31.42 45.30 32.00C45.30 32.44 45.16 32.86 44.91 33.21C44.90 33.23 44.89 33.24 44.88 33.26L44.66 33.50C44.65 33.52 44.64 33.53 44.63 33.54L22.23 54.34C21.38 55.13 20.05 55.08 19.26 54.23C18.47 53.38 18.52 52.05 19.37 51.26L40.12 32.00L19.37 12.74C19.36 12.73 19.35 12.72 19.34 12.70L19.12 12.46C19.11 12.45 19.10 12.43 19.09 12.42C18.52 11.62 18.57 10.52 19.26 9.77Z" fill="currentColor" />
                                </svg>
                            </button>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    </div>

        <div class="toast-host" id="toastHost" aria-live="polite" aria-atomic="true"></div>

    <div class="settings-overlay hidden" id="settingsOverlay">
        <div class="settings-panel" id="settingsPanel" role="dialog" aria-modal="true" aria-labelledby="settingsTitle" tabindex="-1">
            <div class="settings-header">
                <div class="settings-title" id="settingsTitle" data-i18n="settings.title">${tl("settings.title")}</div>
                <div class="settings-header-right">
                    <span class="settings-auto-save" title="${tl("settings.autoSaveTooltip")}" data-i18n="settings.autoSave" data-i18n-title="settings.autoSaveTooltip">${tl("settings.autoSave")}</span>
                    <button class="settings-close" id="settingsClose" type="button" title="${tl("settings.close")}" aria-label="${tl("settings.close")}" data-i18n-title="settings.close" data-i18n-aria-label="settings.close">
                        <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
                            <path d="M5 5L15 15"></path>
                            <path d="M15 5L5 15"></path>
                        </svg>
                    </button>
                </div>
            </div>
            <div class="settings-hint" id="settingsHint" role="status" aria-live="polite"></div>
            <div class="settings-body">
                <div class="settings-section-title" data-i18n="settings.notifications.title">${tl("settings.notifications.title")}</div>
                <label class="settings-toggle">
                    <span class="settings-toggle-text">
                        <span id="notifyEnabledTitle" data-i18n="settings.enabled">${tl("settings.enabled")}</span>
                        <span class="settings-field-hint" id="notifyEnabledHint" data-i18n="settings.enabledHint">${tl("settings.enabledHint")}</span>
                    </span>
                    <input type="checkbox" id="notifyEnabled" aria-labelledby="notifyEnabledTitle" aria-describedby="notifyEnabledHint" aria-controls="settingsChannels">
                </label>
                <div class="settings-channels" id="settingsChannels">
                    <label class="settings-toggle" id="settingsMacosRow"${macosRowHidden}>
                        <span class="settings-toggle-text">
                            <span id="notifyMacOSNativeTitle" data-i18n="settings.macosNative">${tl("settings.macosNative")}</span>
                            <span class="settings-field-hint" id="notifyMacOSNativeHint" data-i18n="settings.macosNativeHint">${tl("settings.macosNativeHint")}</span>
                        </span>
                        <input type="checkbox" id="notifyMacOSNativeEnabled" aria-labelledby="notifyMacOSNativeTitle" aria-describedby="notifyMacOSNativeHint">
                    </label>
                    <div class="settings-actions">
                        <button class="settings-action secondary" id="settingsTestNotifyBtn" type="button" data-i18n="settings.testNotify">${tl("settings.testNotify")}</button>
                    </div>
                    <label class="settings-toggle">
                        <span data-i18n="settings.bark.enabled">${tl("settings.bark.enabled")}</span>
                        <input type="checkbox" id="notifyBarkEnabled" aria-controls="settingsBarkFields">
                    </label>
                    <div class="settings-bark-fields" id="settingsBarkFields" hidden>
                        <div class="settings-field">
                            <label class="settings-label" for="notifyBarkDeviceKey" data-i18n="settings.bark.deviceKey">${tl("settings.bark.deviceKey")}</label>
                            <div class="settings-secret-row">
                                <!-- Credential: masked by default with a show/hide toggle; autocomplete / data-*ignore keep browsers and password managers from saving or filling it. -->
                                <input type="password" id="notifyBarkDeviceKey" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" data-1p-ignore data-lpignore="true" data-bwignore="true" aria-describedby="settingsBarkDeviceKeyHint" placeholder="${tl("settings.bark.deviceKeyPlaceholder")}" data-i18n-placeholder="settings.bark.deviceKeyPlaceholder">
                                <button type="button" class="settings-action secondary settings-secret-toggle" id="settingsBarkDeviceKeyToggleBtn" aria-controls="notifyBarkDeviceKey" data-state="hidden" title="${tl("settings.bark.deviceKeyShow")}" aria-label="${tl("settings.bark.deviceKeyShow")}" data-i18n-title="settings.bark.deviceKeyShow">
                                    <svg class="settings-secret-icon secret-icon-show" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
                                        <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"></path>
                                        <circle cx="12" cy="12" r="3"></circle>
                                    </svg>
                                    <svg class="settings-secret-icon secret-icon-hide" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
                                        <path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19m-6.72-1.07a3 3 0 1 1-4.24-4.24"></path>
                                        <line x1="1" y1="1" x2="23" y2="23"></line>
                                    </svg>
                                </button>
                            </div>
                            <span class="settings-field-hint" id="settingsBarkDeviceKeyHint" data-i18n="settings.bark.deviceKeyHint">${tl("settings.bark.deviceKeyHint")}</span>
                        </div>
                        <details class="settings-bark-options" id="settingsBarkOptions">
                            <summary class="settings-bark-options-summary" data-i18n="settings.bark.optionsSummary">${tl("settings.bark.optionsSummary")}</summary>
                            <div class="settings-bark-options-body">
                                <fieldset class="settings-bark-group">
                                    <legend class="settings-bark-legend" data-i18n="settings.bark.sectionConnection">${tl("settings.bark.sectionConnection")}</legend>
                                    <label class="settings-field">
                                        <span class="settings-label" data-i18n="settings.bark.url">${tl("settings.bark.url")}</span>
                                        <input type="text" id="notifyBarkUrl" placeholder="${tl("settings.bark.urlPlaceholder")}" data-i18n-placeholder="settings.bark.urlPlaceholder">
                                    </label>
                                    <label class="settings-field">
                                        <span class="settings-label" data-i18n="settings.bark.icon">${tl("settings.bark.icon")}</span>
                                        <input type="text" id="notifyBarkIcon" placeholder="${tl("settings.bark.iconPlaceholder")}" data-i18n-placeholder="settings.bark.iconPlaceholder">
                                    </label>
                                    <label class="settings-field">
                                        <span class="settings-label" data-i18n="settings.bark.action">${tl("settings.bark.action")}</span>
                                        <select id="notifyBarkAction">
                                            <option value="none" data-i18n="settings.bark.actionNone">${tl("settings.bark.actionNone")}</option>
                                            <option value="url" data-i18n="settings.bark.actionUrl">${tl("settings.bark.actionUrl")}</option>
                                            <option value="copy" data-i18n="settings.bark.actionCopy">${tl("settings.bark.actionCopy")}</option>
                                        </select>
                                    </label>
                                    <div class="settings-bark-link-fields" id="settingsBarkLinkFields" hidden>
                                        <label class="settings-field">
                                            <span class="settings-label" data-i18n="settings.bark.urlTemplate">${tl("settings.bark.urlTemplate")}</span>
                                            <input type="text" id="notifyBarkUrlTemplate" placeholder="${tl("settings.bark.urlTemplatePlaceholder")}" data-i18n-placeholder="settings.bark.urlTemplatePlaceholder">
                                            <span class="settings-field-hint" data-i18n="settings.bark.urlTemplateHint">${tl("settings.bark.urlTemplateHint")}</span>
                                        </label>
                                        <div class="settings-field bark-base-url-status" id="settingsBarkBaseUrlStatus" hidden>
                                            <span class="settings-label" data-i18n="settings.bark.baseUrlStatusTitle">${tl("settings.bark.baseUrlStatusTitle")}</span>
                                            <span class="settings-field-hint" id="settingsBarkBaseUrlMessage"></span>
                                            <span class="settings-field-hint" id="settingsBarkBaseUrlSuggestion"></span>
                                            <div class="settings-bark-base-url-actions">
                                                <button type="button" class="settings-action secondary" id="settingsBarkBaseUrlCopyBtn" hidden data-i18n="settings.bark.baseUrlCopyLan">${tl("settings.bark.baseUrlCopyLan")}</button>
                                                <button type="button" class="settings-action secondary" id="settingsBarkBaseUrlRecheckBtn" data-i18n="settings.bark.baseUrlRecheck">${tl("settings.bark.baseUrlRecheck")}</button>
                                            </div>
                                        </div>
                                    </div>
                                </fieldset>
                                <fieldset class="settings-bark-group">
                                    <legend class="settings-bark-legend" data-i18n="settings.bark.sectionAlert">${tl("settings.bark.sectionAlert")}</legend>
                                    <div class="settings-field">
                                        <label class="settings-label" for="notifyBarkLevel" data-i18n="settings.bark.level">${tl("settings.bark.level")}</label>
                                        <select id="notifyBarkLevel" aria-describedby="settingsBarkLevelHint">
                                            <option value="default" data-i18n="settings.bark.levelDefault">${tl("settings.bark.levelDefault")}</option>
                                            <option value="active" data-i18n="settings.bark.levelActive">${tl("settings.bark.levelActive")}</option>
                                            <option value="timeSensitive" data-i18n="settings.bark.levelTimeSensitive">${tl("settings.bark.levelTimeSensitive")}</option>
                                            <option value="passive" data-i18n="settings.bark.levelPassive">${tl("settings.bark.levelPassive")}</option>
                                            <option value="critical" data-i18n="settings.bark.levelCritical">${tl("settings.bark.levelCritical")}</option>
                                        </select>
                                        <span class="settings-field-hint" id="settingsBarkLevelHint" data-i18n="settings.bark.levelHint">${tl("settings.bark.levelHint")}</span>
                                    </div>
                                    <div class="settings-field" id="settingsBarkVolumeField" hidden>
                                        <label class="settings-label" for="notifyBarkVolume" data-i18n="settings.bark.volume">${tl("settings.bark.volume")}</label>
                                        <input type="number" id="notifyBarkVolume" inputmode="numeric" min="0" max="10" step="1" value="5" aria-describedby="settingsBarkVolumeHint">
                                        <span class="settings-field-hint" id="settingsBarkVolumeHint" data-i18n="settings.bark.volumeHint">${tl("settings.bark.volumeHint")}</span>
                                    </div>
                                    <div class="settings-field">
                                        <label class="settings-label" for="notifyBarkSound" data-i18n="settings.bark.sound">${tl("settings.bark.sound")}</label>
                                        <input type="text" id="notifyBarkSound" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" maxlength="64" aria-describedby="settingsBarkSoundHint" placeholder="${tl("settings.bark.soundPlaceholder")}" data-i18n-placeholder="settings.bark.soundPlaceholder">
                                        <span class="settings-field-hint" id="settingsBarkSoundHint" data-i18n="settings.bark.soundHint">${tl("settings.bark.soundHint")}</span>
                                    </div>
                                    <label class="settings-toggle">
                                        <span class="settings-toggle-text">
                                            <span id="settingsBarkCallTitle" data-i18n="settings.bark.call">${tl("settings.bark.call")}</span>
                                            <span class="settings-field-hint" id="settingsBarkCallHint" data-i18n="settings.bark.callHint">${tl("settings.bark.callHint")}</span>
                                        </span>
                                        <input type="checkbox" id="notifyBarkCall" aria-labelledby="settingsBarkCallTitle" aria-describedby="settingsBarkCallHint">
                                    </label>
                                </fieldset>
                                <fieldset class="settings-bark-group">
                                    <legend class="settings-bark-legend" data-i18n="settings.bark.sectionContent">${tl("settings.bark.sectionContent")}</legend>
                                    <div class="settings-field">
                                        <label class="settings-label" for="notifyBarkSubtitle" data-i18n="settings.bark.subtitle">${tl("settings.bark.subtitle")}</label>
                                        <input type="text" id="notifyBarkSubtitle" autocomplete="off" maxlength="100" aria-describedby="settingsBarkSubtitleHint">
                                        <span class="settings-field-hint" id="settingsBarkSubtitleHint" data-i18n="settings.bark.subtitleHint">${tl("settings.bark.subtitleHint")}</span>
                                    </div>
                                    <div class="settings-field">
                                        <label class="settings-label" for="notifyBarkGroup" data-i18n="settings.bark.group">${tl("settings.bark.group")}</label>
                                        <input type="text" id="notifyBarkGroup" autocomplete="off" maxlength="100" aria-describedby="settingsBarkGroupHint">
                                        <span class="settings-field-hint" id="settingsBarkGroupHint" data-i18n="settings.bark.groupHint">${tl("settings.bark.groupHint")}</span>
                                    </div>
                                    <div class="settings-field">
                                        <label class="settings-label" for="notifyBarkImage" data-i18n="settings.bark.image">${tl("settings.bark.image")}</label>
                                        <input type="text" id="notifyBarkImage" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" maxlength="2048" aria-describedby="settingsBarkImageHint" placeholder="${tl("settings.bark.imagePlaceholder")}" data-i18n-placeholder="settings.bark.imagePlaceholder">
                                        <span class="settings-field-hint" id="settingsBarkImageHint" data-i18n="settings.bark.imageHint">${tl("settings.bark.imageHint")}</span>
                                    </div>
                                    <label class="settings-toggle">
                                        <span class="settings-toggle-text">
                                            <span id="settingsBarkMarkdownTitle" data-i18n="settings.bark.markdown">${tl("settings.bark.markdown")}</span>
                                            <span class="settings-field-hint" id="settingsBarkMarkdownHint" data-i18n="settings.bark.markdownHint">${tl("settings.bark.markdownHint")}</span>
                                        </span>
                                        <input type="checkbox" id="notifyBarkMarkdown" aria-labelledby="settingsBarkMarkdownTitle" aria-describedby="settingsBarkMarkdownHint">
                                    </label>
                                </fieldset>
                                <fieldset class="settings-bark-group">
                                    <legend class="settings-bark-legend" data-i18n="settings.bark.sectionHistory">${tl("settings.bark.sectionHistory")}</legend>
                                    <div class="settings-field">
                                        <label class="settings-label" for="notifyBarkIsArchive" data-i18n="settings.bark.isArchive">${tl("settings.bark.isArchive")}</label>
                                        <select id="notifyBarkIsArchive" aria-describedby="settingsBarkIsArchiveHint">
                                            <option value="default" data-i18n="settings.bark.isArchiveDefault">${tl("settings.bark.isArchiveDefault")}</option>
                                            <option value="always" data-i18n="settings.bark.isArchiveAlways">${tl("settings.bark.isArchiveAlways")}</option>
                                            <option value="never" data-i18n="settings.bark.isArchiveNever">${tl("settings.bark.isArchiveNever")}</option>
                                        </select>
                                        <span class="settings-field-hint" id="settingsBarkIsArchiveHint" data-i18n="settings.bark.isArchiveHint">${tl("settings.bark.isArchiveHint")}</span>
                                    </div>
                                    <div class="settings-field">
                                        <label class="settings-label" for="notifyBarkTtl" data-i18n="settings.bark.ttl">${tl("settings.bark.ttl")}</label>
                                        <input type="number" id="notifyBarkTtl" inputmode="numeric" min="0" max="31536000" step="1" value="0" aria-describedby="settingsBarkTtlHint">
                                        <span class="settings-field-hint" id="settingsBarkTtlHint" data-i18n="settings.bark.ttlHint">${tl("settings.bark.ttlHint")}</span>
                                    </div>
                                    <label class="settings-toggle">
                                        <span class="settings-toggle-text">
                                            <span id="settingsBarkRetractTitle" data-i18n="settings.bark.retract">${tl("settings.bark.retract")}</span>
                                            <span class="settings-field-hint" id="settingsBarkRetractHint" data-i18n="settings.bark.retractHint">${tl("settings.bark.retractHint")}</span>
                                        </span>
                                        <input type="checkbox" id="notifyBarkRetract" aria-labelledby="settingsBarkRetractTitle" aria-describedby="settingsBarkRetractHint">
                                    </label>
                                </fieldset>
                            </div>
                        </details>
                        <div class="settings-actions">
                            <button class="settings-action secondary" id="settingsTestBarkBtn" type="button" data-i18n="settings.testBark">${tl("settings.testBark")}</button>
                        </div>
                    </div>
                </div>

                <div class="settings-divider"></div>

                <div class="settings-section-title" data-i18n="settings.feedback.title">${tl("settings.feedback.title")}</div>
                <label class="settings-field">
                    <span class="settings-label" data-i18n="settings.feedback.countdown">${tl("settings.feedback.countdown")}</span>
                    <input type="number" id="feedbackCountdown" min="0" max="3600" step="10" value="240">
                    <span class="settings-field-hint" data-i18n="settings.feedback.countdownHint">${tl("settings.feedback.countdownHint")}</span>
                </label>
                <label class="settings-field">
                    <span class="settings-label" data-i18n="settings.feedback.resubmitPrompt">${tl("settings.feedback.resubmitPrompt")}</span>
                    <textarea id="feedbackResubmitPrompt" rows="2" maxlength="100000" placeholder="${tl("settings.feedback.resubmitPromptPlaceholder")}" data-i18n-placeholder="settings.feedback.resubmitPromptPlaceholder"></textarea>
                </label>
                <details class="settings-prompt-fold" id="settingsFollowupsFold">
                    <summary class="settings-prompt-fold-summary">
                        <span data-i18n="settings.feedback.followupsSummary">${tl("settings.feedback.followupsSummary")}</span>
                        <span class="settings-prompt-fold-badge" id="settingsFollowupsBadge" hidden></span>
                    </summary>
                    <div class="settings-prompt-fold-body">
                        <p class="settings-field-hint" id="settingsFollowupsIntro" data-i18n="settings.feedback.followupsIntro">${tl("settings.feedback.followupsIntro")}</p>
                        <div class="settings-field">
                            <label class="settings-label" for="feedbackResubmitMode" data-i18n="settings.feedback.resubmitMode">${tl("settings.feedback.resubmitMode")}</label>
                            <select id="feedbackResubmitMode" aria-describedby="settingsResubmitModeHint">
                                <option value="escalate" data-i18n="settings.feedback.resubmitModeEscalate">${tl("settings.feedback.resubmitModeEscalate")}</option>
                                <option value="rotate" data-i18n="settings.feedback.resubmitModeRotate">${tl("settings.feedback.resubmitModeRotate")}</option>
                            </select>
                            <span class="settings-field-hint" id="settingsResubmitModeHint" data-i18n="settings.feedback.resubmitModeHint">${tl("settings.feedback.resubmitModeHint")}</span>
                        </div>
                        <ol class="settings-prompt-list" id="feedbackFollowupsList" aria-describedby="settingsFollowupsIntro"></ol>
                        <p class="settings-field-hint" id="settingsFollowupsEmpty" data-i18n="settings.feedback.followupEmpty">${tl("settings.feedback.followupEmpty")}</p>
                        <div class="settings-prompt-footer">
                            <button type="button" class="settings-action secondary" id="settingsFollowupsAdd" data-i18n="settings.feedback.followupAdd">${tl("settings.feedback.followupAdd")}</button>
                            <span class="settings-prompt-count" id="settingsFollowupsCount" role="status"></span>
                        </div>
                    </div>
                </details>
                <label class="settings-field">
                    <span class="settings-label" data-i18n="settings.feedback.promptSuffix">${tl("settings.feedback.promptSuffix")}</span>
                    <textarea id="feedbackPromptSuffix" rows="2" maxlength="100000" placeholder="${tl("settings.feedback.promptSuffixPlaceholder")}" data-i18n-placeholder="settings.feedback.promptSuffixPlaceholder"></textarea>
                </label>
                <details class="settings-prompt-fold" id="settingsPresetsFold">
                    <summary class="settings-prompt-fold-summary">
                        <span data-i18n="settings.feedback.presetsSummary">${tl("settings.feedback.presetsSummary")}</span>
                        <span class="settings-prompt-fold-badge" id="settingsPresetsBadge" hidden></span>
                    </summary>
                    <div class="settings-prompt-fold-body">
                        <p class="settings-field-hint" id="settingsPresetsIntro" data-i18n="settings.feedback.presetsIntro">${tl("settings.feedback.presetsIntro")}</p>
                        <ol class="settings-prompt-list" id="feedbackPresetsList" aria-describedby="settingsPresetsIntro"></ol>
                        <p class="settings-field-hint" id="settingsPresetsEmpty" data-i18n="settings.feedback.presetEmpty">${tl("settings.feedback.presetEmpty")}</p>
                        <div class="settings-prompt-footer">
                            <button type="button" class="settings-action secondary" id="settingsPresetsAdd" data-i18n="settings.feedback.presetAdd">${tl("settings.feedback.presetAdd")}</button>
                            <span class="settings-prompt-count" id="settingsPresetsCount" role="status"></span>
                        </div>
                    </div>
                </details>
                <div class="settings-divider"></div>

                <div class="settings-section-title" data-i18n="settings.config.title">${tl("settings.config.title")}</div>
                <div class="settings-field">
                    <span class="settings-label" data-i18n="settings.config.path">${tl("settings.config.path")}</span>
                    <div class="settings-config-path-row">
                        <input type="text" id="settingsConfigPath" readonly placeholder="${tl("settings.config.pathPlaceholder")}" data-i18n-placeholder="settings.config.pathPlaceholder">
                        <button type="button" class="settings-action secondary settings-config-open-btn" id="settingsOpenConfigBtn" title="${tl("settings.config.openInEditorTitle")}" data-i18n="settings.config.openInEditor" data-i18n-title="settings.config.openInEditorTitle">${tl("settings.config.openInEditor")}</button>
                    </div>
                </div>

                <div class="settings-footer" id="settingsFooter">
                    <a class="settings-footer-link" href="${githubUrl}" target="_blank" rel="noopener noreferrer" data-i18n-title="settings.footer.versionLinkTitle" title="${tl("settings.footer.versionLinkTitle")}">
                        <svg viewBox="0 0 24 24" fill="currentColor" class="github-icon" width="14" height="14" aria-hidden="true" focusable="false">
                            <path d="M12 0C5.374 0 0 5.373 0 12c0 5.302 3.438 9.8 8.207 11.387.599.111.793-.261.793-.577v-2.234c-3.338.726-4.033-1.416-4.033-1.416-.546-1.387-1.333-1.756-1.333-1.756-1.089-.745.083-.729.083-.729 1.205.084 1.839 1.237 1.839 1.237 1.07 1.834 2.807 1.304 3.492.997.107-.775.418-1.305.762-1.604-2.665-.305-5.467-1.334-5.467-5.931 0-1.311.469-2.381 1.236-3.221-.124-.303-.535-1.524.117-3.176 0 0 1.008-.322 3.301 1.23A11.509 11.509 0 0112 5.803c1.02.005 2.047.138 3.006.404 2.291-1.552 3.297-1.23 3.297-1.23.653 1.653.242 2.874.118 3.176.77.84 1.235 1.911 1.235 3.221 0 4.609-2.807 5.624-5.479 5.921.43.372.823 1.102.823 2.222v3.293c0 .319.192.694.801.576C20.566 21.797 24 17.3 24 12c0-6.627-5.373-12-12-12z"/>
                        </svg>
                        <span class="settings-footer-link-text" data-i18n="settings.footer.versionLink" data-i18n-version="${extensionVersion}">${tl("settings.footer.versionLink", { version: extensionVersion })}</span>
                    </a>
                </div>
            </div>
        </div>
    </div>

    <div class="image-viewer hidden" id="imageViewer" role="dialog" aria-modal="true" aria-label="${tl("ui.image.viewerTitle")}" data-i18n-aria-label="ui.image.viewerTitle">
        <div class="image-viewer-stage" id="imageViewerStage">
            <img class="image-viewer-img" id="imageViewerImg" alt="">
        </div>
        <div class="image-viewer-caption" id="imageViewerCaption"></div>
        <div class="image-viewer-toolbar">
            <button class="image-viewer-btn" id="imageViewerZoom" type="button" aria-pressed="false" title="${tl("ui.image.viewerActualSize")}" aria-label="${tl("ui.image.viewerActualSize")}" data-i18n-title="ui.image.viewerActualSize" data-i18n-aria-label="ui.image.viewerActualSize">1:1</button>
            <button class="image-viewer-btn" id="imageViewerClose" type="button" title="${tl("ui.image.viewerClose")}" aria-label="${tl("ui.image.viewerClose")}" data-i18n-title="ui.image.viewerClose" data-i18n-aria-label="ui.image.viewerClose">
                <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
                    <path d="M5 5L15 15"></path>
                    <path d="M15 5L5 15"></path>
                </svg>
            </button>
        </div>
    </div>

    <script nonce="${nonce}" src="${prismBootstrapUri}"></script>

        <script nonce="${nonce}" src="${i18nJsUri}"></script>
        <script nonce="${nonce}" src="${webviewStateUri}"></script>
        <script nonce="${nonce}" src="${webviewHelpersUri}"></script>
        <script nonce="${nonce}" src="${webviewUiUri}"></script>
        <script nonce="${nonce}" src="${slashCommandsUri}"></script>
        <script nonce="${nonce}" src="${stripMarkdownUri}"></script>
        <script nonce="${nonce}" src="${webviewNotifyCoreUri}"></script>

        <script type="importmap" nonce="${nonce}">
        {
          "imports": {
            "@aiia/tri-state-panel": "${triStatePanelJsUri}"
          }
        }
        </script>
        <script type="module" nonce="${nonce}" src="${triStatePanelLoaderUri}"></script>
        <script nonce="${nonce}" src="${triStatePanelBootstrapUri}"></script>
</body>
</html>`;
  }
}

module.exports = { WebviewProvider, keptImagesFrom };
