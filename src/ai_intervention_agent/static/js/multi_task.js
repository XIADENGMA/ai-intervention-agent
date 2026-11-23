if (typeof window.currentTasks === "undefined") {
  window.currentTasks = [];
}
if (typeof window.activeTaskId === "undefined") {
  window.activeTaskId = null;
}
if (typeof window.taskCountdowns === "undefined") {
  window.taskCountdowns = {};
}
if (typeof window.tasksCountdownTickerTimer === "undefined") {
  window.tasksCountdownTickerTimer = null;
}
if (typeof window.tasksPollingTimer === "undefined") {
  window.tasksPollingTimer = null;
}
if (typeof window.taskTextareaContents === "undefined") {
  window.taskTextareaContents = {};
}
if (typeof window.taskOptionsStates === "undefined") {
  window.taskOptionsStates = {};
}
if (typeof window.taskOptionSets === "undefined") {
  window.taskOptionSets = {};
}

if (typeof window.taskImages === "undefined") {
  window.taskImages = {};
}

if (typeof window.pendingNewTaskCount === "undefined") {
  window.pendingNewTaskCount = 0;
}
if (typeof window.newTaskHintTimer === "undefined") {
  window.newTaskHintTimer = null;
}
if (typeof window.pendingNewTaskSummary === "undefined") {
  window.pendingNewTaskSummary = "";
}

if (typeof window.tasksHealthCheckTimer === "undefined") {
  window.tasksHealthCheckTimer = null;
}
if (typeof window.hasLoadedTaskSnapshot === "undefined") {
  window.hasLoadedTaskSnapshot = false;
}

if (typeof window.lastLoadedDetailsTaskId === "undefined") {
  window.lastLoadedDetailsTaskId = null;
}

if (typeof window.serverTimeOffset === "undefined") {
  window.serverTimeOffset = 0;
}
function _t(key, params) {
  try {
    if (window.AIIA_I18N && typeof window.AIIA_I18N.t === "function") {
      return window.AIIA_I18N.t(key, params);
    }
  } catch (_e) {

  }
  return key;
}

function _debugLogEnabled() {
  return (
    !!window.AIIA_DEBUG &&
    typeof console !== "undefined" &&
    typeof console.debug === "function"
  );
}

function _debugLog() {
  if (!_debugLogEnabled()) {
    return;
  }
  try {
    console.debug.apply(console, arguments);
  } catch (_e) {

  }
}

function _debugSseTaskChanged(data) {
  if (!_debugLogEnabled()) return;
  try {
    var detail = JSON.parse(data || "{}");
    _debugLog(
      "SSE task_changed:",
      detail.task_id,
      detail.old_status,
      "→",
      detail.new_status,
    );
  } catch (_) {

  }
}

function _debugSseDetail(label, data) {
  if (!_debugLogEnabled()) return;
  try {
    _debugLog(label, JSON.parse(data || "{}"));
  } catch (_) {

  }
}

if (typeof window.taskDeadlines === "undefined") {
  window.taskDeadlines = {};
}

if (typeof window.feedbackPrompts === "undefined") {
  window.feedbackPrompts = {
    resubmit_prompt: "",
    prompt_suffix: "",
  };
}

if (typeof window.autoSubmitAttempted === "undefined") {
  window.autoSubmitAttempted = {};
}

if (typeof window.lastFeedbackTypingAtMs === "undefined") {
  window.lastFeedbackTypingAtMs = 0;
}
// The task that was on screen at the last keystroke (null: none was).  The stamp above
// says when somebody typed; this says in which task, because one box serves all tasks and a
// keystroke in one of them is no sign of life in the next one.
if (typeof window.lastFeedbackTypingTaskId === "undefined") {
  window.lastFeedbackTypingTaskId = null;
}
if (typeof window.__aiiaTypingAutoExtendInFlight === "undefined") {
  window.__aiiaTypingAutoExtendInFlight = false;
}
if (typeof window.__aiiaTypingAutoExtendNextAtMs === "undefined") {
  window.__aiiaTypingAutoExtendNextAtMs = 0;
}
// Tasks the server blocked from more typing extensions (422 extends_limit_reached).
// Stop auto-extend and stop holding at zero; submit what was typed instead.
if (typeof window.__aiiaTypingAutoExtendBlocked === "undefined") {
  window.__aiiaTypingAutoExtendBlocked = {};
}
var TYPING_HOLD_IDLE_MS = 10 * 1000;
var TYPING_HOLD_TRIGGER_S = 15;
// The shortest time between two typing extensions, whether the last one worked or not. Without it
// a failing request (429, 5xx, offline) would be retried on every tick; 6 s keeps the page under
// the limit of the extend route (10 a minute).
var TYPING_EXTEND_MIN_GAP_MS = 6 * 1000;

// Single clipboard path: DOMSecurity.writeTextToClipboard (Clipboard API, then selection copy).
// Call it before any await; Safari only honors selection copy during the user-gesture stack.
async function _writeToClipboard(text) {
  const s = String(text || "");
  if (!s) return false;
  try {
    return (await window.DOMSecurity.writeTextToClipboard(s)) === true;
  } catch (_e) {
    return false;
  }
}

function buildTaskDeepLink(taskId, base) {
  const id = String(taskId || "");
  if (!id) return "";
  try {
    const baseUrl =
      base && typeof base === "object" && typeof base.href === "string"
        ? base.href
        : typeof base === "string"
          ? base
          : typeof window !== "undefined" && window.location
            ? window.location.href
            : "http://localhost/";
    const u = new URL(baseUrl);
    u.searchParams.set("task_id", id);
    return u.toString();
  } catch (_e) {
    return "";
  }
}

async function copyTaskIdToClipboard(taskId) {
  const ok = await _writeToClipboard(taskId);
  _flashCopyOnSourceElement(taskId, ok);
  try {
    if (typeof showStatus === "function" && typeof t === "function") {
      showStatus(
        ok ? t("status.copied") : t("status.copyFailed"),
        ok ? "success" : "error",
      );
    }
  } catch (_e) {

  }
  return ok;
}

function _flashCopyOnSourceElement(taskId, ok) {
  try {
    const elements = document.querySelectorAll(
      `[data-copyable-task-id="${CSS.escape(String(taskId || ""))}"]`,
    );
    const elementCount = elements.length;
    for (let index = 0; index < elementCount; index += 1) {
      const el = elements[index];
      if (!el) continue;
      const cls = ok ? "copy-flash-ok" : "copy-flash-err";
      el.classList.remove("copy-flash-ok", "copy-flash-err");

      void el.offsetWidth;
      el.classList.add(cls);
      setTimeout(() => {
        try {
          el.classList.remove(cls);
        } catch (_e) {

        }
      }, 600);
    }
  } catch (_e) {

  }
}

async function copyTaskLinkToClipboard(taskId) {
  const url = buildTaskDeepLink(taskId);
  if (!url) {
    _flashCopyOnSourceElement(taskId, false);
    try {
      if (typeof showStatus === "function" && typeof t === "function") {
        showStatus(t("status.copyFailed"), "error");
      }
    } catch (_e) {

    }
    return false;
  }
  const ok = await _writeToClipboard(url);
  _flashCopyOnSourceElement(taskId, ok);
  try {
    if (typeof showStatus === "function" && typeof t === "function") {
      showStatus(
        ok ? t("status.copied") : t("status.copyFailed"),
        ok ? "success" : "error",
      );
    }
  } catch (_e) {

  }
  return ok;
}

if (typeof window !== "undefined") {
  window.copyTaskIdToClipboard = copyTaskIdToClipboard;
  window.copyTaskLinkToClipboard = copyTaskLinkToClipboard;
  window.buildTaskDeepLink = buildTaskDeepLink;
}

if (typeof window.__aiiaMarkedSecurityConfigured === "undefined") {
  window.__aiiaMarkedSecurityConfigured = false;
}

function configureMarkedSecurityOnce() {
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
        // Escape the text again after a tag that opens a <code>, <pre>, <kbd> or <script> run,
        // as app.js does.
        walkTokens(token) {
          if (token.type === "text" && token.escaped) token.escaped = false;
        },
      });
    }
    if (typeof marked.setOptions === "function") {
      // Same marked options as app.js; whichever script loads first configures it.
      marked.setOptions({ mangle: false, headerIds: false, breaks: true });
    }
    // Show raw HTML as text instead of dropping it, same as app.js. If marked cannot take this
    // extension, the renderer above keeps dropping raw HTML.
    try {
      const rawHtmlAsText =
        window.DOMSecurity && typeof window.DOMSecurity.rawHtmlAsText === "function"
          ? window.DOMSecurity.rawHtmlAsText()
          : null;
      if (rawHtmlAsText && typeof marked.use === "function") marked.use(rawHtmlAsText);
    } catch (e) {

    }
    // Bold and italic beside CJK text, same as app.js.
    try {
      const cjkFriendly =
        window.DOMSecurity && typeof window.DOMSecurity.cjkFriendlyEmphasis === "function"
          ? window.DOMSecurity.cjkFriendlyEmphasis(marked)
          : null;
      if (cjkFriendly && typeof marked.use === "function") marked.use(cjkFriendly);
    } catch (e) {

    }
    window.__aiiaMarkedSecurityConfigured = true;
  } catch (e) {

  }
}

configureMarkedSecurityOnce();

var currentTasks = window.currentTasks;
var activeTaskId = window.activeTaskId;
var taskCountdowns = window.taskCountdowns;
var tasksCountdownTickerTimer = window.tasksCountdownTickerTimer;
var tasksPollingTimer = window.tasksPollingTimer;
var taskTextareaContents = window.taskTextareaContents;
var taskOptionsStates = window.taskOptionsStates;
var taskOptionSets = window.taskOptionSets;
var taskImages = window.taskImages;
var pendingNewTaskCount = window.pendingNewTaskCount;
var pendingNewTaskSummary = window.pendingNewTaskSummary;
var newTaskHintTimer = window.newTaskHintTimer;
var hasLoadedTaskSnapshot = window.hasLoadedTaskSnapshot;
var feedbackPrompts = window.feedbackPrompts;
var autoSubmitAttempted = window.autoSubmitAttempted;
// Set when URL aiia_test=1 opened the page; announceBarkTestOpened shows a toast once _showToast exists.
var barkTestOpenedPending = false;
var pendingDeepLinkedTaskId = getDeepLinkedTaskIdFromUrl();
var realtimeTextareaAutosaveBinding = null;
var realtimeOptionsAutosaveBinding = null;

function normalizeTaskIdValue(taskId) {
  if (taskId === null || typeof taskId === "undefined") return null;
  const normalized = String(taskId);
  return normalized ? normalized : null;
}

function getTaskIdString(task) {
  if (!task) return "";
  return normalizeTaskIdValue(task.task_id) || "";
}

function findTaskById(tasks, taskId) {
  const taskCount = tasks && Number.isFinite(tasks.length) ? tasks.length : 0;
  for (let taskIndex = 0; taskIndex < taskCount; taskIndex += 1) {
    const task = tasks[taskIndex];
    if (task && task.task_id === taskId) {
      return task;
    }
  }
  return null;
}

function findOpenTaskById(tasks, taskId) {
  const taskCount = tasks && Number.isFinite(tasks.length) ? tasks.length : 0;
  for (let taskIndex = 0; taskIndex < taskCount; taskIndex += 1) {
    const task = tasks[taskIndex];
    if (task && task.task_id === taskId && task.status !== "completed") {
      return task;
    }
  }
  return null;
}

function findFirstOpenTask(tasks, excludedTaskId) {
  const taskCount = tasks && Number.isFinite(tasks.length) ? tasks.length : 0;
  for (let taskIndex = 0; taskIndex < taskCount; taskIndex += 1) {
    const task = tasks[taskIndex];
    if (!task || task.status === "completed") {
      continue;
    }
    if (
      typeof excludedTaskId !== "undefined" &&
      task.task_id === excludedTaskId
    ) {
      continue;
    }
    return task;
  }
  return null;
}

function setActiveTaskId(nextTaskId) {
  const previousTaskId = activeTaskId;
  const nextActiveTaskId = normalizeTaskIdValue(nextTaskId);
  const changed = nextActiveTaskId !== previousTaskId;
  if (changed) {
    try {
      parkComposerOf(previousTaskId);
    } catch (error) {
      console.warn("Saving the feedback form of the previous task failed:", error);
    }
  }
  activeTaskId = nextActiveTaskId;
  window.activeTaskId = activeTaskId;
  if (changed) {
    try {
      loadComposerOf(nextActiveTaskId, previousTaskId);
    } catch (error) {
      console.warn("Loading the feedback form of the active task failed:", error);
    }
  }
  return activeTaskId;
}

function cloneTaskImagesForState(images) {
  const imageCount = images && Number.isFinite(images.length) ? images.length : 0;
  const clonedImages = new Array(imageCount);
  for (let imageIndex = 0; imageIndex < imageCount; imageIndex += 1) {
    if (!(imageIndex in images)) continue;
    clonedImages[imageIndex] = { ...images[imageIndex] };
  }
  return clonedImages;
}

function refreshFeedbackCharCounter() {
  const counterApi = window.AIIA_FEEDBACK_CHAR_COUNTER;
  if (counterApi && typeof counterApi.refresh === "function") {
    counterApi.refresh();
  }
}

function saveComposerState(taskId) {
  const textarea = document.getElementById("feedback-text");
  if (textarea) {
    taskTextareaContents[taskId] = textarea.value;
    _debugLog(`Saved textarea content for task ${taskId}`);
  }

  const optionsContainer = document.getElementById("options-container");
  const optionsRenderedForTask =
    optionsContainer &&
    optionsContainer.dataset &&
    optionsContainer.dataset.renderedTaskId === String(taskId);
  if (optionsRenderedForTask) {
    const checkboxes = optionsContainer.querySelectorAll(
      'input[type="checkbox"]',
    );
    const optionsStates = [];
    const optionCheckboxCount = checkboxes.length;
    for (let index = 0; index < optionCheckboxCount; index += 1) {
      if (!(index in checkboxes)) continue;
      const checkbox = checkboxes[index];
      optionsStates[index] = checkbox.checked;
    }
    taskOptionsStates[taskId] = optionsStates;
    _debugLog(`Saved option selection state for task ${taskId}`);
  }

  taskImages[taskId] = cloneTaskImagesForState(selectedImages);
  _debugLog(
    `Saved image list for task ${taskId} (${selectedImages.length} images)`,
  );
}

function clearComposerInputs() {
  const textarea = document.getElementById("feedback-text");
  if (textarea) {
    textarea.value = "";
  }
  selectedImages = [];
  const previewContainer = document.getElementById("image-previews");
  if (previewContainer) {
    previewContainer.innerHTML = "";
  }
  if (typeof updateImageCounter === "function") {
    updateImageCounter();
  }
  if (typeof updateImagePreviewVisibility === "function") {
    updateImagePreviewVisibility();
  }
}

function restoreComposerInputs(taskId) {
  const textarea = document.getElementById("feedback-text");
  if (textarea && typeof taskTextareaContents[taskId] === "string") {
    textarea.value = taskTextareaContents[taskId];
    _debugLog(`Restored textarea content for task ${taskId}`);
  }

  if (taskImages[taskId] && taskImages[taskId].length > 0) {
    selectedImages = cloneTaskImagesForState(taskImages[taskId]);

    const previewContainer = document.getElementById("image-previews");
    if (previewContainer) {
      previewContainer.innerHTML = "";
      const restoredImageCount = selectedImages.length;
      for (
        let imageIndex = 0;
        imageIndex < restoredImageCount;
        imageIndex += 1
      ) {
        if (!(imageIndex in selectedImages)) continue;
        const imageItem = selectedImages[imageIndex];
        renderImagePreview(imageItem, false);
      }
      updateImageCounter();
      updateImagePreviewVisibility();
    }
    _debugLog(
      `Restored image list for task ${taskId} (${selectedImages.length} images)`,
    );
  }
}

function parkComposerOf(taskId) {
  if (!taskId || !findOpenTaskById(currentTasks, taskId)) return;
  saveComposerState(taskId);
}

function loadComposerOf(taskId, previousTaskId) {
  try {
    if (previousTaskId) {
      clearComposerInputs();
    }
    if (taskId) {
      restoreComposerInputs(taskId);
    }
  } finally {
    refreshFeedbackCharCounter();
  }
}

function _buildTaskListDiff(previousTasks, nextTasks) {
  const oldTaskIds = [];
  const oldTaskIdSet = new Set();
  if (Array.isArray(previousTasks)) {
    for (const task of previousTasks) {
      const taskId = task && task.task_id;
      oldTaskIds.push(taskId);
      oldTaskIdSet.add(taskId);
    }
  }

  const newTaskIdSet = new Set();
  const addedTaskIds = [];
  const addedTasks = [];
  if (Array.isArray(nextTasks)) {
    for (const task of nextTasks) {
      const taskId = task && task.task_id;
      newTaskIdSet.add(taskId);
      if (!oldTaskIdSet.has(taskId)) {
        addedTaskIds.push(taskId);
        addedTasks.push(task);
      }
    }
  }

  const removedTaskIds = [];
  for (const taskId of oldTaskIds) {
    if (!newTaskIdSet.has(taskId)) {
      removedTaskIds.push(taskId);
    }
  }

  return {
    addedTaskIds,
    addedTasks,
    removedTaskIds,
  };
}

function _buildTaskRefreshState(tasks, preferredTaskId) {
  const preferredOpenTaskId = normalizeTaskIdValue(preferredTaskId);
  const completedTaskIds = [];
  let hasActiveTasks = false;
  let serverActiveTask = null;
  let preferredOpenTask = null;
  let firstOpenTask = null;

  if (Array.isArray(tasks)) {
    for (const task of tasks) {
      if (!task) continue;
      const taskId = getTaskIdString(task);
      if (task.status === "completed") {
        if (taskId) completedTaskIds.push(taskId);
        continue;
      }

      hasActiveTasks = true;
      if (!firstOpenTask && taskId) {
        firstOpenTask = task;
      }
      if (
        !preferredOpenTask &&
        preferredOpenTaskId &&
        taskId === preferredOpenTaskId
      ) {
        preferredOpenTask = task;
      }
      if (!serverActiveTask && task.status === "active") {
        serverActiveTask = task;
      }
    }
  }

  const fallbackOpenTask = preferredOpenTask || firstOpenTask;
  const nextActiveTaskId =
    (serverActiveTask && getTaskIdString(serverActiveTask)) ||
    (fallbackOpenTask && getTaskIdString(fallbackOpenTask)) ||
    null;
  return {
    completedTaskIds,
    hasActiveTasks,
    serverActiveTask,
    nextActiveTaskId,
  };
}

function clearTaskLocalState(taskId) {
  const normalizedTaskId = normalizeTaskIdValue(taskId);
  if (!normalizedTaskId) return;
  if (taskCountdowns[normalizedTaskId]) {
    _clearTaskCountdown(normalizedTaskId);
    _debugLog(`Cleared countdown for task ${normalizedTaskId}`);
  }
  if (window.taskDeadlines[normalizedTaskId] !== undefined) {
    delete window.taskDeadlines[normalizedTaskId];
  }
  if (taskTextareaContents[normalizedTaskId] !== undefined) {
    delete taskTextareaContents[normalizedTaskId];
  }
  if (taskOptionsStates[normalizedTaskId] !== undefined) {
    delete taskOptionsStates[normalizedTaskId];
  }
  if (taskOptionSets[normalizedTaskId] !== undefined) {
    delete taskOptionSets[normalizedTaskId];
  }
  if (taskImages[normalizedTaskId] !== undefined) {
    delete taskImages[normalizedTaskId];
  }
  if (
    autoSubmitAttempted &&
    autoSubmitAttempted[normalizedTaskId] !== undefined
  ) {
    delete autoSubmitAttempted[normalizedTaskId];
  }
}

// Text typed for a question that closed before it was sent (it timed out, was answered in
// another window, the server restarted) is offered back above the answer box until it is restored
// or dismissed. This page empties the box when it sends an answer, so text still in it when the
// task on screen closes never went out from here.
let unsentText = "";
let unsentTextBarBound = false;

function rememberUnsentText(removedTaskIds, completedTaskIds) {
  let found = "";
  let foundOnScreen = false;
  for (const closedTaskIds of [removedTaskIds, completedTaskIds]) {
    const count =
      closedTaskIds && Number.isFinite(closedTaskIds.length)
        ? closedTaskIds.length
        : 0;
    for (let index = 0; index < count; index += 1) {
      if (!(index in closedTaskIds)) continue;
      const taskId = normalizeTaskIdValue(closedTaskIds[index]);
      if (!taskId) continue;
      const onScreen = taskId === activeTaskId;
      let typed = taskTextareaContents[taskId];
      if (onScreen) {
        const textarea = document.getElementById("feedback-text");
        if (textarea) typed = textarea.value;
      }
      if (typeof typed !== "string" || !typed.trim()) continue;
      if (!found || (onScreen && !foundOnScreen)) {
        found = typed;
        foundOnScreen = onScreen;
      }
    }
  }
  if (!found) return;
  unsentText = found;
  renderUnsentTextBar();
}

function unsentTextPreview(text) {
  const characters = Array.from(String(text).replace(/\s+/g, " ").trim());
  return characters.length > 80
    ? characters.slice(0, 79).join("") + "…"
    : characters.join("");
}

function renderUnsentTextBar() {
  if (typeof document === "undefined") return;
  const bar = document.getElementById("unsent-text-bar");
  if (!bar) return;
  const preview = document.getElementById("unsent-text-preview");
  if (preview) preview.textContent = unsentText ? unsentTextPreview(unsentText) : "";
  bar.hidden = !unsentText;
}

function restoreUnsentText() {
  const textarea = document.getElementById("feedback-text");
  if (!textarea || !unsentText) return;
  const current = textarea.value || "";
  textarea.value = current.trim()
    ? current.replace(/\s+$/, "") + "\n\n" + unsentText
    : unsentText;
  unsentText = "";
  renderUnsentTextBar();
  textarea.focus();
  const end = textarea.value.length;
  if (typeof textarea.setSelectionRange === "function") {
    textarea.setSelectionRange(end, end);
  }
  textarea.dispatchEvent(new Event("input", { bubbles: true }));
}

function dismissUnsentText() {
  unsentText = "";
  renderUnsentTextBar();
  const textarea = document.getElementById("feedback-text");
  if (textarea) textarea.focus();
}

function bindUnsentTextBar() {
  if (unsentTextBarBound || typeof document === "undefined") return;
  const restoreButton = document.getElementById("unsent-text-restore-btn");
  const dismissButton = document.getElementById("unsent-text-dismiss-btn");
  if (!restoreButton || !dismissButton) return;
  restoreButton.addEventListener("click", restoreUnsentText);
  dismissButton.addEventListener("click", dismissUnsentText);
  unsentTextBarBound = true;
}

function getDeepLinkedTaskIdFromUrl() {
  try {
    if (!window.location || !window.location.search) return "";
    const params = new URLSearchParams(window.location.search);

    const aiiaTest = (params.get("aiia_test") || "").trim().toLowerCase();
    if (aiiaTest === "1" || aiiaTest === "true" || aiiaTest === "yes") {
      // Only remember the request here. This runs while the file is evaluated, before app.js (which
      // defines _showToast) and before the language files, so a toast asked for here never came.
      barkTestOpenedPending = true;
      return "";
    }

    const raw =
      params.get("task_id") || params.get("taskId") || params.get("tid") || "";
    const taskId = String(raw).trim();

    return taskId.length <= 200 ? taskId : "";
  } catch (_e) {
    return "";
  }
}

// Toast after a Bark test notification opened the page (aiia_test=1): whoever tapped it sees that the
// whole way works. Called when the page starts (initMultiTaskSupport), when app.js and the language
// files are there. Once: the flag is cleared just before the toast is handed over, so a toast
// that fails does not come twice, and a start that finds no _showToast yet leaves the flag for the
// next one. A toast that fails must not fail the start.
// It stays 4 s instead of the default 1.8 s: it is the only sign of the whole test, and it comes up
// while the page is still drawing itself.
var BARK_TEST_TOAST_MS = 4000;

function announceBarkTestOpened() {
  if (!barkTestOpenedPending) return false;
  if (typeof _showToast !== "function") return false;
  var message = _t("status.barkTestOpened");
  if (!message || message === "status.barkTestOpened") {
    message = "You opened the Bark test push, and the page loaded fine.";
  }
  barkTestOpenedPending = false;
  try {
    _showToast(message, BARK_TEST_TOAST_MS);
  } catch (_e) {

  }
  return true;
}

function tryApplyDeepLinkedTask(tasks) {
  if (!pendingDeepLinkedTaskId || !Array.isArray(tasks) || tasks.length === 0) {
    return false;
  }

  const target = findOpenTaskById(tasks, pendingDeepLinkedTaskId);
  if (!target) {

    return false;
  }

  const targetTaskId = pendingDeepLinkedTaskId;
  pendingDeepLinkedTaskId = "";

  if (targetTaskId === activeTaskId) {
    loadTaskDetails(targetTaskId);
    return true;
  }

  _debugLog(`Deep link target task detected: ${targetTaskId}`);
  setTimeout(() => {
    switchTask(targetTaskId).catch((error) => {
      console.error("Deep link task switch failed:", error);
    });
  }, 0);
  return true;
}

async function fetchFeedbackPromptsFresh() {
  try {
    const resp = await fetchWithTimeout(
      "/api/get-feedback-prompts",
      { cache: "no-store" },
      10000,
    );
    if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    const data = await resp.json();
    if (data && data.status === "success" && data.config) {
      window.feedbackPrompts = data.config;
      feedbackPrompts = window.feedbackPrompts;

      if (data.meta && data.meta.config_file) {
        const el = document.getElementById("config-file-path");
        if (el) {
          el.value = data.meta.config_file;
          el.removeAttribute("data-i18n-value");
        }
      }
      return window.feedbackPrompts;
    }
  } catch (e) {
    console.warn(
      "Failed to fetch feedback prompts; using in-memory defaults:",
      e,
    );
  }
  return window.feedbackPrompts;
}

var TASKS_POLL_BASE_MS = 2000;
var TASKS_POLL_MAX_MS = 30000;
var TASKS_POLL_SSE_FALLBACK_MS = 30000;

var TASKS_POLL_TIMEOUT_MS = 6000;
var tasksPollBackoffMs = TASKS_POLL_BASE_MS;
var tasksPollAbortController = null;
var tasksPollVisibilityHandlerInstalled = false;

var _sseSource = null;
var _sseConnected = false;
var _sseReconnectTimer = null;
var _sseReconnectDelay = 1000;
var _sseOpenedAtMs = 0;
var _sseDebounceTimer = null;

// A stream that the server accepts and then drops at once must not restart the back-off: it goes
// back to 1 s only after a stream that lived this long (the VS Code host uses the same 10 s).
var SSE_STABLE_CONNECTION_MS = 10000;

// Max delay between reconnect attempts while the server is unreachable. A
// server that is down refuses at once, so an attempt every 5 s costs next to nothing, and the
// first question after the server is started again reaches the page within seconds instead of up
// to 30 s later. A server that accepts the stream and drops it at once costs a stream and a list
// read per attempt, so after an opened stream the back-off keeps its old 30 s cap.
var SSE_RECONNECT_MAX_MS = 5000;
var SSE_RECONNECT_MAX_AFTER_DROP_MS = 30000;

var SSE_SHARED_CHANNEL_NAME = "aiia:sse:v1";
var SSE_SHARED_ELECTION_DELAY_MS = 160;
var SSE_SHARED_LEADER_STALE_MS = 5000;
var SSE_SHARED_LEADER_HEARTBEAT_MS = 2000;
var _sseSharedChannel = null;
var _sseSharedClientId = "";
var _sseSharedLeaderId = null;
var _sseSharedLeaderSeenAtMs = 0;
var _sseSharedIsLeader = false;
var _sseSharedElectionTimer = null;
var _sseSharedWatchdogTimer = null;
var _sseSharedLeaderHeartbeatTimer = null;

var SSE_STATUS_CONNECTED = "connected";
var SSE_STATUS_RECONNECTING = "reconnecting";
var SSE_STATUS_DISCONNECTED = "disconnected";

// "Disconnected" once the reconnect delay is this long: the cap while the server is down. After a
// dropped stream the delay goes on to 30 s, and the status stays "Disconnected".
var SSE_STATUS_DISCONNECTED_DELAY_MS = SSE_RECONNECT_MAX_MS;

function _resolveSseStatusLabel(state) {
  var key;
  var fallback;
  if (state === SSE_STATUS_CONNECTED) {
    key = "page.sseStatus.connected";
    fallback = "Connected. Live updates are on.";
  } else if (state === SSE_STATUS_RECONNECTING) {
    key = "page.sseStatus.reconnecting";
    fallback = "Reconnecting…";
  } else {
    key = "page.sseStatus.disconnected";
    fallback = "Disconnected. Retrying automatically.";
  }
  var v;
  if (key === "page.sseStatus.connected") {
    v = _t("page.sseStatus.connected");
  } else if (key === "page.sseStatus.reconnecting") {
    v = _t("page.sseStatus.reconnecting");
  } else {
    v = _t("page.sseStatus.disconnected");
  }
  return typeof v === "string" && v.length > 0 && v !== key ? v : fallback;
}

// What the pill says.  "Reconnecting…" is short enough to be both the words and the
// description above (the tooltip and the screen reader); the other states have a short form of
// their own.  The words used to stay "Live" in every state, so the pill, which is shown only while
// the stream is down, said "Live" in red.  The key goes onto the element too, so a change of
// language translates the words that belong to the state the pill is in.
function _sseStatusWords(state) {
  var key;
  var fallback;
  var v;
  if (state === SSE_STATUS_CONNECTED) {
    key = "page.sseStatus.label";
    fallback = "Live";
    v = _t("page.sseStatus.label");
  } else if (state === SSE_STATUS_RECONNECTING) {
    key = "page.sseStatus.reconnecting";
    fallback = "Reconnecting…";
    v = _t("page.sseStatus.reconnecting");
  } else {
    key = "page.sseStatus.labelDisconnected";
    fallback = "Offline";
    v = _t("page.sseStatus.labelDisconnected");
  }
  return {
    key: key,
    text: typeof v === "string" && v.length > 0 && v !== key ? v : fallback,
  };
}

function _setSseStatus(state) {
  if (typeof document === "undefined") return;
  var el = document.getElementById("sse-status-indicator");
  if (!el) return;
  el.setAttribute("data-sse-state", state);

  var label = _resolveSseStatusLabel(state);
  el.setAttribute("title", label);
  el.setAttribute("aria-label", label);

  var stateKey =
    state === SSE_STATUS_CONNECTED
      ? "page.sseStatus.connected"
      : state === SSE_STATUS_RECONNECTING
        ? "page.sseStatus.reconnecting"
        : "page.sseStatus.disconnected";
  el.setAttribute("data-i18n-title", stateKey);
  el.setAttribute("data-i18n-aria-label", stateKey);

  var words = el.querySelector(".sse-status-label");
  if (words) {
    var shown = _sseStatusWords(state);
    words.setAttribute("data-i18n", shown.key);
    words.textContent = shown.text;
  }
}

var _suppressConfigChangedToastUntilMs = 0;

function _isConfigChangedToastSuppressed() {
  if (
    !_suppressConfigChangedToastUntilMs ||
    typeof Date === "undefined" ||
    typeof Date.now !== "function"
  ) {
    return false;
  }
  return Date.now() < _suppressConfigChangedToastUntilMs;
}

if (typeof window !== "undefined") {
  window.suppressLocalConfigChangedEcho = function (ms) {
    if (typeof Date === "undefined" || typeof Date.now !== "function") return 0;
    var durationMs = typeof ms === "number" && ms > 0 ? ms : 5000;
    var until = Date.now() + durationMs;
    if (until > _suppressConfigChangedToastUntilMs) {
      _suppressConfigChangedToastUntilMs = until;
    }
    return _suppressConfigChangedToastUntilMs;
  };

  window.__aiiaResetConfigChangedSuppression = function () {
    _suppressConfigChangedToastUntilMs = 0;
  };
}

var _lastEventId = null;

function _connectDirectSSE(sharedLeaderMode) {
  if (typeof EventSource === "undefined") return;
  if (_sseSource) {
    try {
      _sseSource.close();
    } catch (_) {

    }
    _sseSource = null;
    _sseOpenedAtMs = 0;
  }

  var sseUrl = "/api/events";
  if (_lastEventId) {
    var sep = sseUrl.indexOf("?") >= 0 ? "&" : "?";
    sseUrl += sep + "last_event_id=" + encodeURIComponent(_lastEventId);
  }
  var source = new EventSource(sseUrl);
  _sseSource = source;

  source.onopen = function () {
    if (_sseSource !== source) return;
    _sseConnected = true;
    _sseOpenedAtMs = _sseNowMs();
    _debugLog("SSE connected; polling degraded to safety-net mode (30s)");
    tasksPollBackoffMs = TASKS_POLL_SSE_FALLBACK_MS;
    if (tasksPollingTimer) {
      clearTimeout(tasksPollingTimer);
      scheduleNextTasksPoll(TASKS_POLL_SSE_FALLBACK_MS);
    }

    _setSseStatus(SSE_STATUS_CONNECTED);
    if (sharedLeaderMode) {
      _postSseSharedMessage({ kind: "open", leaderId: _sseSharedClientId });
    }

    // The stream only carries what happens from now on, and the replay behind
    // last_event_id cannot be relied on (a restarted server numbers its events from 1 again),
    // so what happened before the subscription is read once, from the list itself.
    _scheduleSharedSseFetch("sse-open", 0);
  };

  source.addEventListener("task_changed", function (e) {
    if (_sseSource !== source) return;

    if (e && typeof e.lastEventId === "string" && e.lastEventId !== "") {
      _lastEventId = e.lastEventId;
    }
    _debugSseTaskChanged(e && typeof e.data === "string" ? e.data : "{}");

    _scheduleSharedSseFetch("sse", 80);
    if (sharedLeaderMode) {
      _postSseSharedMessage({
        kind: "event",
        eventType: "task_changed",
        data: e && typeof e.data === "string" ? e.data : "",
        eventLastEventId:
          e && typeof e.lastEventId === "string" ? e.lastEventId : "",
      });
    }
  });

  source.addEventListener("gap_warning", function (e) {
    if (_sseSource !== source) return;
    _debugLog("SSE gap_warning received, fetching tasks for full resync");
    _debugSseDetail(
      "SSE gap_warning detail:",
      e && typeof e.data === "string" ? e.data : "{}",
    );
    _scheduleSharedSseFetch("sse-gap", 0);
    if (sharedLeaderMode) {
      _postSseSharedMessage({
        kind: "event",
        eventType: "gap_warning",
        data: e && typeof e.data === "string" ? e.data : "",
      });
    }
  });

  source.addEventListener("config_changed", function (e) {
    if (_sseSource !== source) return;
    _debugLog("SSE config_changed received");

    var fallbackHint =
      "The config file changed. Refresh the page to see the latest content.";
    var hint = _t("status.configChangedReload");
    if (!hint || hint === "status.configChangedReload") {
      hint = fallbackHint;
    }
    try {
      var detail = JSON.parse(e && e.data ? e.data : "{}");
      _debugLog("SSE config_changed detail:", detail);

      if (
        hint === fallbackHint &&
        detail &&
        typeof detail.hint === "string" &&
        detail.hint
      ) {
        hint = detail.hint;
      }
    } catch (_) {

    }
    if (_isConfigChangedToastSuppressed()) {
      _debugLog(
        "SSE config_changed toast suppressed (local-save echo window active)",
      );
      return;
    }

    if (typeof _showToast === "function") {
      try {
        _showToast(hint);
      } catch (_) {

      }
    } else if (typeof console !== "undefined" && console && console.info) {
      try {
        console.info("[aiia] config_changed:", hint);
      } catch (_) {

      }
    }
    if (sharedLeaderMode) {
      _postSseSharedMessage({
        kind: "event",
        eventType: "config_changed",
        data: e && typeof e.data === "string" ? e.data : "",
      });
    }
  });

  source.addEventListener("heartbeat", function (e) {
    if (_sseSource !== source) return;
    _debugSseDetail(
      "SSE heartbeat:",
      e && typeof e.data === "string" ? e.data : "{}",
    );
    if (sharedLeaderMode) {
      _postSseSharedMessage({
        kind: "event",
        eventType: "heartbeat",
        data: e && typeof e.data === "string" ? e.data : "",
      });
    }
  });

  source.onerror = function () {
    if (_sseSource !== source) return;
    _sseConnected = false;
    var streamOpened = _sseOpenedAtMs > 0;
    _settleSseBackoff();
    try {
      source.close();
    } catch (_) {

    }
    _sseSource = null;
    _debugLog(
      "SSE disconnected; falling back to short-interval polling, reconnecting in " +
        _sseReconnectDelay / 1000 +
        "s",
    );
    tasksPollBackoffMs = TASKS_POLL_BASE_MS;
    if (tasksPollingTimer) {
      clearTimeout(tasksPollingTimer);
      scheduleNextTasksPoll(0);
    }
    if (_sseReconnectTimer) clearTimeout(_sseReconnectTimer);
    // Hidden tabs reconnect too. Polling stops when hidden, so the stream is
    // the only way it hears of a new task; a timer set from this event handler is not throttled by
    // Chrome beyond its 1 s alignment, even in a long-hidden tab.
    _sseReconnectTimer = setTimeout(function () {
      if (sharedLeaderMode && !_sseSharedIsLeader) return;
      _connectDirectSSE(sharedLeaderMode);
    }, _sseReconnectDelay);
    if (sharedLeaderMode) {
      _postSseSharedMessage({
        kind: "error",
        reconnectInMs: _sseReconnectDelay,
      });
    }

    _setSseStatus(
      _sseReconnectDelay >= SSE_STATUS_DISCONNECTED_DELAY_MS
        ? SSE_STATUS_DISCONNECTED
        : SSE_STATUS_RECONNECTING,
    );
    _sseReconnectDelay = Math.min(
      streamOpened ? SSE_RECONNECT_MAX_AFTER_DROP_MS : SSE_RECONNECT_MAX_MS,
      _sseReconnectDelay * 2,
    );
  };
}

function _sseNowMs() {
  if (typeof Date !== "undefined" && typeof Date.now === "function") {
    return Date.now();
  }
  return new Date().getTime();
}

function _settleSseBackoff() {
  var openedAt = _sseOpenedAtMs;
  _sseOpenedAtMs = 0;
  if (openedAt > 0 && _sseNowMs() - openedAt >= SSE_STABLE_CONNECTION_MS) {
    _sseReconnectDelay = 1000;
  }
}

function _makeSseSharedClientId() {
  var randomPart = "fallback";
  try {
    randomPart = Math.random().toString(36).slice(2, 10);
  } catch (_) {

  }
  return "tab-" + _sseNowMs().toString(36) + "-" + randomPart;
}

function _getBroadcastChannelCtor() {
  try {
    if (
      typeof window !== "undefined" &&
      typeof window.BroadcastChannel === "function"
    ) {
      return window.BroadcastChannel;
    }
    if (typeof BroadcastChannel === "function") return BroadcastChannel;
  } catch (_) {

  }
  return null;
}

function _postSseSharedMessage(message) {
  try {
    if (!_sseSharedChannel || typeof _sseSharedChannel.postMessage !== "function") {
      return;
    }
    message.clientId = _sseSharedClientId;
    message.ts = _sseNowMs();
    if (_lastEventId) message.lastEventId = _lastEventId;
    _sseSharedChannel.postMessage(message);
  } catch (_) {

  }
}

function _closeSseSource() {
  if (_sseSource) {
    try {
      _sseSource.close();
    } catch (_) {

    }
    _sseSource = null;
  }
  _sseOpenedAtMs = 0;
}

function _markSharedSseConnected() {
  _sseConnected = true;
  _sseReconnectDelay = 1000;
  tasksPollBackoffMs = TASKS_POLL_SSE_FALLBACK_MS;
  if (tasksPollingTimer) {
    clearTimeout(tasksPollingTimer);
    scheduleNextTasksPoll(TASKS_POLL_SSE_FALLBACK_MS);
  }
  _setSseStatus(SSE_STATUS_CONNECTED);
}

function _updateSharedLastEventId(lastEventId) {
  if (typeof lastEventId !== "string" || lastEventId === "") return;
  var nextNum = Number(lastEventId);
  var prevNum = _lastEventId ? Number(_lastEventId) : NaN;
  if (
    !Number.isFinite(nextNum) ||
    !Number.isFinite(prevNum) ||
    nextNum >= prevNum
  ) {
    _lastEventId = lastEventId;
  }
}

function _scheduleSharedSseFetch(reason, delayMs) {
  if (_sseDebounceTimer) clearTimeout(_sseDebounceTimer);

  if (typeof document !== "undefined" && document.hidden) {
    fetchAndApplyTasks(reason);
    return;
  }
  _sseDebounceTimer = setTimeout(function () {
    _sseDebounceTimer = null;
    fetchAndApplyTasks(reason);
  }, Math.max(0, delayMs || 0));
}

function _consumeSharedSseEvent(message) {
  if (!message || _sseSharedIsLeader) return;
  _sseSharedLeaderSeenAtMs = _sseNowMs();
  var eventType = String(message.eventType || "");
  var data = typeof message.data === "string" ? message.data : "";
  var lastEventId =
    typeof message.eventLastEventId === "string"
      ? message.eventLastEventId
      : typeof message.lastEventId === "string"
        ? message.lastEventId
        : "";

  if (eventType === "task_changed") {
    _updateSharedLastEventId(lastEventId);
    _debugSseTaskChanged(data);
    _scheduleSharedSseFetch("sse", 80);
  } else if (eventType === "gap_warning") {
    _debugLog("SSE gap_warning received, fetching tasks for full resync");
    _debugSseDetail("SSE gap_warning detail:", data);
    _scheduleSharedSseFetch("sse-gap", 0);
  } else if (eventType === "config_changed") {

    var fallbackHint =
      "The config file changed. Refresh the page to see the latest content.";
    var hint = _t("status.configChangedReload");
    if (!hint || hint === "status.configChangedReload") hint = fallbackHint;
    try {
      var cfgDetail = JSON.parse(data || "{}");
      _debugLog("SSE config_changed detail:", cfgDetail);
      if (
        hint === fallbackHint &&
        cfgDetail &&
        typeof cfgDetail.hint === "string" &&
        cfgDetail.hint
      ) {
        hint = cfgDetail.hint;
      }
    } catch (_) {

    }
    if (!_isConfigChangedToastSuppressed()) {
      if (typeof _showToast === "function") {
        try {
          _showToast(hint);
        } catch (_) {

        }
      } else if (typeof console !== "undefined" && console && console.info) {
        try {
          console.info("[aiia] config_changed:", hint);
        } catch (_) {

        }
      }
    }
  } else if (eventType === "heartbeat") {
    _debugSseDetail("SSE heartbeat:", data);
  }
}

function _broadcastSseLeader() {
  _postSseSharedMessage({
    kind: "leader",
    leaderId: _sseSharedClientId,
  });
}

function _stepDownFromSseLeader(leaderId) {
  _sseSharedIsLeader = false;
  _sseSharedLeaderId = leaderId || _sseSharedLeaderId;
  _sseSharedLeaderSeenAtMs = _sseNowMs();
  if (_sseSharedLeaderHeartbeatTimer) {
    clearInterval(_sseSharedLeaderHeartbeatTimer);
    _sseSharedLeaderHeartbeatTimer = null;
  }
  _closeSseSource();
  _markSharedSseConnected();
}

function _becomeSseLeader() {
  if (!_sseSharedChannel) {
    _connectDirectSSE(false);
    return;
  }
  _sseSharedIsLeader = true;
  _sseSharedLeaderId = _sseSharedClientId;
  _sseSharedLeaderSeenAtMs = _sseNowMs();
  _broadcastSseLeader();
  if (_sseSharedLeaderHeartbeatTimer) {
    clearInterval(_sseSharedLeaderHeartbeatTimer);
  }
  _sseSharedLeaderHeartbeatTimer = setInterval(function () {
    if (_sseSharedIsLeader) _broadcastSseLeader();
  }, SSE_SHARED_LEADER_HEARTBEAT_MS);
  _connectDirectSSE(true);
}

function _scheduleSseLeaderElection(delayMs) {
  if (_sseSharedElectionTimer) clearTimeout(_sseSharedElectionTimer);
  _sseSharedElectionTimer = setTimeout(function () {
    _sseSharedElectionTimer = null;
    if (!_sseSharedChannel) return;
    if (
      _sseSharedLeaderId &&
      _sseNowMs() - _sseSharedLeaderSeenAtMs < SSE_SHARED_LEADER_STALE_MS
    ) {
      return;
    }
    _becomeSseLeader();
  }, Math.max(0, delayMs || SSE_SHARED_ELECTION_DELAY_MS));
}

function _handleSseLeaderMessage(message) {
  var leaderId =
    message && message.leaderId
      ? String(message.leaderId)
      : String((message && message.clientId) || "");
  if (!leaderId || leaderId === _sseSharedClientId) return;
  _updateSharedLastEventId(
    message && typeof message.lastEventId === "string"
      ? message.lastEventId
      : "",
  );

  if (_sseSharedIsLeader) {

    if (leaderId < _sseSharedClientId) {
      _stepDownFromSseLeader(leaderId);
    } else {
      _broadcastSseLeader();
    }
    return;
  }

  var joining = _sseSharedLeaderId !== leaderId;
  _sseSharedLeaderId = leaderId;
  _sseSharedLeaderSeenAtMs = _sseNowMs();
  _markSharedSseConnected();
  // a hidden page does not poll, so one that joins a tab group before it has read any list
  // reads it once now; the leader's stream only carries what happens from here on. A page in
  // front polls, and heartbeats never fetch the list.
  if (
    joining &&
    !hasLoadedTaskSnapshot &&
    typeof document !== "undefined" &&
    document.hidden
  ) {
    _scheduleSharedSseFetch("sse-open", 0);
  }
}

function _onSseSharedMessage(event) {
  var message = event && event.data ? event.data : null;
  if (!message || typeof message !== "object") return;
  if (message.clientId && String(message.clientId) === _sseSharedClientId) {
    return;
  }
  var kind = String(message.kind || "");
  if (kind === "hello") {
    _updateSharedLastEventId(
      typeof message.lastEventId === "string" ? message.lastEventId : "",
    );
    if (_sseSharedIsLeader) _broadcastSseLeader();
  } else if (kind === "leader" || kind === "open") {
    _handleSseLeaderMessage(message);
    // The leader's stream has just opened, and that is the moment to read the list again.
    // Its heartbeat ("leader") comes every few seconds and must not cause a read.
    if (kind === "open" && !_sseSharedIsLeader) {
      _scheduleSharedSseFetch("sse-open", 0);
    }
  } else if (kind === "leader_gone") {
    var goneId = message.leaderId ? String(message.leaderId) : "";
    if (!goneId || goneId === _sseSharedLeaderId) {
      _sseSharedLeaderId = null;
      _sseSharedLeaderSeenAtMs = 0;
      _sseConnected = false;
      _setSseStatus(SSE_STATUS_RECONNECTING);
      _scheduleSseLeaderElection(50);
    }
  } else if (kind === "event") {
    _consumeSharedSseEvent(message);
  } else if (kind === "error" && !_sseSharedIsLeader) {
    _sseConnected = false;
    tasksPollBackoffMs = TASKS_POLL_BASE_MS;
    _setSseStatus(SSE_STATUS_RECONNECTING);
    if (tasksPollingTimer) {
      clearTimeout(tasksPollingTimer);
      scheduleNextTasksPoll(0);
    }
  }
}

function _startSseSharedWatchdog() {
  if (_sseSharedWatchdogTimer) clearInterval(_sseSharedWatchdogTimer);
  _sseSharedWatchdogTimer = setInterval(function () {
    if (!_sseSharedChannel || _sseSharedIsLeader) return;
    if (
      !_sseSharedLeaderId ||
      _sseNowMs() - _sseSharedLeaderSeenAtMs > SSE_SHARED_LEADER_STALE_MS
    ) {
      _sseSharedLeaderId = null;
      _sseSharedLeaderSeenAtMs = 0;
      _sseConnected = false;
      _setSseStatus(SSE_STATUS_RECONNECTING);
      _scheduleSseLeaderElection(0);
    }
  }, Math.max(1000, Math.floor(SSE_SHARED_LEADER_STALE_MS / 2)));
}

function _connectSharedSSE() {
  var BroadcastChannelCtor = _getBroadcastChannelCtor();
  if (!BroadcastChannelCtor) {
    _connectDirectSSE(false);
    return;
  }
  try {
    if (!_sseSharedClientId) _sseSharedClientId = _makeSseSharedClientId();
    if (_sseSharedChannel) {
      _postSseSharedMessage({ kind: "hello" });
      _scheduleSseLeaderElection(SSE_SHARED_ELECTION_DELAY_MS);
      _startSseSharedWatchdog();
      return;
    }
    _sseSharedChannel = new BroadcastChannelCtor(SSE_SHARED_CHANNEL_NAME);
    _sseSharedChannel.onmessage = _onSseSharedMessage;
    _postSseSharedMessage({ kind: "hello" });
    _scheduleSseLeaderElection(SSE_SHARED_ELECTION_DELAY_MS);
    _startSseSharedWatchdog();
  } catch (_) {
    _sseSharedChannel = null;
    _connectDirectSSE(false);
  }
}

function _connectSSE() {
  if (typeof EventSource === "undefined") return;
  if (_getBroadcastChannelCtor()) {
    _connectSharedSSE();
  } else {
    _connectDirectSSE(false);
  }
}

function _disconnectSSE() {
  if (_sseReconnectTimer) {
    clearTimeout(_sseReconnectTimer);
    _sseReconnectTimer = null;
  }
  if (_sseDebounceTimer) {
    clearTimeout(_sseDebounceTimer);
    _sseDebounceTimer = null;
  }
  if (_sseSharedElectionTimer) {
    clearTimeout(_sseSharedElectionTimer);
    _sseSharedElectionTimer = null;
  }
  if (_sseSharedWatchdogTimer) {
    clearInterval(_sseSharedWatchdogTimer);
    _sseSharedWatchdogTimer = null;
  }
  if (_sseSharedLeaderHeartbeatTimer) {
    clearInterval(_sseSharedLeaderHeartbeatTimer);
    _sseSharedLeaderHeartbeatTimer = null;
  }
  if (_sseSharedIsLeader) {
    _postSseSharedMessage({
      kind: "leader_gone",
      leaderId: _sseSharedClientId,
    });
  }
  _sseSharedIsLeader = false;
  _sseSharedLeaderId = null;
  _sseSharedLeaderSeenAtMs = 0;
  if (_sseSharedChannel) {
    try {
      _sseSharedChannel.close();
    } catch (_) {

    }
    _sseSharedChannel = null;
  }
  _closeSseSource();
  _sseConnected = false;

  _setSseStatus(SSE_STATUS_CONNECTED);
}

function getNextBackoffMs(currentMs) {
  var next = Math.min(TASKS_POLL_MAX_MS, Math.round(currentMs * 1.7));
  var jitter = Math.round(next * 0.1 * Math.random());
  return next + jitter;
}

// The Web UI answered 401. On a Web UI that listens beyond this computer that means the sign-in of
// this browser is over: the token was changed, or the cookie is gone. Every later request gets the
// same answer and the task stream cannot reconnect, so the page would stay as it is, with its last
// question and a "reconnecting" badge, until somebody reloaded it by hand. The reload shows the
// sign-in form.
//
// The page reloads by itself only when nothing is lost with it. What the reviewer typed (in any
// task) and the images they added are theirs: then the page says what happened and the next task
// list read decides again. A reload happens at most once in SIGN_IN_RELOAD_GAP_MS. The time is kept
// in sessionStorage so that it holds across the reload itself: a proxy that answers 401 for the API
// and serves the page would otherwise make a loop of it.
var SIGN_IN_RELOAD_GAP_MS = 30 * 1000;
var SIGN_IN_NOTICE_GAP_MS = 60 * 1000;
var SIGN_IN_RELOAD_MARK_KEY = "aiia.signInReloadAt";
var _signInReloadAtMs = 0;
var _signInNoticeAtMs = 0;

function _hasTypedInput() {
  var textarea = document.getElementById("feedback-text");
  if (textarea && String(textarea.value || "").trim()) return true;
  if (
    typeof selectedImages !== "undefined" &&
    selectedImages &&
    selectedImages.length > 0
  ) {
    return true;
  }
  // The box on screen was read above; what is stored for its task is older than the box.
  var typedIds = Object.keys(taskTextareaContents);
  for (var typedIndex = 0; typedIndex < typedIds.length; typedIndex += 1) {
    var typedId = typedIds[typedIndex];
    if (typedId === String(activeTaskId)) continue;
    if (String(taskTextareaContents[typedId] || "").trim()) return true;
  }
  var imageIds = Object.keys(taskImages);
  for (var imageIndex = 0; imageIndex < imageIds.length; imageIndex += 1) {
    var imageId = imageIds[imageIndex];
    if (imageId === String(activeTaskId)) continue;
    var stored = taskImages[imageId];
    if (stored && stored.length > 0) return true;
  }
  return false;
}

// A time that is in the future was written by a clock that has been set back: it holds nothing.
function _withinGap(since, now, gapMs) {
  return since > 0 && now >= since && now - since < gapMs;
}

function _signInReloadAllowed(now) {
  var last = _signInReloadAtMs;
  try {
    var stored = Number(window.sessionStorage.getItem(SIGN_IN_RELOAD_MARK_KEY));
    if (Number.isFinite(stored) && stored > last) last = stored;
  } catch (_e) {

  }
  return !_withinGap(last, now, SIGN_IN_RELOAD_GAP_MS);
}

function noteSignInEnded() {
  var now = Date.now();
  if (!_hasTypedInput() && _signInReloadAllowed(now)) {
    _signInReloadAtMs = now;
    try {
      window.sessionStorage.setItem(SIGN_IN_RELOAD_MARK_KEY, String(now));
    } catch (_e) {

    }
    window.location.reload();
    return;
  }
  if (_withinGap(_signInNoticeAtMs, now, SIGN_IN_NOTICE_GAP_MS)) return;
  _signInNoticeAtMs = now;
  if (typeof showStatus === "function") {
    showStatus(_t("status.signInEnded"), "error");
  }
}

async function fetchAndApplyTasks(reason) {

  var sseDriven =
    reason === "sse" || reason === "sse-gap" || reason === "sse-open";
  if (typeof document !== "undefined" && document.hidden && !sseDriven) {
    return false;
  }

  if (isManualSwitching) {
    holdTaskListReadUntilSwitchSettles(reason);
    return false;
  }
  const switchSeqAtRequest = manualSwitchSeq;

  try {
    if (
      tasksPollAbortController &&
      typeof tasksPollAbortController.abort === "function"
    ) {
      tasksPollAbortController.abort();
    }
  } catch (e) {

  }

  let currentTasksPollController = null;
  if (typeof AbortController !== "undefined") {
    tasksPollAbortController = new AbortController();
    currentTasksPollController = tasksPollAbortController;
  } else {
    tasksPollAbortController = null;
  }

  const fetchOptions = {
    cache: "no-store",
  };
  if (currentTasksPollController) {
    fetchOptions.signal = currentTasksPollController.signal;
  }

  let tasksTimeoutId = null;
  if (currentTasksPollController) {
    tasksTimeoutId = setTimeout(() => {
      try {
        if (currentTasksPollController) {
          currentTasksPollController.abort();
        }
      } catch (e) {

      }
    }, TASKS_POLL_TIMEOUT_MS);
  }

  try {
    const response = await fetch("/api/tasks", fetchOptions);
    if (response.status === 401) {
      noteSignInEnded();
      return false;
    }
    if (!response.ok) {
      throw new Error(`HTTP ${response.status}`);
    }
    const data = await response.json();

    if (isManualSwitching || switchSeqAtRequest !== manualSwitchSeq) {
      if (isManualSwitching) {
        holdTaskListReadUntilSwitchSettles(reason);
      } else {
        // The switch settled while this list was on its way: nothing is held, read it again now.
        setTimeout(() => fetchAndApplyTasks(reason), 0);
      }
      return false;
    }

    if (data.success) {

      // A live service answered. A page that says "service stopped" learns here that it is back
      // (it also leaves that card when a task is shown, in showContentPage).
      if (typeof noteServiceAnswered === "function") noteServiceAnswered();

      if (data.server_time) {
        const localTime = Date.now() / 1000;
        window.serverTimeOffset = data.server_time - localTime;

        if (Math.abs(window.serverTimeOffset) > 1) {
          _debugLog(
            `Server time offset: ${window.serverTimeOffset.toFixed(2)}s`,
          );
        }
      }

      if (data.tasks) {
        const taskCount = data.tasks.length;
        for (let index = 0; index < taskCount; index += 1) {
          if (!(index in data.tasks)) continue;
          const task = data.tasks[index];
          if (task.deadline) {
            window.taskDeadlines[task.task_id] = task.deadline;
          }

          if (
            taskCountdowns &&
            taskCountdowns[task.task_id] &&
            task.status !== "completed"
          ) {
            if (typeof task.auto_resubmit_timeout === "number") {

              if (task.auto_resubmit_timeout <= 0) {
                _clearTaskCountdown(task.task_id);
                delete window.taskDeadlines[task.task_id];
              } else {
                taskCountdowns[task.task_id].timeout =
                  task.auto_resubmit_timeout;
              }
            }
            if (
              typeof task.remaining_time === "number" &&
              taskCountdowns[task.task_id]
            ) {
              taskCountdowns[task.task_id].remaining = task.remaining_time;
            }
          }
        }
      }

      updateTasksList(data.tasks);
      updateTasksStats(data.stats);
      if (reason) {
        console.debug(`Task list updated: ${reason}`);
      }
      return true;
    }

    return false;
  } catch (error) {

    if (error && (error.name === "AbortError" || error.code === 20)) {
      return false;
    }
    console.error("Failed to fetch task list:", error);
    return false;
  } finally {

    if (tasksTimeoutId !== null) {
      try {
        clearTimeout(tasksTimeoutId);
      } catch (e) {

      }
      tasksTimeoutId = null;
    }

    if (tasksPollAbortController === currentTasksPollController) {
      tasksPollAbortController = null;
    }
  }
}

function scheduleNextTasksPoll(delayMs) {
  if (tasksPollingTimer) {
    clearTimeout(tasksPollingTimer);
    tasksPollingTimer = null;
  }
  tasksPollingTimer = setTimeout(
    async () => {
      const ok = await fetchAndApplyTasks("poll");
      if (ok) {
        // While SSE is connected the poll stays a 30 s safety net (what changes is pushed
        // as task_changed). This used to go back to 2 s on every success, so the 30 s that
        // onopen sets lasted only until the first poll and a connected page polled every 2 s.
        tasksPollBackoffMs = _sseConnected
          ? TASKS_POLL_SSE_FALLBACK_MS
          : TASKS_POLL_BASE_MS;
      } else {
        tasksPollBackoffMs = getNextBackoffMs(tasksPollBackoffMs);
      }
      scheduleNextTasksPoll(tasksPollBackoffMs);
    },
    Math.max(0, delayMs),
  );
}

function startTasksPolling() {
  const hidden = typeof document !== "undefined" && document.hidden;
  if (hidden) {
    // A page that starts in the background still listens; the offline page reloads it the
    // moment the server answers, often in a background tab, and the stream is how a hidden page
    // hears of a new task. Polling waits until the page is shown.
    if (!_sseSource && !_sseSharedChannel && !_sseReconnectTimer) {
      _connectSSE();
    }
  } else {
    stopTasksPolling();

    _connectSSE();

    tasksPollBackoffMs = _sseConnected
      ? TASKS_POLL_SSE_FALLBACK_MS
      : TASKS_POLL_BASE_MS;
    scheduleNextTasksPoll(0);
  }

  if (!tasksPollVisibilityHandlerInstalled && typeof document !== "undefined") {
    tasksPollVisibilityHandlerInstalled = true;
    document.addEventListener("visibilitychange", function () {
      if (document.hidden) {

        stopTasksPolling({ keepSse: true });
        stopTasksHealthCheck();
      } else {
        startTasksPolling();
        startTasksHealthCheck();
      }
    });
    window.addEventListener("beforeunload", function () {
      stopTasksPolling();

      stopTasksHealthCheck();
    });

    try {
      if (typeof window !== "undefined" && window.addEventListener) {
        // A visible page restarts polling and the stream; a hidden page only re-opens its stream
        // (startTasksPolling).
        window.addEventListener("online", function () {
          _debugLog(
            "Browser back online; restarting polling + SSE for fast recovery",
          );
          startTasksPolling();
          startTasksHealthCheck();
        });
      }
    } catch (_e) {

    }

    try {
      if (typeof window !== "undefined" && window.addEventListener) {
        window.addEventListener("pageshow", function (e) {
          if (!e || !e.persisted) return;
          _debugLog(
            "Page restored from BFCache; restarting polling + SSE for fast recovery",
          );
          startTasksPolling();
          startTasksHealthCheck();
        });
      }
    } catch (_e) {

    }
  }

  _debugLog(
    hidden
      ? "Page hidden; SSE listens, task polling waits until the page is shown"
      : "Task polling started (SSE preferred + polling safety-net)",
  );
}

function stopTasksPolling(options) {
  if (tasksPollingTimer) {
    clearTimeout(tasksPollingTimer);
    tasksPollingTimer = null;
  }

  try {
    if (
      tasksPollAbortController &&
      typeof tasksPollAbortController.abort === "function"
    ) {
      tasksPollAbortController.abort();
    }
  } catch (e) {

  } finally {
    tasksPollAbortController = null;
  }

  if (!(options && options.keepSse)) {
    _disconnectSSE();
  }
}

function startTasksHealthCheck() {

  if (window.tasksHealthCheckTimer) {
    return;
  }
  window.tasksHealthCheckTimer = setInterval(function () {

    if (typeof document !== "undefined" && document.hidden) return;
    if (!tasksPollingTimer) {
      console.warn("Task polling stopped; auto-restarting");
      startTasksPolling();
    }
    if (!_sseConnected && !_sseReconnectTimer) {
      _connectSSE();
    }
  }, 30000);
}

function stopTasksHealthCheck() {
  if (window.tasksHealthCheckTimer) {
    clearInterval(window.tasksHealthCheckTimer);
    window.tasksHealthCheckTimer = null;
  }
}

let isManualSwitching = false;
let manualSwitchingTimer = null;
const MANUAL_SWITCH_LOCK_MS = 200;
// The lock lasts until the server has answered the activation (and MANUAL_SWITCH_LOCK_MS have
// passed), but never longer than this (the activation request itself gives up after 10 s).
const MANUAL_SWITCH_LOCK_MAX_MS = 15000;
// Counts manual switches. A task list asked for before a switch still names the task that was
// active then, and applied after it would take the switch back.
let manualSwitchSeq = 0;
// The read a switch held back or threw away, made once the switch has settled; "sse" when one
// of them came from the stream, which a page in the background still follows.
let taskListReadAfterSwitch = "";

function holdTaskListReadUntilSwitchSettles(reason) {
  if (reason === "sse" || reason === "sse-gap" || reason === "sse-open") {
    taskListReadAfterSwitch = "sse";
  } else if (!taskListReadAfterSwitch) {
    taskListReadAfterSwitch = "switch-settled";
  }
}

Object.defineProperty(window, "isManualSwitching", {
  get: () => isManualSwitching,
  set: (val) => {
    isManualSwitching = val;
  },
  configurable: true,
});

// What a notification can say of a new request: the words of its prompt, as the task list
// carries them (the first 100 characters, untouched: how long they are says whether they were cut).
// ``notifyNewTasks`` turns them into one line; a task without a usable prompt says nothing.
function _newTaskSummary(task) {
  const prompt = task && typeof task.prompt === "string" ? task.prompt : "";
  return prompt.trim() ? prompt : "";
}

// The offline page writes this just before it reloads the page because the server answers
// again (offline.html, markRecovered). The tasks the first list then holds arrived while nothing
// was listening, so they are announced instead of being taken for what the user has already seen.
var OFFLINE_RECOVERY_MARK_KEY = "aiia:offline-recovered-at";
var OFFLINE_RECOVERY_MARK_FRESH_MS = 60000;
// The ids of the last task list this tab showed. They outlive the reload, so a recovered
// page announces only what it had not shown before the outage: after a network blip nothing came,
// and a restarted Web UI brings back the tasks it had (the extension host skips them the same way).
var SEEN_TASK_IDS_KEY = "aiia:seen-task-ids";

function _readSeenTaskIds() {
  try {
    if (typeof sessionStorage === "undefined" || !sessionStorage) return null;
    const raw = sessionStorage.getItem(SEEN_TASK_IDS_KEY);
    if (!raw) return null;
    const ids = JSON.parse(raw);
    return Array.isArray(ids) ? new Set(ids.map(String)) : null;
  } catch (_e) {
    return null;
  }
}

function _rememberSeenTaskIds(tasks) {
  try {
    if (typeof sessionStorage === "undefined" || !sessionStorage) return;
    const ids = [];
    const taskCount = Array.isArray(tasks) ? tasks.length : 0;
    for (let index = 0; index < taskCount; index += 1) {
      const taskId = getTaskIdString(tasks[index]);
      if (taskId) ids.push(taskId);
    }
    sessionStorage.setItem(SEEN_TASK_IDS_KEY, JSON.stringify(ids));
  } catch (_e) {

  }
}

// The announcement of a recovered page's first list can come before app.js has applied the
// user's notification settings; it waits for them, but never longer than this.
var NOTIFICATION_SETTINGS_WAIT_MS = 3000;

function _afterNotificationSettings(callback) {
  var applied =
    typeof window !== "undefined" ? window.__aiiaNotificationSettingsApplied : null;
  if (!applied || typeof applied.then !== "function") {
    callback();
    return;
  }
  var done = false;
  var run = function () {
    if (done) return;
    done = true;
    callback();
  };
  applied.then(run, run);
  setTimeout(run, NOTIFICATION_SETTINGS_WAIT_MS);
}

function _consumeOfflineRecoveryMark() {
  try {
    if (typeof sessionStorage === "undefined" || !sessionStorage) return false;
    const raw = sessionStorage.getItem(OFFLINE_RECOVERY_MARK_KEY);
    if (raw === null) return false;
    sessionStorage.removeItem(OFFLINE_RECOVERY_MARK_KEY);
    const age = Date.now() - Number(raw);
    return age >= 0 && age <= OFFLINE_RECOVERY_MARK_FRESH_MS;
  } catch (_e) {
    return false;
  }
}

function updateTasksList(tasks) {
  const taskDiff = _buildTaskListDiff(currentTasks, tasks);
  const isInitialTaskSnapshot = !hasLoadedTaskSnapshot;
  const announceInitialSnapshot =
    isInitialTaskSnapshot && _consumeOfflineRecoveryMark();

  const addedTasks = taskDiff.addedTaskIds;
  // a request that was answered before this page saw it (from another client, or by its
  // timeout) is no news. A recovered page's first list also holds tasks this tab showed before
  // the outage.
  const seenBeforeOutage = announceInitialSnapshot ? _readSeenTaskIds() : null;
  const announcedTasks = taskDiff.addedTasks.filter(
    (task) =>
      task &&
      task.status !== "completed" &&
      !(seenBeforeOutage && seenBeforeOutage.has(getTaskIdString(task))),
  );
  _rememberSeenTaskIds(tasks);
  const announcedCount = announcedTasks.length;
  if (addedTasks.length > 0) {
    _debugLog(`Detected ${addedTasks.length} new task(s)`);

    if (
      (!isInitialTaskSnapshot || announceInitialSnapshot) &&
      announcedCount > 0
    ) {

      const pageHidden =
        typeof document !== "undefined" && document.hidden === true;

      // One new request has words of its own; several are only counted.
      const addedSummary =
        announcedCount === 1 ? _newTaskSummary(announcedTasks[0]) : "";

      if (announceInitialSnapshot) {
        _afterNotificationSettings(function () {
          showNewTaskNotification(announcedCount, undefined, addedSummary);
        });
      } else if (activeTaskId && !pageHidden) {
        pendingNewTaskCount += announcedCount;
        window.pendingNewTaskCount = pendingNewTaskCount;
        pendingNewTaskSummary = pendingNewTaskCount === 1 ? addedSummary : "";
        window.pendingNewTaskSummary = pendingNewTaskSummary;

        if (newTaskHintTimer) {
          clearTimeout(newTaskHintTimer);
        }

        newTaskHintTimer = setTimeout(() => {
          if (pendingNewTaskCount > 0) {
            showNewTaskNotification(
              pendingNewTaskCount,
              undefined,
              pendingNewTaskSummary,
            );
            pendingNewTaskCount = 0;
            window.pendingNewTaskCount = 0;
            pendingNewTaskSummary = "";
            window.pendingNewTaskSummary = "";
          }
          newTaskHintTimer = null;
          window.newTaskHintTimer = null;
        }, 150);
        window.newTaskHintTimer = newTaskHintTimer;
      } else {
        showNewTaskNotification(announcedCount, undefined, addedSummary);
      }
    }

    const addedTaskCount = taskDiff.addedTasks.length;
    for (let index = 0; index < addedTaskCount; index += 1) {
      if (!(index in taskDiff.addedTasks)) continue;
      const task = taskDiff.addedTasks[index];

      const addedTimeoutDisabled =
        typeof task.auto_resubmit_timeout === "number" &&
        task.auto_resubmit_timeout <= 0;
      if (
        task.status !== "completed" &&
        !taskCountdowns[task.task_id] &&
        !addedTimeoutDisabled
      ) {

        const timeout = task.remaining_time ?? task.auto_resubmit_timeout ?? 240;
        startTaskCountdown(
          task.task_id,
          timeout,
          task.auto_resubmit_timeout || 240,
        );
        _debugLog(
          `Started countdown for new task: ${task.task_id}, remaining ${timeout}s`,
        );
      }
    }
  }

  const taskRefreshState = _buildTaskRefreshState(tasks, activeTaskId);
  const completedTaskIds = taskRefreshState.completedTaskIds;
  const removedTasks = taskDiff.removedTaskIds;
  rememberUnsentText(removedTasks, completedTaskIds);
  if (removedTasks.length > 0) {
    _debugLog(`Detected ${removedTasks.length} removed task(s)`);
    const removedTaskCount = removedTasks.length;
    for (let index = 0; index < removedTaskCount; index += 1) {
      if (!(index in removedTasks)) continue;
      const taskId = removedTasks[index];
      clearTaskLocalState(taskId);
    }
  }

  const completedTaskCount = completedTaskIds.length;
  for (let index = 0; index < completedTaskCount; index += 1) {
    if (!(index in completedTaskIds)) continue;
    const taskId = completedTaskIds[index];
    clearTaskLocalState(taskId);
  }

  const hasActiveTasks = taskRefreshState.hasActiveTasks;

  currentTasks = tasks;
  window.currentTasks = tasks;
  hasLoadedTaskSnapshot = true;
  window.hasLoadedTaskSnapshot = true;

  const taskCount = tasks.length;
  for (let index = 0; index < taskCount; index += 1) {
    if (!(index in tasks)) continue;
    const task = tasks[index];
    if (task.status === "completed") continue;

    const total =
      typeof task.auto_resubmit_timeout === "number"
        ? task.auto_resubmit_timeout
        : 240;
    if (total <= 0) {

      if (taskCountdowns[task.task_id]) {
        _clearTaskCountdown(task.task_id);
      }
      continue;
    }
    const existingCountdown = taskCountdowns[task.task_id];

    // Re-check ended countdowns on each list update, including background tasks: autoSubmitTask
    // retries failed sends; an extended deadline elsewhere restarts the timer.
    const shouldEnsure = !existingCountdown || !existingCountdown.timer;
    if (shouldEnsure) {
      const remaining = task.remaining_time ?? total;

      if (typeof remaining === "number" && remaining <= 0) {
        autoSubmitTask(task.task_id);
      } else {
        startTaskCountdown(task.task_id, remaining, total);
      }
    }
  }

  const activeTask = taskRefreshState.serverActiveTask;
  const oldActiveTaskId = activeTaskId;
  const nextActiveTaskId = taskRefreshState.nextActiveTaskId;
  const activeTaskChanged = nextActiveTaskId !== oldActiveTaskId;
  if (activeTaskChanged) {
    setActiveTaskId(nextActiveTaskId);
    if (activeTaskId) {
      _debugLog(`Sync activeTaskId: ${oldActiveTaskId} -> ${activeTaskId}`);
      // From one task to another. Without a previous task the boxes on screen are the ones
      // loadConfig rendered for this very task before multi-task support started.
      if (oldActiveTaskId) showRememberedOptionsOfActiveTask();
    } else if (oldActiveTaskId) {
      _debugLog(
        `No open tasks remain; reset activeTaskId: ${oldActiveTaskId} -> null`,
      );
    } else {
      _debugLog("All tasks completed; not setting activeTaskId");
    }

    updateCountdownRingColors(oldActiveTaskId, activeTaskId);
  }

  const contentContainer = document.getElementById("content-container");
  const noContentContainer = document.getElementById("no-content-container");
  const isShowingNoContent =
    noContentContainer && noContentContainer.style.display === "flex";

  if (hasActiveTasks && isShowingNoContent) {

    _debugLog(
      "Tasks present but showing no-content page; switching to content page",
    );
    if (typeof showContentPage === "function") {
      showContentPage();
    }
  } else if (
    !hasActiveTasks &&
    contentContainer &&
    contentContainer.style.display === "block"
  ) {

    _debugLog(
      "No tasks but showing content page; switching to no-content page",
    );
    if (typeof showNoContentPage === "function") {
      showNoContentPage();
    }
  }

  renderTaskTabs();

  if (isManualSwitching) {
    return;
  }

  if (tryApplyDeepLinkedTask(tasks)) {
    return;
  }

  if (
    activeTaskId &&
    (activeTaskChanged ||
      window.lastLoadedDetailsTaskId !== activeTaskId ||
      (activeTask && getTaskIdString(activeTask) === activeTaskId))
  ) {
    loadTaskDetails(activeTaskId);
  }
}

function updateTasksStats(_stats) {

  return;
}

function _buildTaskTabRenderState(tasks, tabsContainer) {
  const incompleteTasks = [];
  const incompleteTaskIds = [];
  const incompleteTaskIdSet = new Set();

  if (Array.isArray(tasks)) {
    for (const task of tasks) {
      if (!task || task.status === "completed") continue;
      const taskId = task.task_id;
      incompleteTasks.push(task);
      incompleteTaskIds.push(taskId);
      incompleteTaskIdSet.add(taskId);
    }
  }

  const existingTabs =
    incompleteTasks.length > 0 &&
    tabsContainer &&
    typeof tabsContainer.querySelectorAll === "function"
      ? tabsContainer.querySelectorAll(".task-tab:not(.task-tab-exit)")
      : [];
  const existingTaskIds = [];
  const existingTaskIdSet = new Set();
  const existingTabCount = existingTabs.length;
  for (let index = 0; index < existingTabCount; index += 1) {
    if (!(index in existingTabs)) continue;
    const tab = existingTabs[index];
    const taskId = tab && tab.dataset ? tab.dataset.taskId : undefined;
    existingTaskIds.push(taskId);
    existingTaskIdSet.add(taskId);
  }

  let needsRebuild = existingTaskIds.length !== incompleteTaskIds.length;
  if (!needsRebuild) {
    for (let i = 0; i < existingTaskIds.length; i += 1) {
      if (existingTaskIds[i] !== incompleteTaskIds[i]) {
        needsRebuild = true;
        break;
      }
    }
  }

  const removedIds = [];
  const addedTasks = [];
  if (needsRebuild) {
    for (const id of existingTaskIds) {
      if (!incompleteTaskIdSet.has(id)) {
        removedIds.push(id);
      }
    }
    for (const task of incompleteTasks) {
      if (!existingTaskIdSet.has(task.task_id)) {
        addedTasks.push(task);
      }
    }
  }

  return {
    incompleteTasks,
    incompleteTaskIds,
    existingTabs,
    existingTaskIds,
    needsRebuild,
    removedIds,
    addedTasks,
  };
}

// Task ids come from whoever calls POST /api/tasks, and the server rejects only values that
// a URL cannot carry, so an id can hold a quote or a backslash. Put into a quoted attribute
// selector as it was, a quote made querySelector throw, which stopped renderTaskTabs (and so
// updateTasksList) at the first tab that had to leave, and a backslash found no tab at all, so
// the tab stayed. Without CSS.escape (an old webview, a test runtime) the escapes a quoted
// value needs are written by hand: the quote and the backslash, and every control character
// (a raw line break would end the string) as a hex escape.
function _cssEscape(value) {
  const text = String(value);
  if (typeof CSS !== "undefined" && typeof CSS.escape === "function") {
    return CSS.escape(text);
  }
  return text.replace(/[\u0000-\u001f\u007f"\\]/g, (ch) =>
    ch === '"' || ch === "\\"
      ? "\\" + ch
      : "\\" + ch.charCodeAt(0).toString(16) + " ",
  );
}

function renderTaskTabs() {
  const tabsContainer = document.getElementById("task-tabs");
  const container = document.getElementById("task-tabs-container");

  if (!container || !tabsContainer) {
    console.warn(
      "Tab bar container not found; DOM may not be ready yet, retrying in 100ms",
    );
    setTimeout(() => {
      const retryContainer = document.getElementById("task-tabs-container");
      const retryTabsContainer = document.getElementById("task-tabs");
      if (retryContainer && retryTabsContainer) {
        _debugLog("Retry succeeded; rendering tab bar");
        renderTaskTabs();
      } else {
        console.error("Retry failed; tab bar container still missing");
      }
    }, 100);
    return;
  }

  const tabState = _buildTaskTabRenderState(currentTasks, tabsContainer);
  const incompleteTasks = tabState.incompleteTasks;

  if (incompleteTasks.length === 0) {
    container.classList.add("hidden");
    return;
  }

  container.classList.remove("hidden");

  if (tabState.needsRebuild) {
    const isIncremental =
      tabState.removedIds.length + tabState.addedTasks.length <= 2 &&
      tabState.existingTaskIds.length > 0;

    if (isIncremental) {
      const removedTabCount = tabState.removedIds.length;
      for (let index = 0; index < removedTabCount; index += 1) {
        if (!(index in tabState.removedIds)) continue;
        const id = tabState.removedIds[index];
        const el = tabsContainer.querySelector(
          `[data-task-id="${_cssEscape(id)}"]`,
        );
        if (el) {
          el.classList.add("task-tab-exit");
          el.addEventListener("animationend", () => el.remove(), {
            once: true,
          });
          setTimeout(() => {
            if (el.parentNode) el.remove();
          }, 300);
        }
      }
      const addedTabCount = tabState.addedTasks.length;
      for (let index = 0; index < addedTabCount; index += 1) {
        if (!(index in tabState.addedTasks)) continue;
        const task = tabState.addedTasks[index];
        const tab = createTaskTab(task);
        tab.classList.add("task-tab-enter");
        tab.addEventListener(
          "animationend",
          () => tab.classList.remove("task-tab-enter"),
          {
            once: true,
          },
        );
        tabsContainer.appendChild(tab);
      }
    } else {
      tabsContainer.innerHTML = "";
      const incompleteTaskCount = incompleteTasks.length;
      for (let index = 0; index < incompleteTaskCount; index += 1) {
        if (!(index in incompleteTasks)) continue;
        const task = incompleteTasks[index];
        const tab = createTaskTab(task);
        tab.classList.add("task-tab-enter");
        tab.style.animationDelay = index * 60 + "ms";
        tab.addEventListener(
          "animationend",
          () => {
            tab.classList.remove("task-tab-enter");
            tab.style.animationDelay = "";
          },
          { once: true },
        );
        tabsContainer.appendChild(tab);
      }
    }
    const activeTabs = tabsContainer.querySelectorAll(
      ".task-tab:not(.task-tab-exit)",
    );
    const activeTabCount = activeTabs.length;
    for (let index = 0; index < activeTabCount; index += 1) {
      if (!(index in activeTabs)) continue;
      const tab = activeTabs[index];
      const taskId = tab.dataset.taskId;
      const isActive = taskId === activeTaskId;
      tab.classList.toggle("active", isActive);
      tab.setAttribute("aria-selected", isActive ? "true" : "false");
      tab.setAttribute("tabindex", isActive ? "0" : "-1");
    }
  } else {
    const syncedTabCount = tabState.existingTabs.length;
    for (let index = 0; index < syncedTabCount; index += 1) {
      if (!(index in tabState.existingTabs)) continue;
      const tab = tabState.existingTabs[index];
      const taskId = tab.dataset.taskId;
      const isActive = taskId === activeTaskId;
      tab.classList.toggle("active", isActive);
      tab.setAttribute("aria-selected", isActive ? "true" : "false");
      tab.setAttribute("tabindex", isActive ? "0" : "-1");
    }
  }

  _updateTabsOverflowHint();
}

function _updateTabsOverflowHint() {

  try {
    const tabs = document.getElementById("task-tabs");
    const container = document.getElementById("task-tabs-container");
    if (!tabs || !container || !container.dataset) return;
    _installTabsOverflowHintListeners(tabs);

    const scrollLeft = tabs.scrollLeft || 0;
    const clientWidth = tabs.clientWidth || 0;
    const scrollWidth = tabs.scrollWidth || 0;
    const overflowRight = scrollLeft + clientWidth < scrollWidth - 1;
    const overflowLeft = scrollLeft > 1;
    container.dataset.overflowRight = overflowRight ? "true" : "false";
    container.dataset.overflowLeft = overflowLeft ? "true" : "false";
  } catch (_e) {

  }
}

let _tabsOverflowListenersInstalled = false;

function _installTabsOverflowHintListeners(tabs) {
  if (_tabsOverflowListenersInstalled) return;
  _tabsOverflowListenersInstalled = true;
  try {
    tabs.addEventListener("scroll", _updateTabsOverflowHint, {
      passive: true,
    });
    window.addEventListener("resize", _updateTabsOverflowHint, {
      passive: true,
    });
  } catch (_e) {

  }
}

function taskTabCopyHint() {
  return (
    (typeof window !== "undefined" &&
      window.AIIA_I18N &&
      typeof window.AIIA_I18N.t === "function" &&
      window.AIIA_I18N.t("page.taskTabCopyHint")) ||
    "Double-click to copy ID · Shift+double-click to copy link"
  );
}

// The tooltip of a tab is built here, with the task id in front of the hint, so no
// ``data-i18n`` attribute names it and ``translateDOM()`` cannot find it: after a language
// switch (``aiia:langchange``) it kept the old language on every tab until the tabs were next
// rebuilt.
function refreshTaskTabTooltips() {
  const tooltipSuffix = taskTabCopyHint();
  const spans = document.querySelectorAll(
    ".task-tab-text[data-copyable-task-id]",
  );
  for (let index = 0; index < spans.length; index += 1) {
    const span = spans[index];
    const taskId = span.getAttribute("data-copyable-task-id");
    span.title = `${taskId}\n${tooltipSuffix}`;
    span.setAttribute("data-copy-hint-suffix", tooltipSuffix);
  }
}

if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
  window.addEventListener("aiia:langchange", refreshTaskTabTooltips);
}

// The server keeps a header_label at 16 code points once it is stripped
// (HEADER_LABEL_MAX_LENGTH). ``slice`` counts UTF-16 units, so an emoji (two units) took the place
// of two characters, and a cut through the middle of one left half of it, which the browser draws as
// a replacement sign. The VS Code panel has the same function.
function clampTabHeaderLabel(label) {
  return Array.from(label.trim()).slice(0, 16).join("");
}

function createTaskTab(task) {
  const tab = document.createElement("div");
  tab.className = "task-tab";
  tab.setAttribute("role", "tab");
  tab.setAttribute(
    "aria-selected",
    task.status === "active" ? "true" : "false",
  );
  tab.setAttribute("tabindex", task.status === "active" ? "0" : "-1");
  if (task.status === "active") {
    tab.classList.add("active");
  }
  tab.dataset.taskId = task.task_id;

  const textSpan = document.createElement("span");
  textSpan.className = "task-tab-text";

  let displayName;
  if (
    typeof task.header_label === "string" &&
    task.header_label.trim() !== ""
  ) {
    displayName = clampTabHeaderLabel(task.header_label);
  } else {

    const taskParts = task.task_id.split("-");
    const lastPart = taskParts[taskParts.length - 1];
    const prefixParts = taskParts.slice(0, -1).join("-");

    if (prefixParts.length > 12) {

      displayName = `${prefixParts.substring(0, 11)}... ${lastPart}`;
    } else {
      displayName = `${prefixParts} ${lastPart}`;
    }
  }

  textSpan.textContent = displayName;

  const tooltipSuffix = taskTabCopyHint();
  textSpan.title = `${task.task_id}\n${tooltipSuffix}`;
  textSpan.setAttribute("data-copy-hint-suffix", tooltipSuffix);

  textSpan.style.cursor = "pointer";
  textSpan.setAttribute("data-copyable-task-id", task.task_id);
  textSpan.addEventListener("dblclick", function (e) {
    e.preventDefault();
    e.stopPropagation();
    if (e.shiftKey) {
      copyTaskLinkToClipboard(task.task_id);
    } else {
      copyTaskIdToClipboard(task.task_id);
    }
  });

  tab.appendChild(textSpan);

  if (
    typeof task.iteration_label === "string" &&
    task.iteration_label.trim() !== ""
  ) {
    const iterBadge = document.createElement("span");
    iterBadge.className = "task-tab-iter";
    iterBadge.textContent = task.iteration_label.trim();
    iterBadge.setAttribute("aria-hidden", "true");
    tab.appendChild(iterBadge);
  }

  // a task whose countdown is off (``auto_resubmit_timeout`` 0) gets no ring: the page starts
  // no countdown for it (the same test as in ``addedTimeoutDisabled`` and
  // ``detailsTimeoutDisabled``), so the ring would sit there reading "0" with the tooltip "0s
  // until auto-reply", for a reply that never comes. The VS Code panel has always drawn its
  // tab countdown for a positive timeout only.
  const countdownIsOff =
    typeof task.auto_resubmit_timeout === "number" &&
    task.auto_resubmit_timeout <= 0;
  if (task.status !== "completed" && !countdownIsOff) {
    const countdownRing = document.createElement("div");
    countdownRing.className = "countdown-ring";
    countdownRing.id = `countdown-${task.task_id}`;

    let remaining, total;
    if (taskCountdowns[task.task_id]) {
      remaining = taskCountdowns[task.task_id].remaining;

      total = taskCountdowns[task.task_id].timeout || 240;
    } else {

      remaining = task.remaining_time ?? task.auto_resubmit_timeout ?? 240;
      total = task.auto_resubmit_timeout || 240;
    }

    const radius = 9;
    const circumference = 2 * Math.PI * radius;
    const progress = remaining / total;
    const offset = circumference * (1 - progress);

    const isActive = task.task_id === activeTaskId;
    const strokeColor = isActive
      ? "rgba(255, 255, 255, 0.9)"
      : "rgba(217, 119, 87, 0.9)";

    countdownRing.innerHTML = `
      <svg width="22" height="22" viewBox="0 0 22 22">
        <circle
          cx="11" cy="11" r="${radius}"
          stroke="${strokeColor}"
          stroke-width="3"
          fill="none"
          stroke-dasharray="${circumference}"
          stroke-dashoffset="${offset}"
          stroke-linecap="round"
        />
      </svg>
      <span class="countdown-number">${remaining}</span>
    `;
    countdownRing.title = _t("page.countdown", { seconds: remaining });

    tab.appendChild(countdownRing);
  }

  tab.onclick = () => switchTask(task.task_id);

  return tab;
}

async function switchTask(taskId) {

  isManualSwitching = true;
  // This switch's lock opens once the server has answered the activation and
  // MANUAL_SWITCH_LOCK_MS have passed, or after MANUAL_SWITCH_LOCK_MAX_MS whatever happened (also
  // when something below throws); only the latest switch opens it, and reads it held back are made
  // then.
  const switchSeq = ++manualSwitchSeq;
  let activationAnswered = false;
  let minimumPassed = false;
  let lockOpened = false;
  let lockCapTimer = null;
  const openLock = (force) => {
    if (lockOpened || switchSeq !== manualSwitchSeq) return;
    if (!force && !(activationAnswered && minimumPassed)) return;
    lockOpened = true;
    clearTimeout(lockCapTimer);
    isManualSwitching = false;
    manualSwitchingTimer = null;

    window.dispatchEvent(
      new CustomEvent("taskSwitchComplete", { detail: { taskId } }),
    );
    _debugLog("Task switch lock released; polling resumed");
    const heldRead = taskListReadAfterSwitch;
    taskListReadAfterSwitch = "";
    if (heldRead) fetchAndApplyTasks(heldRead);
  };
  lockCapTimer = setTimeout(() => openLock(true), MANUAL_SWITCH_LOCK_MAX_MS);

  window.dispatchEvent(
    new CustomEvent("taskSwitchStart", { detail: { taskId } }),
  );

  const oldActiveTaskId = activeTaskId;
  setActiveTaskId(taskId);
  renderTaskTabs();

  updateCountdownRingColors(oldActiveTaskId, taskId);

  const cachedTask = findTaskById(currentTasks, taskId);
  if (cachedTask && cachedTask.prompt) {
    _debugLog(`Updating UI from cached task info immediately: ${taskId}`);

    updateDescriptionDisplay(cachedTask.prompt);

    updateFeedbackPlaceholder(cachedTask.feedback_placeholder);
  }
  showRememberedOptionsOfActiveTask();

  try {

    fetchWithTimeout(
      `/api/tasks/${encodeURIComponent(taskId)}/activate`,
      { method: "POST" },
      10000,
    )
      .then((res) => res.json())
      .then((data) => {
        if (!data.success) {
          console.error("Activate task failed:", data.error);
          _recoverFromFailedActivate(taskId);
        } else {
          _debugLog(`Task activated: ${taskId}`);
        }
      })
      .catch((err) => {
        console.error("Activate task failed:", err);
        _recoverFromFailedActivate(taskId);
      })
      .finally(() => {
        activationAnswered = true;
        openLock(false);
      });

    loadTaskDetails(taskId).catch((err) => {
      console.warn(
        "Load task details failed, but UI was updated from cache:",
        err,
      );
    });
  } catch (error) {
    console.error("Switch task failed:", error);
    activationAnswered = true;
  } finally {

    if (manualSwitchingTimer) {
      clearTimeout(manualSwitchingTimer);
    }
    manualSwitchingTimer = setTimeout(() => {
      minimumPassed = true;
      openLock(false);
    }, MANUAL_SWITCH_LOCK_MS);
  }
}

function _recoverFromFailedActivate(taskId) {
  if (activeTaskId !== taskId) return;

  try {
    if (typeof showStatus === "function") {
      showStatus(_t("status.switchFailed"), "error");
    }
  } catch (_e) {

  }

  setTimeout(() => {
    fetchAndApplyTasks("activate-failed");
  }, MANUAL_SWITCH_LOCK_MS + 50);
}

function updateCountdownRingColors(oldActiveTaskId, newActiveTaskId) {

  if (oldActiveTaskId) {
    const oldRing = document.getElementById(`countdown-${oldActiveTaskId}`);
    if (oldRing) {
      const oldCircle = oldRing.querySelector("circle");
      if (oldCircle) {
        oldCircle.setAttribute("stroke", "rgba(217, 119, 87, 0.9)");
      }
    }
  }

  if (newActiveTaskId) {
    const newRing = document.getElementById(`countdown-${newActiveTaskId}`);
    if (newRing) {
      const newCircle = newRing.querySelector("circle");
      if (newCircle) {
        newCircle.setAttribute("stroke", "rgba(255, 255, 255, 0.9)");
      }
    }
  }
}

// Each task's options and recommendations as its details gave them. The task list
// (GET /api/tasks) carries neither, yet a switch has to show the next task's boxes before its
// details arrive, and the countdown of a task in the background compares its saved ticks with them.
function rememberTaskOptionSet(taskId, options, defaults) {
  const key = normalizeTaskIdValue(taskId);
  if (!key || !findOpenTaskById(currentTasks, key)) return;
  taskOptionSets[key] = {
    options: Array.isArray(options) ? options : [],
    defaults: Array.isArray(defaults) ? defaults : [],
  };
}

// Right after the active task changed, before its details arrive. The boxes on screen may
// still be another task's, and a tick or a Submit would then count for this one: show this task's
// remembered options, or none until its details come.
function showRememberedOptionsOfActiveTask() {
  if (!activeTaskId) return;
  try {
    const container = document.getElementById("options-container");
    if (
      container &&
      container.dataset &&
      container.dataset.renderedTaskId === String(activeTaskId)
    ) {
      return;
    }
    const known = taskOptionSets[activeTaskId];
    updateOptionsDisplay(known ? known.options : [], known ? known.defaults : []);
  } catch (error) {
    console.warn("Showing the options of the active task failed:", error);
  }
}

async function loadTaskDetails(taskId) {
  try {
    const response = await fetchWithTimeout(
      `/api/tasks/${encodeURIComponent(taskId)}`,
      undefined,
      10000,
    );
    const data = await response.json();

    if (data && data.success && data.task) {
      rememberTaskOptionSet(
        taskId,
        data.task.predefined_options,
        data.task.predefined_options_defaults,
      );
    }

    if (taskId !== activeTaskId) {
      _debugLog(
        `Skipping stale task details: ${taskId} (active: ${activeTaskId})`,
      );
      return;
    }

    if (data.success) {
      const task = data.task;

      updateDescriptionDisplay(task.prompt);
      updateOptionsDisplay(
        task.predefined_options,
        task.predefined_options_defaults,
      );

      window.lastLoadedDetailsTaskId = taskId;

      updateFeedbackPlaceholder(task.feedback_placeholder);

      const detailsTimeoutDisabled =
        typeof task.auto_resubmit_timeout === "number" &&
        task.auto_resubmit_timeout <= 0;
      if (!taskCountdowns[task.task_id] && !detailsTimeoutDisabled) {

        const remaining = task.remaining_time ?? task.auto_resubmit_timeout;
        const total = task.auto_resubmit_timeout;
        startTaskCountdown(task.task_id, remaining, total);
        _debugLog(
          `First-time countdown start: ${taskId}, remaining ${remaining}s / total ${total}s`,
        );
      } else {
        _debugLog(`Countdown already exists; not resetting: ${taskId}`);
      }

      maybeApplyPendingInputFocus();

      _debugLog(`Task details loaded: ${taskId}`);
    } else {
      console.error("Load task details failed:", data.error);
    }
  } catch (error) {
    console.error("Load task details failed:", error);
  }
}

async function updateDescriptionDisplay(prompt) {
  const descriptionElement = document.getElementById("description");
  if (!descriptionElement) return;

  const descriptionDataset = descriptionElement.dataset || null;
  if (
    descriptionDataset &&
    descriptionDataset.renderedPrompt === prompt &&
    descriptionElement.childNodes &&
    descriptionElement.childNodes.length > 0
  ) {
    _debugLog("Description unchanged; skipping re-render");
    return;
  }

  try {

    try {
      descriptionElement.removeAttribute("data-i18n");
    } catch (_e) {

    }

    let htmlContent = null;
    let plainBlock = null;

    if (
      window.DOMSecurity &&
      typeof window.DOMSecurity.exceedsMarkdownLimit === "function" &&
      window.DOMSecurity.exceedsMarkdownLimit(prompt)
    ) {
      // too long for marked: one plain-text block, no Markdown
      plainBlock = window.DOMSecurity.plainTextBlock(prompt);
    } else if (typeof marked !== "undefined") {
      try {

        const mathGuard = window.protectMathDelimiters
          ? window.protectMathDelimiters(prompt)
          : { text: prompt, segments: [] };
        htmlContent = marked.parse(mathGuard.text);
        if (window.restoreMathDelimiters) {
          htmlContent = window.restoreMathDelimiters(
            htmlContent,
            mathGuard.segments,
          );
        }
      } catch (e) {
        console.warn("marked.js parse failed:", e);
        htmlContent = null;
      }
    }

    // marked is missing or failed: show the same block as for a message that is too long,
    // so line breaks survive
    if (
      !plainBlock &&
      htmlContent === null &&
      window.DOMSecurity &&
      typeof window.DOMSecurity.plainTextBlock === "function"
    ) {
      plainBlock = window.DOMSecurity.plainTextBlock(prompt);
    }

    if (plainBlock) {
      descriptionElement.innerHTML = "";
      descriptionElement.appendChild(plainBlock);
    } else if (htmlContent === null) {
      descriptionElement.textContent = prompt;
    } else {
      descriptionElement.innerHTML = htmlContent;
    }

    if (descriptionDataset) {
      descriptionDataset.renderedPrompt = prompt;
    }

    if (typeof Prism !== "undefined") {
      try {
        Prism.highlightAllUnder(descriptionElement);
      } catch (e) {
        console.warn("Prism highlight failed:", e);
      }
    }

    if (typeof processCodeBlocks === "function") {
      processCodeBlocks(descriptionElement);
    }

    if (typeof processStrikethrough === "function") {
      processStrikethrough(descriptionElement);
    }

    if (typeof processLinks === "function") {
      processLinks(descriptionElement);
    }

    if (typeof processPromptImages === "function") {
      processPromptImages(descriptionElement);
    }

    if (typeof enablePromptImageZoom === "function") {
      enablePromptImageZoom(descriptionElement);
    }

    _debugLog("Synchronous Markdown render complete");

    const textContent = descriptionElement.textContent || "";
    if (window.loadMathJaxIfNeeded) {
      window.loadMathJaxIfNeeded(descriptionElement, textContent);
    } else if (window.MathJax && window.MathJax.typesetPromise) {

      window.MathJax.typesetPromise([descriptionElement]).catch((err) => {
        console.warn("MathJax render failed:", err);
      });
    }
  } catch (error) {
    console.error("Update description failed:", error);
    descriptionElement.textContent = prompt;

    if (descriptionDataset) {
      descriptionDataset.renderedPrompt = prompt;
    }
  }
}

function updateFeedbackPlaceholder(placeholder) {
  var textarea = document.getElementById("feedback-text");
  if (!textarea) return;
  if (typeof placeholder === "string" && placeholder.trim() !== "") {

    try {
      textarea.removeAttribute("data-i18n-placeholder");
    } catch (_e) {

    }
    textarea.setAttribute("placeholder", placeholder);
  } else if (typeof window !== "undefined" && window.AIIA_I18N && typeof window.AIIA_I18N.t === "function") {
    var defaultText = window.AIIA_I18N.t("page.feedbackPlaceholder");
    if (typeof defaultText === "string" && defaultText) {

      try {
        textarea.setAttribute(
          "data-i18n-placeholder",
          "page.feedbackPlaceholder",
        );
      } catch (_e) {

      }
      textarea.setAttribute("placeholder", defaultText);
    }
  }
}

function updateOptionsDisplay(options, optionDefaults) {
  const optionsContainer = document.getElementById("options-container");
  if (!optionsContainer) return;

  const optionsDataset = optionsContainer.dataset || null;
  const renderSignature =
    String(activeTaskId) +
    "\u0000" +
    JSON.stringify(options || []) +
    "\u0000" +
    JSON.stringify(optionDefaults || []);
  if (
    optionsDataset &&
    optionsDataset.renderedSignature === renderSignature &&
    ((optionsContainer.childNodes && optionsContainer.childNodes.length > 0) ||
      !(options && options.length > 0))
  ) {
    _debugLog("Options unchanged; skipping re-render");
    return;
  }
  if (optionsDataset) {
    optionsDataset.renderedSignature = renderSignature;
  }

  const currentTaskKey = activeTaskId ? String(activeTaskId) : "";
  const renderedTaskKey = optionsDataset
    ? optionsDataset.renderedTaskId || ""
    : "";
  if (optionsDataset) {
    optionsDataset.renderedTaskId = currentTaskKey;
  }

  let selectedStates = {};
  let keepSelection = false;
  if (activeTaskId && taskOptionsStates[activeTaskId]) {
    selectedStates = taskOptionsStates[activeTaskId];
    keepSelection = true;
    _debugLog(`Restored option selection state for task ${activeTaskId}`);
  } else if (currentTaskKey && currentTaskKey === renderedTaskKey) {

    const existingCheckboxes = optionsContainer.querySelectorAll(
      'input[type="checkbox"]',
    );
    const existingCheckboxCount = existingCheckboxes.length;
    for (let index = 0; index < existingCheckboxCount; index += 1) {
      if (!(index in existingCheckboxes)) continue;
      const checkbox = existingCheckboxes[index];
      selectedStates[checkbox.id] = checkbox.checked;
    }

    if (existingCheckboxes.length > 0) {
      keepSelection = true;
    }
  }

  optionsContainer.innerHTML = "";

  if (options && options.length > 0) {
    const defaults = Array.isArray(optionDefaults) ? optionDefaults : [];
    const optionCount = options.length;
    for (let index = 0; index < optionCount; index += 1) {
      if (!(index in options)) continue;
      const option = options[index];
      const optionDiv = document.createElement("div");
      optionDiv.className = "option-item";

      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.id = `option-${index}`;
      checkbox.value = option;
      // What the AI recommended, so the countdown can tell a suggestion left alone from an
      // answer (collectSelectedOptionsForTask).
      if (defaults[index] === true && checkbox.dataset) {
        checkbox.dataset.recommended = "true";
      }

      const checkboxId = `option-${index}`;
      if (keepSelection) {
        if (selectedStates[checkboxId] || selectedStates[index]) {
          checkbox.checked = true;
        }
      } else if (defaults[index] === true) {
        checkbox.checked = true;
      }

      const label = document.createElement("label");
      label.htmlFor = `option-${index}`;
      label.textContent = option;

      optionDiv.appendChild(checkbox);
      optionDiv.appendChild(label);
      optionsContainer.appendChild(optionDiv);
    }

    optionsContainer.classList.remove("hidden");
    optionsContainer.classList.add("visible");

    const separator = document.getElementById("separator");
    if (separator) {
      separator.classList.remove("hidden");
      separator.classList.add("visible");
    }
  } else {
    optionsContainer.classList.add("hidden");
    optionsContainer.classList.remove("visible");

    const separator = document.getElementById("separator");
    if (separator) {
      separator.classList.add("hidden");
      separator.classList.remove("visible");
    }
  }
}

function _getOrCacheCountdownDom(tid, entry) {
  if (!entry) return null;
  let cache = entry._domCache;
  if (cache && cache.ring && document.contains(cache.ring)) {
    return cache;
  }
  const ring = document.getElementById(`countdown-${tid}`);
  if (!ring) {
    if (cache) {
      entry._domCache = null;
    }
    return null;
  }
  cache = {
    ring: ring,
    circle: ring.querySelector("circle"),
    numberSpan: ring.querySelector(".countdown-number"),
  };
  entry._domCache = cache;
  return cache;
}

function forceUpdateAllTaskCountdowns() {
  if (typeof document === "undefined" || document.hidden) return;
  if (!taskCountdowns || typeof taskCountdowns !== "object") return;

  for (const tid in taskCountdowns) {
    if (!Object.prototype.hasOwnProperty.call(taskCountdowns, tid)) continue;
    const entry = taskCountdowns[tid];
    if (!entry || !entry.timer) continue;

    const remaining = Math.max(0, Math.floor(entry.remaining || 0));
    const total = entry.timeout || 240;
    const progress = total > 0 ? remaining / total : 0;
    const radius = 9;
    const circumference = 2 * Math.PI * radius;
    const offset = circumference * (1 - progress);

    const cache = _getOrCacheCountdownDom(tid, entry);
    if (cache) {
      if (cache.circle) cache.circle.setAttribute("stroke-dashoffset", offset);
      if (cache.numberSpan) cache.numberSpan.textContent = remaining;
      cache.ring.title = _t("page.countdown", { seconds: remaining });
    }
  }
}

if (typeof window.tasksCountdownVisibilityHandlerInstalled === "undefined") {

  window.tasksCountdownVisibilityHandlerInstalled = false;
}

function installCountdownVisibilitySyncHandlerOnce() {
  if (typeof document === "undefined") return;
  if (window.tasksCountdownVisibilityHandlerInstalled) return;
  window.tasksCountdownVisibilityHandlerInstalled = true;
  document.addEventListener("visibilitychange", function () {
    if (!document.hidden) {
      forceUpdateAllTaskCountdowns();
    }
  });
}

const TASK_COUNTDOWN_SHARED_TIMER_SENTINEL = "shared-countdown-ticker";

function calculateTaskCountdownRemaining(taskId, entry) {
  const deadline = window.taskDeadlines[taskId];
  if (deadline) {

    const adjustedNow = Date.now() / 1000 + (window.serverTimeOffset || 0);
    return Math.max(0, Math.floor(deadline - adjustedNow));
  }

  // The count stops at 0 here as well: the page holds at 0 while the reviewer types, and a
  // task without a deadline must not show -1, -2, ... in the ring and its tooltip.
  return Math.max(0, entry.remaining - 1);
}

function hasRunningTaskCountdowns() {
  for (const tid in taskCountdowns) {
    if (!Object.prototype.hasOwnProperty.call(taskCountdowns, tid)) continue;
    const entry = taskCountdowns[tid];
    if (entry && entry.timer === TASK_COUNTDOWN_SHARED_TIMER_SENTINEL) return true;
  }
  return false;
}

function stopSharedTaskCountdownTickerIfIdle() {
  if (hasRunningTaskCountdowns()) return;
  if (tasksCountdownTickerTimer) {
    clearInterval(tasksCountdownTickerTimer);
    tasksCountdownTickerTimer = null;
    window.tasksCountdownTickerTimer = null;
  }
}

function ensureSharedTaskCountdownTicker() {
  if (tasksCountdownTickerTimer) return;
  tasksCountdownTickerTimer = setInterval(tickAllTaskCountdowns, 1000);
  window.tasksCountdownTickerTimer = tasksCountdownTickerTimer;
}

function _clearTaskCountdown(taskId) {
  const normalizedTaskId = normalizeTaskIdValue(taskId);
  if (!normalizedTaskId || !taskCountdowns[normalizedTaskId]) return;
  const timer = taskCountdowns[normalizedTaskId].timer;
  if (timer && timer !== TASK_COUNTDOWN_SHARED_TIMER_SENTINEL) {
    clearInterval(timer);
  }
  taskCountdowns[normalizedTaskId].timer = null;
  delete taskCountdowns[normalizedTaskId];
  stopSharedTaskCountdownTickerIfIdle();
}

function isUserActivelyTyping() {
  // Typing counts for the task it was done in and for no other.  Without this, a person
  // who typed an answer and sent it kept the next task alive: that task came up within
  // TYPING_HOLD_IDLE_MS of the last keystroke, and a 10 s countdown took 69 s.  A keystroke made
  // when no task was on screen (no owner) counts for the task that comes next.
  const owner = window.lastFeedbackTypingTaskId;
  if (owner && owner !== activeTaskId) return false;
  return (
    typeof window.lastFeedbackTypingAtMs === "number" &&
    window.lastFeedbackTypingAtMs > 0 &&
    Date.now() - window.lastFeedbackTypingAtMs < TYPING_HOLD_IDLE_MS
  );
}

function maybeAutoExtendCountdownForTyping(taskId, remaining) {
  if (typeof fetch === "undefined") return;
  if (taskId !== activeTaskId) return;
  // No "remaining <= 0" cut-off.  While the page holds at zero because the user is
  // still typing, the task is still on the backend for BACKEND_BUFFER more seconds, and
  // one more extension is what keeps it there; skipping it let the backend close a task
  // somebody was typing into.  `!(x <= n)` also rejects NaN.
  if (!(remaining <= TYPING_HOLD_TRIGGER_S)) return;
  if (!isUserActivelyTyping()) return;
  if (window.__aiiaTypingAutoExtendInFlight) return;
  if (window.__aiiaTypingAutoExtendBlocked[taskId]) return;
  if (Date.now() < window.__aiiaTypingAutoExtendNextAtMs) return;

  var task = findTaskById(window.currentTasks || [], taskId);
  if (!task) return;
  if ((task.auto_resubmit_timeout || 0) <= 0) return;

  // A typing extension does not draw on the quota of manual extensions
  // (extends_used / extends_max), so this page makes no quota check.  The server takes
  // `reason: "typing"` as "do not charge the manual quota" and counts it against a limit of its
  // own.  When that limit is used up, the answer is 422 `extends_limit_reached` and the
  // handler below stops auto-extend for the task.
  window.__aiiaTypingAutoExtendInFlight = true;
  window.__aiiaTypingAutoExtendNextAtMs = Date.now() + TYPING_EXTEND_MIN_GAP_MS;
  fetch("/api/tasks/" + encodeURIComponent(taskId) + "/extend", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ seconds: 60, reason: "typing" }),
  })
    .then(function (resp) {
      return resp.json().then(function (data) {
        return { ok: resp.ok, data: data };
      });
    })
    .then(function (res) {
      if (!res.ok || !res.data || !res.data.success) {
        if (res.data && res.data.code === "extends_limit_reached") {
          window.__aiiaTypingAutoExtendBlocked[taskId] = true;
        }
        _debugLog(
          "Typing auto-extend rejected for " +
            taskId +
            ": " +
            ((res.data && res.data.code) || "unknown"),
        );
        return;
      }
      var data = res.data;
      var newRemaining = data.new_remaining_time;
      var newTimeout = data.new_auto_resubmit_timeout;
      var adjustedNow = Date.now() / 1000 + (window.serverTimeOffset || 0);
      if (typeof window.taskDeadlines === "object" && window.taskDeadlines) {
        window.taskDeadlines[taskId] = adjustedNow + newRemaining;
      }
      var cd = taskCountdowns[taskId];
      if (cd) {
        cd.remaining = newRemaining;
        cd.timeout = newTimeout;
      }
      var okTask = findTaskById(window.currentTasks || [], taskId);
      if (okTask) {
        okTask.auto_resubmit_timeout = newTimeout;
        okTask.remaining_time = newRemaining;
      }
      _debugLog(
        "Typing auto-extend applied for " +
          taskId +
          ": +60s (remaining " +
          newRemaining +
          "s)",
      );
    })
    .catch(function (e) {
      console.warn("Typing auto-extend network error:", e);
    })
    .finally(function () {
      window.__aiiaTypingAutoExtendInFlight = false;
    });
}

function tickTaskCountdown(taskId) {
  const entry = taskCountdowns[taskId];
  if (!entry || entry.timer !== TASK_COUNTDOWN_SHARED_TIMER_SENTINEL) return;

  const newRemaining = calculateTaskCountdownRemaining(taskId, entry);
  entry.remaining = newRemaining;

  const documentHidden = typeof document !== "undefined" && document.hidden;

  if (!documentHidden) {
    const cache = _getOrCacheCountdownDom(taskId, entry);
    if (cache) {
      const remaining = entry.remaining;

      const total = entry.timeout || 240;
      const progress = remaining / total;

      const radius = 9;
      const circumference = 2 * Math.PI * radius;
      const offset = circumference * (1 - progress);

      if (cache.circle) {
        cache.circle.setAttribute("stroke-dashoffset", offset);
      }
      if (cache.numberSpan) {
        cache.numberSpan.textContent = remaining;
      }

      cache.ring.title = _t("page.countdown", { seconds: remaining });
    }
  }

  maybeAutoExtendCountdownForTyping(taskId, entry.remaining);

  if (entry.remaining <= 0) {

    if (taskId === activeTaskId && isUserActivelyTyping()) {
      // Hold only while the server may still extend; once it has refused,
      // fall through and submit what was typed (see __aiiaTypingAutoExtendBlocked).
      if (!window.__aiiaTypingAutoExtendBlocked[taskId]) return;
    }

    entry.timer = null;
    stopSharedTaskCountdownTickerIfIdle();

    // a task in the background is answered when its countdown ends as well,
    // with what was saved for it; it used to wait until it was on screen again.
    autoSubmitTask(taskId);
  }
}

function tickAllTaskCountdowns() {
  for (const taskId in taskCountdowns) {
    if (!Object.prototype.hasOwnProperty.call(taskCountdowns, taskId)) continue;
    tickTaskCountdown(taskId);
  }
  stopSharedTaskCountdownTickerIfIdle();
}

function startTaskCountdown(taskId, remaining, total = null) {

  const timeout = total || remaining;

  _clearTaskCountdown(taskId);

  installCountdownVisibilitySyncHandlerOnce();

  taskCountdowns[taskId] = {
    remaining: remaining,
    timeout: timeout,
    timer: TASK_COUNTDOWN_SHARED_TIMER_SENTINEL,
  };

  ensureSharedTaskCountdownTicker();

  _debugLog(
    `Started task countdown: ${taskId}, remaining ${remaining}s / total ${timeout}s`,
  );
}

async function autoSubmitTask(taskId) {

  try {
    const now = Date.now();
    const last = autoSubmitAttempted && autoSubmitAttempted[taskId];
    const RETRY_INTERVAL_MS = 30 * 1000;
    if (
      typeof last === "number" &&
      last > 0 &&
      now - last < RETRY_INTERVAL_MS
    ) {
      return;
    }
    if (autoSubmitAttempted) {
      autoSubmitAttempted[taskId] = now;
    }
  } catch (e) {

  }
  _debugLog(`Task ${taskId} countdown ended; auto-submitting`);

  const typedText = collectTypedFeedbackForTask(taskId);
  const combinedText = typedText || "";
  const selectedOpts = collectSelectedOptionsForTask(taskId);
  let images = collectImagesForTask(taskId);
  // Images still being compressed are waited for before the answer is chosen.
  // Images that fail compression are omitted from the answer.
  if (typeof waitForImageProcessing === "function") {
    const processed = await waitForImageProcessing(images);
    images = [];
    for (let index = 0; index < processed.length; index += 1) {
      if (index in processed && processed[index] && processed[index].file) {
        images.push(processed[index]);
      }
    }
  }

  // Images the reviewer attached are an answer too, also without a word or a tick.
  if (
    (combinedText && combinedText.trim()) ||
    selectedOpts.length > 0 ||
    images.length > 0
  ) {
    _debugLog(
      `Auto-submitting current content for ${taskId} ` +
        `(${combinedText.length} chars, ${selectedOpts.length} options, ${images.length} images)`,
    );
    await submitTaskFeedback(taskId, combinedText || "", selectedOpts, images);
    return;
  }

  const prompts = await fetchFeedbackPromptsFresh();
  const defaultMessage =
    prompts && prompts.resubmit_prompt ? String(prompts.resubmit_prompt) : "";
  if (!defaultMessage) {
    console.warn(
      `Skip auto-submit for ${taskId}: resubmit_prompt not configured or unavailable`,
    );
    return;
  }
  await submitTaskFeedback(taskId, defaultMessage, [], [], true);
}

// The images of the task whose countdown ended: the composer's for the task on screen, the
// ones saved for it (saveComposerState) for a task in the background. The composer's images belong
// to the task on screen and must never go out with another task's answer.
function collectImagesForTask(taskId) {
  const source =
    taskId === activeTaskId
      ? selectedImages
      : taskImages && taskImages[taskId];
  const images = [];
  const imageCount =
    source && Number.isFinite(source.length) ? source.length : 0;
  for (let index = 0; index < imageCount; index += 1) {
    if (!(index in source)) continue;
    const image = source[index];
    if (image && image.file) images.push(image);
  }
  return images;
}

function collectTypedFeedbackForTask(taskId) {
  try {
    if (taskId === activeTaskId && typeof document !== "undefined") {
      const liveTextarea = document.getElementById("feedback-text");
      if (
        liveTextarea &&
        typeof liveTextarea.value === "string" &&
        liveTextarea.value.trim()
      ) {
        return liveTextarea.value;
      }
    }
    const saved = taskTextareaContents && taskTextareaContents[taskId];
    if (typeof saved === "string") {
      return saved;
    }
  } catch (e) {
    _debugLog(`collectTypedFeedbackForTask failed for ${taskId}: ${e}`);
  }
  return "";
}

// The options the reviewer chose when the countdown ends. A box the AI pre-checked
// (``default: true``) and nobody touched is the AI's own suggestion, not an answer, so boxes that
// still stand exactly as recommended count as no choice at all: the task then gets the typed text
// alone, or the resubmit prompt when nothing was typed. Any difference from the recommendation is
// the reviewer's doing, and then every checked box is sent, recommended ones included.
function collectSelectedOptionsForTask(taskId) {
  const labels = [];
  let changedByReviewer = false;
  try {
    if (taskId === activeTaskId && typeof document !== "undefined") {
      const container = document.getElementById("options-container");
      if (
        container &&
        typeof container.querySelectorAll === "function" &&
        container.dataset &&
        container.dataset.renderedTaskId === String(taskId)
      ) {
        const boxes = container.querySelectorAll('input[type="checkbox"]');
        const boxCount = boxes.length;
        if (boxCount > 0) {
          for (let index = 0; index < boxCount; index += 1) {
            if (!(index in boxes)) continue;
            const box = boxes[index];
            const checked = box.checked === true;
            const recommended = !!(
              box.dataset && box.dataset.recommended === "true"
            );
            if (checked !== recommended) changedByReviewer = true;
            if (checked) labels.push(box.value);
          }
          return changedByReviewer ? labels : [];
        }
      }
    }
    // The task list carries no options, so use what this task's details gave (rememberTaskOptionSet).
    const known = taskOptionSets[normalizeTaskIdValue(taskId)];
    const options = known && known.options;
    if (options && options.length) {
      const states = taskOptionsStates && taskOptionsStates[taskId];
      const defaults = known.defaults;
      const optionCount = options.length;
      for (let index = 0; index < optionCount; index += 1) {
        if (!(index in options)) continue;
        const recommended = defaults[index] === true;
        const checked = states
          ? !!(states["option-" + index] || states[index])
          : recommended;
        if (checked !== recommended) changedByReviewer = true;
        if (checked) {
          labels.push(options[index]);
        }
      }
    }
  } catch (e) {
    _debugLog(`collectSelectedOptionsForTask failed for ${taskId}: ${e}`);
  }
  return changedByReviewer ? labels : [];
}

// Nobody pressed anything when the countdown ends, so an automatic submit that is refused,
// or never arrives, must say so; in silence the page looks hung. The words are the Submit button's
// (app.js submitFeedback): the status first (401/403/5xx), then the server's own sentence (409
// "already answered", 413), then the generic one; a request that failed before any answer came
// gets the message of its failure. It has its own try/catch, so it never throws.
function _showSubmitFailure(response, result, error) {
  try {
    if (typeof showStatus !== "function" || typeof t !== "function") return;
    let text;
    if (error) {
      text = t(
        typeof _classifyFetchError === "function"
          ? _classifyFetchError(error)
          : "status.networkError",
      );
    } else {
      const httpKey =
        typeof _classifyHttpResponse === "function"
          ? _classifyHttpResponse(response)
          : null;
      text = httpKey
        ? t(httpKey)
        : (result && typeof result.message === "string" && result.message) ||
          t("status.submitFailed");
    }
    showStatus(text, "error");
  } catch (e) {
    console.error("Could not show the submit failure:", e);
  }
}

async function submitTaskFeedback(
  taskId,
  feedbackText,
  selectedOptions,
  images,
  onlyTheResubmitPrompt = false,
) {
  // True once the server has taken the answer: what goes wrong after that is the page's own
  // clean-up, not a failed submit, and must not be reported as one.
  let accepted = false;
  // a task answered in the background must not move the reviewer: no focus request, no
  // switch to the next task, and a refusal is only logged (nobody is looking at that task). A task
  // counts as on screen when it is the active one or when no task is active.
  const answeredOnScreen = !activeTaskId || taskId === activeTaskId;
  try {
    const formData = new FormData();
    formData.append("feedback_text", feedbackText);
    formData.append("selected_options", JSON.stringify(selectedOptions));
    // The countdown answers with the resubmit prompt alone. Saying so lets the server count the
    // round as "nobody answered" (the AI then reads the resubmit prompt or the next of
    // resubmit_followups), not as a person.
    if (onlyTheResubmitPrompt) formData.append("auto_resubmit", "1");

    // The images of this task (collectImagesForTask), not whatever the composer holds.
    // Those still being compressed are waited for, or their originals would go out.
    if (typeof waitForImageProcessing === "function") {
      images = await waitForImageProcessing(images);
    }
    const imageCount =
      images && Number.isFinite(images.length) ? images.length : 0;
    for (let imageIndex = 0; imageIndex < imageCount; imageIndex += 1) {
      if (!(imageIndex in images)) continue;
      const img = images[imageIndex];
      if (img && img.file) {
        formData.append(`image_${imageIndex}`, img.file);
      }
    }

    const response = await fetchWithTimeout(
      `/api/tasks/${encodeURIComponent(taskId)}/submit`,
      {
        method: "POST",
        body: formData,
      },
      30000,
    );

    // A refusal need not be JSON (a proxy's 502 is an HTML page): the status decides what the
    // reviewer reads, the same as in app.js submitFeedback. Only a 2xx that is not JSON is an error.
    let data = {};
    try {
      data = await response.json();
    } catch (parseError) {
      if (response.ok) throw parseError;
    }
    if (!data) data = {};

    if (data.success) {
      accepted = true;
      _debugLog(`Task ${taskId} submitted successfully`);

      if (answeredOnScreen) requestFeedbackInputFocus();

      if (taskCountdowns[taskId]) {
        _clearTaskCountdown(taskId);
      }

      if (taskTextareaContents[taskId] !== undefined) {
        delete taskTextareaContents[taskId];
        _debugLog(`Cleared saved textarea content for task ${taskId}`);
      }
      if (taskOptionsStates[taskId] !== undefined) {
        delete taskOptionsStates[taskId];
        _debugLog(`Cleared saved option selection state for task ${taskId}`);
      }
      if (taskImages[taskId] !== undefined) {
        delete taskImages[taskId];
        _debugLog(`Cleared saved image list for task ${taskId}`);
      }

      if (taskId === activeTaskId) {
        const liveTextarea = document.getElementById("feedback-text");
        if (liveTextarea) {
          liveTextarea.value = "";
        }
        if (
          selectedImages &&
          selectedImages.length > 0 &&
          typeof clearAllImages === "function"
        ) {
          clearAllImages();
        }
      }

      if (!_sseConnected) {
        setTimeout(async () => {
          await refreshTasksList();
          if (!answeredOnScreen) return;
          const nextTask = findFirstOpenTask(currentTasks, taskId);
          if (nextTask) {
            _debugLog(`Auto-switching to next task: ${nextTask.task_id}`);
            switchTask(nextTask.task_id);
          } else {
            _debugLog("All tasks completed");
          }
        }, 200);
      }
    } else if (
      onlyTheResubmitPrompt &&
      response.status === 409 &&
      data.error === "task_already_answered"
    ) {
      // Another window (a second tab, the VS Code panel) answered first. This answer held
      // nothing of the reviewer's, so nothing was lost and nothing is reported.
      _debugLog(`Task ${taskId} was answered elsewhere before its countdown`);
      if (!_sseConnected) setTimeout(() => refreshTasksList(), 200);
    } else if (answeredOnScreen) {
      console.error("Submit task failed:", data.error);
      _showSubmitFailure(response, data, null);
      // Not open any more (answered elsewhere, or gone): do not keep offering it until the next poll.
      // Not waited for: what this submit reports must not hang on a list read that stalls, and a
      // list read that fails must not add a second, wrong message to the one shown above.
      if (response.status === 404 || response.status === 409) {
        Promise.resolve(refreshTasksList()).catch(() => {});
      }
    } else {
      _debugLog(
        `Task ${taskId} was not answered in the background: HTTP ${response.status}`,
      );
    }
  } catch (error) {
    if (!accepted && !answeredOnScreen) {
      _debugLog(`Task ${taskId} was not answered in the background: ${error}`);
      return;
    }
    console.error("Submit task feedback failed:", error);
    if (!accepted) _showSubmitFailure(null, null, error);
  }
}

function showNewTaskVisualHint(count) {
  const container = document.getElementById("task-tabs-container");
  if (!container) return;

  const html = document.documentElement;
  const currentTheme = html.getAttribute("data-theme");
  const isLightTheme = currentTheme === "light";

  const createSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 20 20" fill="none" style="flex-shrink: 0; margin-right: 10px;"><path d="M15.5117 1.99707C15.9213 2.0091 16.3438 2.13396 16.6768 2.46679C17.0278 2.81814 17.1209 3.26428 17.0801 3.68261C17.0404 4.08745 16.8765 4.49344 16.6787 4.85058C16.3934 5.36546 15.9941 5.85569 15.6348 6.20898C15.7682 6.41421 15.8912 6.66414 15.9551 6.9453C16.0804 7.4977 15.9714 8.13389 15.4043 8.70116C14.8566 9.24884 13.974 9.54823 13.1943 9.71679C12.7628 9.81003 12.3303 9.86698 11.9473 9.90233C12.0596 10.2558 12.0902 10.7051 11.8779 11.2012L11.8223 11.3203C11.5396 11.8854 11.0275 12.2035 10.4785 12.3965C9.93492 12.5875 9.29028 12.6792 8.65332 12.75C7.99579 12.8231 7.34376 12.8744 6.70117 12.9775C6.14371 13.067 5.63021 13.1903 5.18652 13.3818L5.00585 13.4658C4.53515 14.2245 4.13745 14.9658 3.80957 15.6465C4.43885 15.2764 5.1935 15 5.99999 15C6.27614 15 6.49999 15.2238 6.49999 15.5C6.49999 15.7761 6.27613 16 5.99999 16C5.35538 16 4.71132 16.2477 4.15039 16.6103C3.58861 16.9736 3.14957 17.427 2.91601 17.7773C2.91191 17.7835 2.90568 17.788 2.90136 17.7939C2.88821 17.8119 2.8746 17.8289 2.85937 17.8447C2.85117 17.8533 2.84268 17.8612 2.83398 17.8691C2.81803 17.8835 2.80174 17.897 2.78417 17.9092C2.774 17.9162 2.76353 17.9225 2.75292 17.9287C2.73854 17.9372 2.72412 17.9451 2.70898 17.9521C2.69079 17.9605 2.6723 17.9675 2.65332 17.9736C2.6417 17.9774 2.63005 17.9805 2.61816 17.9834C2.60263 17.9872 2.5871 17.9899 2.57128 17.9922C2.55312 17.9948 2.53511 17.9974 2.5166 17.998C2.50387 17.9985 2.49127 17.9976 2.47851 17.9971C2.45899 17.9962 2.43952 17.9954 2.41992 17.9922C2.40511 17.9898 2.39062 17.9862 2.37597 17.9824C2.36477 17.9795 2.35294 17.9783 2.34179 17.9746C2.33697 17.973 2.33286 17.9695 2.32812 17.9678C2.31042 17.9612 2.29351 17.953 2.27636 17.9443C2.26332 17.9378 2.25053 17.9314 2.23828 17.9238C2.23339 17.9208 2.22747 17.9192 2.22265 17.916C2.21414 17.9103 2.20726 17.9026 2.19921 17.8965C2.18396 17.8849 2.16896 17.8735 2.15527 17.8603C2.14518 17.8507 2.13609 17.8404 2.12695 17.8301C2.11463 17.8161 2.10244 17.8023 2.09179 17.7871C2.08368 17.7756 2.07736 17.7631 2.07031 17.751C2.06168 17.7362 2.05297 17.7216 2.04589 17.706C2.03868 17.6901 2.03283 17.6738 2.02734 17.6572C2.0228 17.6436 2.01801 17.6302 2.01464 17.6162C2.01117 17.6017 2.009 17.587 2.00683 17.5722C2.00411 17.5538 2.00161 17.5354 2.00097 17.5166C2.00054 17.5039 2.00141 17.4912 2.00195 17.4785C2.00279 17.459 2.00364 17.4395 2.00683 17.4199C2.00902 17.4064 2.01327 17.3933 2.0166 17.3799C2.01973 17.3673 2.02123 17.3543 2.02539 17.3418C2.41772 16.1648 3.18163 14.466 4.30468 12.7012C4.31908 12.5557 4.34007 12.3582 4.36914 12.1201C4.43379 11.5907 4.53836 10.8564 4.69921 10.0381C5.0174 8.41955 5.56814 6.39783 6.50585 4.9912L6.73242 4.66894C7.27701 3.93277 7.93079 3.30953 8.61035 2.85156C9.3797 2.33311 10.2221 2 11.001 2C11.7951 2.00025 12.3531 2.35795 12.7012 2.70605C12.7723 2.77723 12.8348 2.84998 12.8896 2.91796C13.2829 2.66884 13.7917 2.39502 14.3174 2.21191C14.6946 2.08056 15.1094 1.98537 15.5117 1.99707ZM17.04 15.5537C17.1486 15.3 17.4425 15.1818 17.6963 15.29C17.95 15.3986 18.0683 15.6925 17.96 15.9463C17.4827 17.0612 16.692 18 15.5 18C14.6309 17.9999 13.9764 17.5003 13.5 16.7978C13.0236 17.5003 12.3691 18 11.5 18C10.6309 17.9999 9.97639 17.5003 9.49999 16.7978C9.02359 17.5003 8.36911 18 7.49999 18C7.22391 17.9999 7 17.7761 6.99999 17.5C6.99999 17.2239 7.22391 17 7.49999 17C8.07039 17 8.6095 16.5593 9.04003 15.5537L9.07421 15.4873C9.16428 15.3412 9.32494 15.25 9.49999 15.25C9.70008 15.25 9.88121 15.3698 9.95996 15.5537L10.042 15.7353C10.4581 16.6125 10.9652 16.9999 11.5 17C12.0704 17 12.6095 16.5593 13.04 15.5537L13.0742 15.4873C13.1643 15.3412 13.3249 15.25 13.5 15.25C13.7001 15.25 13.8812 15.3698 13.96 15.5537L14.042 15.7353C14.4581 16.6125 14.9652 16.9999 15.5 17C16.0704 17 16.6095 16.5593 17.04 15.5537ZM15.4824 2.99707C15.247 2.99022 14.9608 3.04682 14.6465 3.15624C14.0173 3.37541 13.389 3.76516 13.0498 4.01953C12.9277 4.11112 12.7697 4.14131 12.6221 4.10253C12.4745 4.06357 12.3522 3.9591 12.291 3.81933V3.81835C12.2892 3.81468 12.2861 3.80833 12.2822 3.80078C12.272 3.78092 12.2541 3.7485 12.2295 3.70898C12.1794 3.62874 12.1011 3.52019 11.9941 3.41308C11.7831 3.2021 11.4662 3.00024 11.001 2.99999C10.4904 2.99999 9.84173 3.22729 9.16894 3.68066C8.58685 4.07297 8.01568 4.61599 7.5371 5.26269L7.33789 5.54589C6.51634 6.77827 5.99475 8.63369 5.68066 10.2314C5.63363 10.4707 5.5913 10.7025 5.55371 10.9238C7.03031 9.01824 8.94157 7.19047 11.2812 6.05077C11.5295 5.92989 11.8283 6.03301 11.9492 6.28124C12.0701 6.52949 11.967 6.82829 11.7187 6.94921C9.33153 8.11208 7.38648 10.0746 5.91406 12.1103C6.12313 12.0632 6.33385 12.0238 6.54296 11.9902C7.21709 11.8821 7.92723 11.8243 8.54296 11.7558C9.17886 11.6852 9.72123 11.6025 10.1465 11.4531C10.5662 11.3056 10.8063 11.1158 10.9277 10.873L10.9795 10.7549C11.0776 10.487 11.0316 10.2723 10.9609 10.1123C10.918 10.0155 10.8636 9.93595 10.8203 9.88183C10.7996 9.85598 10.7822 9.83638 10.7715 9.82518L10.7607 9.81542L10.7627 9.8164L10.7646 9.81835C10.6114 9.67972 10.5597 9.46044 10.6338 9.26757C10.7082 9.07475 10.8939 8.94726 11.1006 8.94726C11.5282 8.94719 12.26 8.8956 12.9834 8.73925C13.7297 8.5779 14.3654 8.32602 14.6973 7.99413C15.0087 7.68254 15.0327 7.40213 14.9795 7.16698C14.9332 6.96327 14.8204 6.77099 14.707 6.62792L14.5957 6.50195C14.4933 6.39957 14.4401 6.25769 14.4502 6.11327C14.4605 5.96888 14.5327 5.83599 14.6484 5.74902C14.9558 5.51849 15.4742 4.96086 15.8037 4.3662C15.9675 4.07048 16.0637 3.80137 16.085 3.58593C16.1047 3.38427 16.0578 3.26213 15.9697 3.17382C15.8631 3.06726 15.7102 3.00377 15.4824 2.99707Z" fill="#d97757"/></svg>`;

  const themeStyles = isLightTheme
    ? {

        background: "linear-gradient(135deg, #faf9f5 0%, #f2f1ec 100%)",
        color: "#131314",
        border: "1px solid rgba(217, 119, 87, 0.4)",
        boxShadow:
          "0 8px 24px rgba(0, 0, 0, 0.12), 0 0 0 1px rgba(217, 119, 87, 0.15)",
      }
    : {

        background: "rgba(45, 45, 60, 0.95)",
        color: "rgba(245, 245, 247, 0.95)",
        border: "1px solid rgba(255, 255, 255, 0.08)",
        boxShadow: "0 8px 24px rgba(0, 0, 0, 0.35)",
      };

  const existingHint = document.getElementById("new-task-hint");
  if (existingHint && existingHint.parentNode) {
    if (existingHint.__aiiaRemoveTimer) {
      clearTimeout(existingHint.__aiiaRemoveTimer);
    }
    existingHint.parentNode.removeChild(existingHint);
  }

  const hint = document.createElement("div");
  hint.id = "new-task-hint";
  hint.setAttribute("role", "status");
  hint.setAttribute("aria-atomic", "true");
  hint.style.cssText = `
    position: fixed;
    top: 20px;
    right: 20px;
    display: flex;
    align-items: center;
    background: ${themeStyles.background};
    color: ${themeStyles.color};
    padding: 14px 20px;
    border-radius: 12px;
    border: ${themeStyles.border};
    box-shadow: ${themeStyles.boxShadow};
    font-size: 14px;
    font-weight: 500;
    letter-spacing: 0.02em;
    z-index: 10000;
    animation: slideInRight 0.3s cubic-bezier(0.34, 1.56, 0.64, 1), fadeOutUp 0.3s ease-in 2.7s forwards;
    pointer-events: none;
  `;
  // AIIA-XSS-SAFE：createSvg 使用手写 SVG 字面量，不含运行时数据。
  const iconWrapper = document.createElement("span");
  iconWrapper.setAttribute("aria-hidden", "true");
  iconWrapper.innerHTML = createSvg;
  hint.appendChild(iconWrapper);

  // ``_t`` answers with the key when it has no entry, and a hint must not show a key.
  const counted = _t("page.noContent.newTasks", { count: count });
  const label = document.createElement("span");
  label.textContent =
    typeof counted === "string" &&
    counted.length > 0 &&
    counted !== "page.noContent.newTasks"
      ? counted
      : "Received " + count + " new " + (count === 1 ? "question" : "questions");
  hint.appendChild(label);

  document.body.appendChild(hint);

  hint.__aiiaRemoveTimer = setTimeout(() => {
    hint.__aiiaRemoveTimer = null;
    if (hint.parentNode) {
      hint.parentNode.removeChild(hint);
    }
  }, 3000);

  _debugLog(`New-task hint shown for ${count} new task(s)`);
}

function showNewTaskNotification(count, taskIds, summary) {
  try {
    if (
      typeof notificationManager !== "undefined" &&
      notificationManager &&
      typeof notificationManager.dispatchEvent === "function"
    ) {
      notificationManager.dispatchEvent({
        type: "new_tasks",
        count: typeof count === "number" ? count : Number(count),
        taskIds: Array.isArray(taskIds) ? taskIds : [],
        summary: typeof summary === "string" ? summary : "",
      });
      return;
    }
  } catch (e) {

  }

  try {
    showNewTaskVisualHint(count);
  } catch (e) {

  }
}

async function initMultiTaskSupport() {
  _debugLog("Initializing multi-task support…");

  announceBarkTestOpened();

  try {
    await Promise.allSettled([fetchFeedbackPromptsFresh(), refreshTasksList()]);
  } catch (e) {
    console.warn(
      "Initial parallel fetch failed (will still start polling + health check):",
      e,
    );
  }

  startTasksPolling();

  startTasksHealthCheck();

  bindUnsentTextBar();

  const autosaveBindings = setupRealtimeAutosaveListeners();
  if (autosaveBindings.textarea) {
    _debugLog("Enabled real-time textarea autosave");
  }
  if (autosaveBindings.optionsContainer) {
    _debugLog("Enabled real-time option-state autosave");
  }

  _debugLog(
    "Multi-task support initialized (with polling health-check and real-time autosave)",
  );
}

async function refreshTasksList() {
  const ok = await fetchAndApplyTasks("manual");
  if (ok) {
    tasksPollBackoffMs = TASKS_POLL_BASE_MS;
    _debugLog("Task list refreshed manually");
  }

  if (
    !tasksPollingTimer &&
    !(typeof document !== "undefined" && document.hidden)
  ) {
    startTasksPolling();
  }
}

if (typeof window.__aiiaFocusInputRequestAtMs === "undefined") {
  window.__aiiaFocusInputRequestAtMs = 0;
}
var FOCUS_REQUEST_FRESH_MS = 8 * 1000;

function requestFeedbackInputFocus() {
  window.__aiiaFocusInputRequestAtMs = Date.now();
}

function maybeApplyPendingInputFocus() {
  const requestedAt = window.__aiiaFocusInputRequestAtMs;
  if (!requestedAt || Date.now() - requestedAt > FOCUS_REQUEST_FRESH_MS) {
    return;
  }
  if (typeof document === "undefined" || document.hidden) return;
  const textarea = document.getElementById("feedback-text");
  if (!textarea || typeof textarea.focus !== "function") return;

  if (textarea.style && textarea.style.display === "none") {
    window.__aiiaFocusInputRequestAtMs = 0;
    return;
  }
  window.__aiiaFocusInputRequestAtMs = 0;
  try {
    textarea.focus();
    _debugLog("Focused feedback textarea for next task");
  } catch (e) {

  }
}

function handleRealtimeTextareaAutosave(event) {

  window.lastFeedbackTypingAtMs = Date.now();
  window.lastFeedbackTypingTaskId = activeTaskId || null;
  if (!activeTaskId) return;
  const textarea =
    event && event.currentTarget
      ? event.currentTarget
      : document.getElementById("feedback-text");
  if (!textarea) return;
  taskTextareaContents[activeTaskId] = textarea.value;
}

function handleRealtimeOptionsAutosave(event) {
  if (!activeTaskId) return;
  if (!event || !event.target || event.target.type !== "checkbox") return;
  const optionsContainer =
    event && event.currentTarget
      ? event.currentTarget
      : document.getElementById("options-container");
  if (
    !optionsContainer ||
    typeof optionsContainer.querySelectorAll !== "function"
  ) {
    return;
  }
  // The boxes belong to the task they were rendered for, which is not always the active
  // one: switchTask points activeTaskId at the next task before that task's details arrive.
  const ownerTaskId = optionsContainer.dataset
    ? optionsContainer.dataset.renderedTaskId
    : "";
  if (!ownerTaskId) return;
  const checkboxes = optionsContainer.querySelectorAll(
    'input[type="checkbox"]',
  );
  const states = {};
  const checkboxCount = checkboxes.length;
  for (let index = 0; index < checkboxCount; index += 1) {
    if (!(index in checkboxes)) continue;
    const checkbox = checkboxes[index];
    states[checkbox.id] = checkbox.checked;
  }
  taskOptionsStates[ownerTaskId] = states;
}

function bindRealtimeTextareaAutosave(textarea) {
  if (realtimeTextareaAutosaveBinding !== null) {
    if (realtimeTextareaAutosaveBinding.textarea === textarea) {
      return realtimeTextareaAutosaveBinding;
    }
    if (
      realtimeTextareaAutosaveBinding.textarea &&
      typeof realtimeTextareaAutosaveBinding.textarea.removeEventListener ===
        "function"
    ) {
      realtimeTextareaAutosaveBinding.textarea.removeEventListener(
        "input",
        handleRealtimeTextareaAutosave,
      );
    }
    realtimeTextareaAutosaveBinding = null;
  }
  if (!textarea || typeof textarea.addEventListener !== "function") {
    return null;
  }
  textarea.addEventListener("input", handleRealtimeTextareaAutosave);
  realtimeTextareaAutosaveBinding = { textarea: textarea };
  return realtimeTextareaAutosaveBinding;
}

function bindRealtimeOptionsAutosave(optionsContainer) {
  if (realtimeOptionsAutosaveBinding !== null) {
    if (realtimeOptionsAutosaveBinding.optionsContainer === optionsContainer) {
      return realtimeOptionsAutosaveBinding;
    }
    const oldOptionsContainer =
      realtimeOptionsAutosaveBinding.optionsContainer;
    if (
      oldOptionsContainer &&
      typeof oldOptionsContainer.removeEventListener === "function"
    ) {
      oldOptionsContainer.removeEventListener(
        "change",
        handleRealtimeOptionsAutosave,
      );
    }
    realtimeOptionsAutosaveBinding = null;
  }
  if (
    !optionsContainer ||
    typeof optionsContainer.addEventListener !== "function"
  ) {
    return null;
  }
  optionsContainer.addEventListener("change", handleRealtimeOptionsAutosave);
  realtimeOptionsAutosaveBinding = {
    optionsContainer: optionsContainer,
  };
  return realtimeOptionsAutosaveBinding;
}

function setupRealtimeAutosaveListeners() {
  const textarea = document.getElementById("feedback-text");
  const optionsContainer = document.getElementById("options-container");
  return {
    textarea: bindRealtimeTextareaAutosave(textarea),
    optionsContainer: bindRealtimeOptionsAutosave(optionsContainer),
  };
}

if (typeof window !== "undefined") {
  window.multiTaskModule = {
    startTasksPolling,
    stopTasksPolling,
    switchTask,
    initMultiTaskSupport,
    refreshTasksList,

    startTasksHealthCheck,
    stopTasksHealthCheck,

    forceUpdateAllTaskCountdowns,
    installCountdownVisibilitySyncHandlerOnce,
    get sseConnected() {
      return _sseConnected;
    },
    get sseSharedMode() {
      if (!_sseSharedChannel) return "direct";
      return _sseSharedIsLeader ? "leader" : "follower";
    },
  };

  window.refreshTasksList = refreshTasksList;
}

if (
  typeof document !== "undefined" &&
  typeof document.addEventListener === "function"
) {
  document.addEventListener("DOMContentLoaded", () => {

    fetchFeedbackPromptsFresh();
  });
}
