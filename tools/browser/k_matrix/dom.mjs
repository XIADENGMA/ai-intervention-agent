// The DOM of a page, reduced to what row A-02 and row K-05 compare, and the diff of two of them.
//
// `pageSnapshot` runs in the page. It walks `body` and keeps, for each element, its tag, id, class
// set, `role`, every `aria-*` attribute, the `hidden` attribute, every `data-*` attribute and the
// text of its own text nodes, with the white space collapsed and the nonce and `?v=` values
// removed. An element that is not rendered (`display: none` on it or an ancestor) is marked once,
// at the top of its hidden part. A second set of attributes (`x`) holds what a person meets
// without the tree knowing it: the title, the placeholder, the tab index, the value of a field.
// It is compared too, but `diffTrees` reports the two sets apart.
//
// `diffTrees` aligns the children of two nodes by their signatures, so that one missing element
// does not shift every sibling after it.

// Runs in the page. Nothing from outside may be used.
export function pageSnapshot() {
  const SKIP = new Set(["script", "style", "link", "meta", "noscript", "template", "head", "title"]);
  const SVG = "http://www.w3.org/2000/svg";
  const squash = (text) =>
    String(text)
      .replace(/\s+/g, " ")
      .trim()
      .replace(/\?v=[0-9A-Za-z._-]+/g, "?v=")
      .replace(/nonce-[A-Za-z0-9_-]+/g, "nonce-")
      .replace(/(?:https?:\/\/)?\b\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST")
      .replace(/\/[^\s"']*\/(?:oracle|rust)-state\//g, "STATE/")
      .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "UUID");
  // The id of a picture preview holds the time and a random number: `preview-1796313595271.9253`.
  const idText = (id) => id.replace(/^(preview-)\d[\d.]*$/, "$1N");
  const link = (value) => {
    const text = String(value);
    if (text.startsWith("data:")) return `data:${text.slice(5, text.indexOf(";") > 0 ? text.indexOf(";") : 20)}[${text.length}]`;
    return squash(text);
  };
  const shownOf = (el) => (typeof el.checkVisibility === "function" ? el.checkVisibility() : el.getClientRects().length > 0);
  const EXTRA_ATTRS = ["tabindex", "title", "placeholder", "alt", "type", "for", "name", "open", "disabled", "readonly", "contenteditable", "draggable", "accept", "multiple", "min", "max", "step", "rows", "maxlength", "target", "rel", "autocomplete", "inputmode", "enterkeyhint", "spellcheck", "inert"];
  const FIELDS = new Set(["input", "textarea", "select"]);
  // The old scripts mark an element once its handler is bound (`data-aiia-submit-click-wired`).
  // That is bookkeeping of the old wiring and not part of the page. It is counted, not compared.
  // The two render caches of the description (`data-rendered-content`, `data-rendered-prompt`) are
  // the same kind of mark: which of them is set depends on which of two requests answers first.
  const MARK = /^(?:data-aiia-(?:[a-z0-9]+-)*wired|data-rendered-content|data-rendered-prompt)$/;
  const marks = [];

  function build(el, parentShown) {
    const out = { t: el.localName };
    if (el.id) out.id = idText(el.id);
    const classes = [...el.classList].sort();
    if (classes.length) out.c = classes;
    const role = el.getAttribute("role");
    if (role !== null) out.role = role;
    const aria = {};
    const data = {};
    for (const attribute of el.attributes) {
      if (attribute.name.startsWith("aria-")) {
        aria[attribute.name] = squash(attribute.value);
      } else if (MARK.test(attribute.name)) {
        marks.push(attribute.name);
      } else if (attribute.name.startsWith("data-")) {
        data[attribute.name] = squash(attribute.value);
      }
    }
    if (Object.keys(aria).length) out.aria = aria;
    if (Object.keys(data).length) out.data = data;
    if (el.hasAttribute("hidden")) out.hidden = true;
    const shown = parentShown ? shownOf(el) : false;
    if (parentShown && !shown) out.hiddenTop = true;

    const x = {};
    for (const name of EXTRA_ATTRS) {
      if (el.hasAttribute(name)) x[name] = squash(el.getAttribute(name));
    }
    if (el.hasAttribute("href")) x.href = link(el.getAttribute("href"));
    if (el.hasAttribute("src")) x.src = link(el.getAttribute("src"));
    if (FIELDS.has(out.t)) {
      if (el.type === "checkbox" || el.type === "radio") x.checked = el.checked;
      else if (el.type !== "file") x.value = squash(el.value);
    }
    if (Object.keys(x).length) out.x = x;

    // A picture is one unit here: its inner shapes carry no text and no state.
    if (el.namespaceURI === SVG) return out;

    const own = [];
    const kids = [];
    for (const child of el.childNodes) {
      if (child.nodeType === 3) {
        const text = squash(child.nodeValue);
        if (text) own.push(text);
      } else if (child.nodeType === 1 && !SKIP.has(child.localName)) {
        kids.push(build(child, parentShown && shown));
      }
    }
    if (own.length) out.text = own.join(" ");
    if (kids.length) out.k = kids;
    return out;
  }

  const root = document.documentElement;
  const info = {
    title: squash(document.title),
    html: { lang: root.getAttribute("lang"), dir: root.getAttribute("dir"), classes: [...root.classList].sort(), theme: root.getAttribute("data-theme") },
    ids: [...document.querySelectorAll("[id]")].map((el) => idText(el.id)),
    marks,
    body: { classes: [...document.body.classList].sort() },
    tree: build(document.body, true),
  };

  // Every element that Tab reaches, in the order Tab takes: the positive tab indexes first, then
  // the rest in the order of the document. An element counts when it is rendered, not disabled
  // and not under an `inert` ancestor.
  const reachable = (el) => {
    if (el.disabled || el.tabIndex < 0) return false;
    if (el.closest("[inert]")) return false;
    try {
      return el.checkVisibility({ visibilityProperty: true });
    } catch {
      return shownOf(el);
    }
  };
  const describe = (el) => `${el.localName}${el.id ? `#${el.id}` : ""}${[...el.classList].sort().map((name) => `.${name}`).join("")}${el.getAttribute("role") ? `[${el.getAttribute("role")}]` : ""}`;
  const focusable = [...document.querySelectorAll('a[href], area[href], button, input:not([type="hidden"]), select, textarea, summary, iframe, [tabindex], [contenteditable=""], [contenteditable="true"]')].filter(reachable);
  const positive = focusable.filter((el) => el.tabIndex > 0).sort((a, b) => a.tabIndex - b.tabIndex);
  info.tabbables = [...positive, ...focusable.filter((el) => el.tabIndex === 0)].map(describe);
  return info;
}

// ---- the diff ----------------------------------------------------------------------------------

const signature = (node) => `${node.t}${node.id ? `#${node.id}` : ""}${node.c ? `.${node.c.join(".")}` : ""}`;

// The longest common subsequence of two lists of signatures, as pairs of indexes.
function align(left, right) {
  const rows = left.length;
  const cols = right.length;
  const size = Array.from({ length: rows + 1 }, () => new Uint32Array(cols + 1));
  for (let i = rows - 1; i >= 0; i -= 1) {
    for (let j = cols - 1; j >= 0; j -= 1) {
      size[i][j] = left[i] === right[j] ? size[i + 1][j + 1] + 1 : Math.max(size[i + 1][j], size[i][j + 1]);
    }
  }
  const pairs = [];
  let i = 0;
  let j = 0;
  while (i < rows && j < cols) {
    if (left[i] === right[j]) {
      pairs.push([i, j]);
      i += 1;
      j += 1;
    } else if (size[i + 1][j] >= size[i][j + 1]) {
      i += 1;
    } else {
      j += 1;
    }
  }
  return pairs;
}

const show = (value) => {
  const text = JSON.stringify(value);
  return text === undefined ? "none" : text.length > 160 ? `${text.slice(0, 157)}...` : text;
};

const FIELDS = ["id", "c", "role", "aria", "data", "hidden", "hiddenTop", "text", "x"];

// The differences between two trees as { path, part, field, old, new }. `part` is `core` for the
// fields that the brief names (`x` and its keys are `extra`). At most `limit` entries.
export function diffTrees(oldNode, newNode, limit = 40) {
  const out = [];
  const walk = (left, right, path) => {
    if (out.length >= limit) return;
    for (const field of FIELDS) {
      if (field === "x") continue;
      if (show(left[field]) !== show(right[field])) {
        out.push({ path, part: "core", field, old: show(left[field]), new: show(right[field]) });
      }
    }
    const leftExtra = left.x || {};
    const rightExtra = right.x || {};
    for (const key of new Set([...Object.keys(leftExtra), ...Object.keys(rightExtra)])) {
      if (show(leftExtra[key]) !== show(rightExtra[key])) {
        out.push({ path, part: "extra", field: key, old: show(leftExtra[key]), new: show(rightExtra[key]) });
      }
    }
    const leftKids = left.k || [];
    const rightKids = right.k || [];
    const pairs = align(leftKids.map(signature), rightKids.map(signature));
    let at = 0;
    let to = 0;
    const flush = (leftEnd, rightEnd) => {
      for (; at < leftEnd; at += 1) out.push({ path: `${path} > ${signature(leftKids[at])}`, part: "core", field: "element", old: "present", new: "missing" });
      for (; to < rightEnd; to += 1) out.push({ path: `${path} > ${signature(rightKids[to])}`, part: "core", field: "element", old: "missing", new: "present" });
    };
    for (const [i, j] of pairs) {
      flush(i, j);
      walk(leftKids[i], rightKids[j], `${path} > ${signature(leftKids[i])}`);
      at = i + 1;
      to = j + 1;
    }
    flush(leftKids.length, rightKids.length);
  };
  walk(oldNode, newNode, "body");
  return out.slice(0, limit);
}

// The differences between two snapshots of a page: the id list, the Tab order, the attributes of
// `html` and `body`, and the tree.
export function diffSnapshots(oldSnap, newSnap, limit = 40) {
  const out = [];
  const oldIds = new Set(oldSnap.ids);
  const newIds = new Set(newSnap.ids);
  for (const id of oldIds) if (!newIds.has(id)) out.push({ path: "ids", part: "core", field: "id", old: id, new: "missing" });
  for (const id of newIds) if (!oldIds.has(id)) out.push({ path: "ids", part: "core", field: "id", old: "missing", new: id });
  for (const key of ["title", "html", "body"]) {
    if (show(oldSnap[key]) !== show(newSnap[key])) out.push({ path: key, part: "core", field: key, old: show(oldSnap[key]), new: show(newSnap[key]) });
  }
  if (show(oldSnap.tabbables) !== show(newSnap.tabbables)) {
    const pairs = align(oldSnap.tabbables, newSnap.tabbables);
    const keptOld = new Set(pairs.map(([i]) => i));
    const keptNew = new Set(pairs.map(([, j]) => j));
    oldSnap.tabbables.forEach((entry, at) => {
      if (!keptOld.has(at)) out.push({ path: "tab order", part: "core", field: `position ${at}`, old: entry, new: "not in the new order" });
    });
    newSnap.tabbables.forEach((entry, at) => {
      if (!keptNew.has(at)) out.push({ path: "tab order", part: "core", field: `position ${at}`, old: "not in the old order", new: entry });
    });
    if (!out.some((item) => item.path === "tab order")) out.push({ path: "tab order", part: "core", field: "order", old: "same set", new: "other order" });
  }
  out.push(...diffTrees(oldSnap.tree, newSnap.tree, limit));
  return out.slice(0, limit);
}
