// Records `normalizeLang`, `detectLang` and `setLang` of `static/js/i18n.js`.
//
// Output: contract/vectors/ui_lang.json. The Rust replay is
// `crates/aiia-ui-core/tests/vectors_ui_lang.rs`.
//
//     node tools/golden/js/ui_lang.mjs

import { loadPageScripts, memoryStorage, rng, trickyStrings, writeVectors } from "./_util.mjs";

const location = { search: "", href: "http://localhost/" };
const navigator = { language: undefined };
const documentElement = { lang: "", dir: "" };
const document = { documentElement, querySelectorAll: () => [] };
const localStorage = memoryStorage();

const context = loadPageScripts(["i18n.js"], {
  document,
  navigator,
  location,
  localStorage,
  URL,
  URLSearchParams,
});
const api = context.AIIA_I18N;
if (!api) throw new Error("i18n.js did not define AIIA_I18N");

// ---- normalizeLang ------------------------------------------------------------------------

const BASES = [
  "", "en", "EN", "en-US", "english", "zh", "ZH", "zh-CN", "zh-cn", "zh-Hans", "zh-SG", "zh-TW",
  "zh-tw", "zh-HK", "zh-hk", "zh-MO", "zh-mo", "zh-Hant", "zh-hant", "zh-Hant-TW", "zh-hant-hk",
  "zh-hant-", "zh-hantx", "zh-Hant_TW", "zh_TW", "zht", "zhx", "pseudo", "PSEUDO", "Pseudo", "xx",
  "XX", "xx-ac", "XX-AC", "xx-bb", "xx-", "pseudo2", "fr", "de-AT", "ja", "ar", "e", "z",
];
const SPACE_CHARS = [" ", "\t", "\n", "\r", "\u000b", "\u000c", "\u00a0", "\u1680", "\u2000", "\u200a",
  "\u2028", "\u2029", "\u202f", "\u205f", "\u3000", "\ufeff", "\u0085", "\u200b", "\u180e", "\u001c", "\u001f"];

const rawInputs = [];
const seen = new Set();
const add = (text) => {
  if (!seen.has(text)) {
    seen.add(text);
    rawInputs.push(text);
  }
};
// Every kind of white space around the tags that matter, and the common ones around the rest.
const KEY_SPACE = [" ", "\t", "\ufeff", "\u0085", "\u00a0", "\u2028"];
const KEY_BASES = ["en", "zh-TW", "zh", "pseudo", "xx"];
for (const base of BASES) {
  add(base);
  const spaces = KEY_BASES.includes(base) ? SPACE_CHARS : KEY_SPACE;
  for (const space of spaces) {
    add(`${space}${base}`);
    add(`${base}${space}`);
    add(`${space}${base}${space}`);
  }
}
// Random tags built from the pieces that decide the answer.
const PIECES = ["zh", "en", "pseudo", "xx", "ac", "-", "-", "_", "hant", "hans", "tw", "hk", "mo",
  "cn", "sg", "TW", "Hant", "ZH", "En", " ", "\t", "\ufeff", "\u0085", "\u00a0", "1", "é"];
const r = rng(20260301);
for (let i = 0; i < 700; i += 1) {
  const count = r.int(1, 6);
  let text = "";
  for (let j = 0; j < count; j += 1) text += r.pick(PIECES);
  add(text);
}
for (const text of trickyStrings(77, 300, 12)) add(text);
// Letters whose lower case is another letter or several, and ones that fold into ASCII.
for (const text of ["\u212a", "\u0130n", "ZH-T\u0057", "\u017f", "\u1e9e", "\u03a3", "\u212b", "ZH\u0130"]) add(text);

const normalize = rawInputs.map((raw) => ({ raw, lang: api.normalizeLang(raw) }));

// ---- detectLang ---------------------------------------------------------------------------

function detect(hints) {
  location.search = hints.query === null ? "" : `?lang=${encodeURIComponent(hints.query)}`;
  localStorage.clear();
  if (hints.stored !== null) localStorage.setItem("aiia_i18n_lang", hints.stored);
  if (hints.global === null) delete context.__AIIA_I18N_LANG;
  else context.__AIIA_I18N_LANG = hints.global;
  navigator.language = hints.navigator === null ? undefined : hints.navigator;
  return api.detectLang();
}

const SMALL = [null, "", "zh-TW", "fr"];
const BIG = [null, "", "en", "zh-CN", "zh-HK", "pseudo", "fr", " ", "\ufeffzh-tw", "\u0085zh", "xx", "ZH-hant-TW"];
const hintCases = [];
for (const query of SMALL) for (const stored of SMALL) for (const global of SMALL) for (const nav of SMALL) {
  hintCases.push({ query, stored, global, navigator: nav });
}
for (let i = 0; i < 500; i += 1) {
  hintCases.push({ query: r.pick(BIG), stored: r.pick(BIG), global: r.pick(BIG), navigator: r.pick(BIG) });
}
const detectVectors = hintCases.map((hints) => ({ ...hints, lang: detect(hints) }));

// ---- setLang ------------------------------------------------------------------------------

const setLangVectors = [];
for (const raw of ["en", "zh-CN", "zh-TW", "pseudo", "xx", "zh-hk", "fr", "", " ZH ", "\ufeffen"]) {
  documentElement.lang = "";
  documentElement.dir = "";
  localStorage.clear();
  api.setLang(raw);
  setLangVectors.push({
    raw,
    lang: api.getLang(),
    html_lang: documentElement.lang,
    html_dir: documentElement.dir,
    stored: localStorage.getItem("aiia-page-language"),
  });
}

writeVectors("ui_lang", {
  source: "static/js/i18n.js normalizeLang, detectLang, setLang",
  default_lang: api.DEFAULT_LANG,
  normalize,
  detect: detectVectors,
  set_lang: setLangVectors,
});
