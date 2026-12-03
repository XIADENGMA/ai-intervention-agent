// Inputs for the rule recorders of the render pipeline: link and image destinations, strings for
// `encodeURI`, text for the strike rule, class names of code blocks, lengths around the size cap,
// and DOM fragments for the passes. `ui_render_rules.mjs` runs them through the old page.
//
// The sets mix hand-written cases, which name the known traps, with seeded random ones, which
// find the traps that nobody named.

import { rng } from "./_util.mjs";

const SCHEMES = [
  "http", "https", "HTTP", "Https", "hTTps", "mailto", "MAILTO", "Mailto", "tel", "TEL", "sms", "javascript",
  "JavaScript", "JAVASCRIPT", "vbscript", "data", "file", "ftp", "blob", "about", "ws", "wss", "chrome",
  "view-source", "x-custom", "a", "a+b.c-d", "1http", "-x", "+x", "h\u00e9llo", "\uff48ttp", "",
];
const TAILS = [
  ":", "://", "://x.test/a", ":x", ":alert(1)", ":///x", ":/x", "://u:p@x.test:8080/p?q#f", ":text/html,<b>",
  "://x.test:99999/", "://exa mple.com/", "://x.test/%zz", "://\u4e2d\u6587.test/", "://\u00e9.test", ":\\\\x", "://[::1]/",
  "://[", "://a@b@c/", "://256.256.256.256/", "://0x7f.1/", "://1.2.3/", "://a%41.test/", ":?q", ":#f",
];
const NOISE = [
  "", "", "", " ", "\t", "\n", "\r", "\u0000", "\u0001", "\u001f", "\u007f", "  ", "\u00a0", "\u2028", "\u3000",
  "\ufeff", "\u200b", "\u0085", "\u00ad",
];

function variants(base, r) {
  const out = [base];
  out.push(r.pick(NOISE) + base);
  out.push(base + r.pick(NOISE));
  const cut = r.int(0, Math.min(base.length, 12));
  out.push(base.slice(0, cut) + r.pick(NOISE) + base.slice(cut));
  out.push(base.toUpperCase());
  return out;
}

const RELATIVE = [
  "", " ", "#", "#a", "# a", "#%20", "src/app.py", "./a", "../a", "/a", "/a/b.png", "//x.test", "//x.test/a.png",
  "///x", "////x", "\\\\x", "/\\x", "\\/x", "?q=1", ".", "..", "a:b", "a:", ":a", "a b", "a\tb", "x.test/a",
  "www.x.test", "localhost:8080/a", "C:\\a.png", "C:/a.png", "~/a", "%2F%2Fx.test", "&#106;avascript:x",
  "/\u4e2d\u6587.png", "/a b.png", "/%zz", "/\\evil.test/a.png", "/\t/evil.test", "/\n/evil.test",
];

function unique(list) {
  return [...new Set(list)];
}

// Destinations for `classifyPromptLink`.
export function linkTargets(harvest, seed, randomCount) {
  const r = rng(seed);
  const list = [...harvest.r801_LEFT_ALONE, ...harvest.r801_NEW_TAB, ...harvest.r801_NOT_A_LINK, ...RELATIVE];
  for (const scheme of SCHEMES) {
    for (const tail of TAILS) list.push(...variants(scheme + tail, r));
  }
  const parts = ["http", "https", "javascript", "mailto", "tel", ":", "/", "//", "#", "?", "x", "a", "1", ".", "-", "+", " ", "\t", "\n", "\u0000", "\u00a0", "\u4e2d"];
  for (let i = 0; i < randomCount; i += 1) {
    let text = "";
    for (let j = r.int(1, 8); j > 0; j -= 1) text += r.pick(parts);
    list.push(text);
  }
  return unique(list);
}

const IMAGE_FIXED = [
  "data:image/png;base64,AAAA", "DATA:IMAGE/PNG;base64,AAAA", "Data:Image/SVG+XML,<svg>", " data:image/png,x", "\tdata:image/png,x",
  "\ndata:image/png,x", "\u00a0data:image/png,x", "data:image/", "data:image", "data:imagex/png,x", "data: image/png,x",
  "data:text/html,x", "data:,", "data:", "da\tta:image/png,x", "/a.png", "/", "//", "///a.png", "//x.test/a.png",
  "/\\x", "/\\\\x", "\\\\x", "\\x", "/ /x", "/\t/x", "/\n/x", "/%", "/%zz", "/a b", "/\u4e2d.png", "a.png", "./a.png",
  "../a.png", "?x", "#x", "x", "x:y", ":x", " ", "\t", "http://", "http:", "http:x", "http:/x", "http:\\\\x", "http:/\\x",
  "https://", "https:x", "HTTP://X", "hTtPs://X.test/a.png", "http://x.test", "http://x.test/a.png", "https://x.test/a.png",
  "http://[::1]/a.png", "http://[::1", "http://[x]/", "http://a b/", "http://a%20b/", "http://a%zz/", "http://%41/",
  "http://x.test:0/", "http://x.test:65535/", "http://x.test:65536/", "http://x.test:abc/", "http://x.test:/a",
  "http://256.256.256.256/", "http://1.2.3.4.5/", "http://0x7f.1/", "http://1.2.3/", "http://127.1/", "http://-.x/",
  "http://x..y/", "http://x_y/", "http://xn--/", "http://\u4e2d\u6587.test/a.png", "http://\u00e9.test/", "http://\uff58.test/",
  "http://\u00ad.test/", "http://u:p@x.test/", "http://@x.test/", "http://u@/", "http:///x", "http:////x", "http://x.test/%",
  "http://x.test/ a", "http://x.test/\"", "http://x.test/<>", "ftp://x.test/a.png", "file:///etc/passwd", "blob:http://x.test/u",
  "about:blank", "javascript:alert(1)", "JAVASCRIPT:alert(1)", "java\tscript:alert(1)", "java\nscript:alert(1)",
  " javascript:alert(1)", "\u0001javascript:alert(1)", "vbscript:msgbox(1)", "ws://x.test", "chrome://x", "x-custom://a",
  "mailto:a@b.c", "tel:+1", "//", "///", "\\\\", "////", "/\\", "\\/",
];

// Every ASCII character inside a host, plain and as a percent escape, and every escaped byte alone.
// The URL standard forbids some of them in a host, and a rule that forgets one is easy to miss.
function hostSweep() {
  const list = ["http://%C3%A9.test/", "http://a%c3%a9b/", "https://%E4%B8%AD.test/x.png"];
  for (let code = 0; code < 0x80; code += 1) {
    const ch = String.fromCharCode(code);
    list.push(`http://a${ch}b/`, `https://${ch}a/`, `//a${ch}/x.png`);
  }
  for (let code = 0; code < 0x100; code += 1) {
    const hex = code.toString(16).padStart(2, "0");
    list.push(`http://a%${hex}b/`, `https://a%${hex.toUpperCase()}/`, `http://%${hex}/`);
  }
  return list;
}

// Sources for `classifyPromptImage`.
export function imageSources(harvest, seed, randomCount) {
  const r = rng(seed);
  const list = [...harvest.r886_corpus, ...IMAGE_FIXED, ...hostSweep()];
  for (const scheme of SCHEMES) {
    for (const tail of TAILS) list.push(...variants(scheme + tail, r));
  }
  const parts = [
    "http", "https", "ftp", "data:image/", "://", ":", "/", "//", "\\", "@", "x", "a", "B", "1", "0", ".", "-", "_", "%", "%41",
    "%zz", "[", "]", "::1", " ", "\t", "\n", "#", "?", "\u00e4", "\u4e2d", "\uff58", "\u00ad", "\u200b", "\u0000", "\u007f",
    "\u0080", "xn--", "..", "~", "\ud83d\ude00",
  ];
  for (let i = 0; i < randomCount; i += 1) {
    let text = r.chance(0.5) ? r.pick(["http", "https"]) + r.pick([":", "://", ":/", ":\\\\"]) : "";
    for (let j = r.int(1, 10); j > 0; j -= 1) text += r.pick(parts);
    list.push(text);
  }
  return unique(list);
}

const ENCODE_FIXED = [
  "", "a b", "%", "%25", "%2525", "%zz", "100%", "[x]", "{x}", "|", "^", "`", "\"", "<>", "\\", "a\\b", "\u00e9", "\u4e2d\u6587",
  "\ud83d\ude00", "\u{10ffff}", "http://x.test/a b?c=d e#f g", ";/?:@&=+$,#-_.!~*'()", "\u0000", "\u007f", "\n", "\t",
  "a\u0301", "\uff1a", "\u2028", "\ufeff", "a_(b)_c", "x%00y", "%E4%B8%AD",
];

// Strings for `encodeURI(href).replace(/%25/g, '%')`, the `cleanUrl` of `marked`.
export function encodeStrings(trickyStrings, seed, randomCount) {
  const r = rng(seed);
  const list = [...ENCODE_FIXED, ...trickyStrings];
  const parts = ["%", "25", "zz", "4", "1", "a", "/", " ", "\u00e9", "\ud83d\ude00", "[", "]", "#", "?", "&", "\\", "\"", "<", ">"];
  for (let i = 0; i < randomCount; i += 1) {
    let text = "";
    for (let j = r.int(0, 8); j > 0; j -= 1) text += r.pick(parts);
    list.push(text);
  }
  return unique(list);
}

// Text for `processStrikethrough`.
export function strikeTexts(seed, randomCount) {
  const r = rng(seed);
  const list = [
    "", "~~a~~", "~~a~~ ~~b~~", "~~~a~~~", "~~a~b~~", "~~ ~~", "~~\n~~", "a~~b~~c~~d~~e", "~~~~", "~~a~~~~b~~", "~~a", "a~~",
    "~a~", "~~a\nb~~", "~~a~~\n~~b~~", "x ~~y~~ z", "~~&~~", "~~<b>~~", "~~\u4e2d\u6587~~", "~~\ud83d\ude00~~", "~~~~~~", "~~a~~~",
    "~~~a~~", "~ ~a~~ ~", "~~a~~~~", "~~~~a~~", "\\~~a~~", "~~a\\~~", "~~a~~b~~", "~~a~~~b~~",
  ];
  const parts = ["~", "~~", "a", "b", " ", "\n", "*", "&", "<", ">", "~~a~~", "x y", "\u4e2d", "\\"];
  for (let i = 0; i < randomCount; i += 1) {
    let text = "";
    for (let j = r.int(1, 9); j > 0; j -= 1) text += r.pick(parts);
    list.push(text);
  }
  return unique(list);
}

// Class names of a `<code>` element.
export function codeClasses() {
  return unique([
    "", "language-js", "language-python", "language-c++", "language-c", "language-", "language-a-b", "language-a_b", "language-A1",
    "language-\u4e2d\u6587", "language-\u00e9", "language- js", "lang-js", "x language-js", "language-js language-py",
    "language-+", "language--", "language-_", "language-text", "language-TEXT", "language-Text", "xlanguage-js", "language-js-x",
    "language-js.x", "language-12", "hljs language-bash", "language-language-js", "language-", "language-  js", "LANGUAGE-js",
    "language-\u00df", "language-i\u0307", "language-ǆ", "language-a\tb", "language-a\nb", "  language-js", "language-js  ",
    // Names that marked writes after the first word of an info string, and that Prism's pattern
    // takes or rejects: a plus sign, a tag, a reference, a hash sign, an upper-case text, a name
    // that is `none`, a prefix in another case, and a no-break space or a vertical tab, which
    // are white space for the pattern and not for the class list.
    "language-+x", "language-<script>alert(1)</script>", "language-&quot;x", "language-Text+", "language-C#",
    "language-c-sharp", "language-none", "language-NONE", "Language-JS", "lang-JS", "language-TEXT-x",
    "language-js\u00a0x", "language-js\u000bx", "language-\u4e2d\u6587x", "language-x language-y",
  ]);
}

// Lengths around the cap of 200,000 UTF-16 units. A chunk of two units counts twice.
export function limitCases() {
  const chunks = [
    ["a", 1], ["\ud83d\ude00", 2], ["\u4e2d", 1], ["\r\n", 2], ["\u{10ffff}", 2], ["\ud83d\ude00a", 3],
  ];
  const cases = [];
  for (const [chunk, units] of chunks) {
    const edge = Math.floor(200000 / units);
    for (const times of [0, 1, edge - 1, edge, edge + 1, edge + 2]) cases.push({ chunk, times });
  }
  return cases;
}

// Short texts for the plain view.
export const PLAIN_TEXTS = [
  "", "a", "<b>&amp;</b>", "a\r\nb\rc\nd", "\u00a0", "\"'", "x".repeat(10), "<script>alert(1)</script>", "a & b < c > d", "\u4e2d\u6587 \ud83d\ude00",
  "line one\n\nline three", "  indented  ", "\tTab", "tail\n", "\n\nlead", "\u2028\u2029", "\u0000", "&lt; &#35;", "\ud83d\ude00".repeat(5),
];

// Markup for the passes, in shapes that `marked` never writes but that the DOM passes must
// still handle: nesting, anchors without a destination, images inside anchors, upper case.
export const PASS_FRAGMENTS = [
  ["plain_text", "text"],
  ["strike_simple", "<p>~~a~~</p>"],
  ["strike_in_em", "<p><em>~~a~~</em> ~~b~~ <strong>x ~~c~~ y</strong></p>"],
  ["strike_split_by_element", "<p>~~a <em>b</em> c~~</p>"],
  ["strike_in_code", "<p><code>~~a~~</code></p><pre><code>~~b~~</code></pre>"],
  ["strike_in_math_span", '<p><span class="tex2jax_process">$~~a~~$</span> ~~b~~</p>'],
  ["strike_in_nested_math_span", '<p><span class="tex2jax_process"><em>~~a~~</em></span></p>'],
  ["strike_in_link", '<p><a href="http://x.test/">~~a~~</a></p>'],
  ["strike_in_table", "<table><tbody><tr><td>~~a~~</td></tr></tbody></table>"],
  ["strike_across_br", "<p>~~a<br>b~~</p>"],
  ["strike_adjacent", "<p>~~a~~~~b~~</p>"],
  ["strike_entity", "<p>~~a &amp; b~~ &lt;~~c~~&gt;</p>"],
  ["link_http", '<p><a href="http://x.test/">a</a></p>'],
  ["link_https_title", '<p><a href="https://x.test/a?b=c#d" title="T">a</a></p>'],
  ["link_hash", '<p><a href="#top">a</a></p>'],
  ["link_mailto_tel", '<p><a href="mailto:a@b.c">a</a> <a href="tel:+1">b</a></p>'],
  ["link_relative", '<p><a href="src/app.py">a <em>b</em></a></p>'],
  ["link_javascript", '<p><a href="javascript:alert(1)">a</a></p>'],
  ["link_javascript_obfuscated", '<p><a href="jav&#x09;ascript:alert(1)">a</a> <a href=" JaVaScRiPt:x">b</a></p>'],
  ["link_data", '<p><a href="data:text/html,x">a</a></p>'],
  ["link_empty", '<p><a href="">a</a> <a href="  ">b</a></p>'],
  ["link_no_href", "<p><a>a</a> <a>b</a></p>"],
  ["link_protocol_relative", '<p><a href="//x.test/a">a</a></p>'],
  ["link_nested_formatting", '<p><a href="data:x"><strong>a</strong> <code>b</code></a></p>'],
  ["link_with_existing_target", '<p><a href="http://x.test/" target="_self" rel="x">a</a></p>'],
  ["link_upper_case", '<p><A HREF="HTTP://X.TEST/">a</A></p>'],
  ["link_removed_in_link_removed", '<p><a href="x"><a href="y">a</a></a></p>'],
  ["link_image_inside", '<p><a href="http://x.test/"><img src="http://x.test/i.png" alt="i"></a></p>'],
  ["link_removed_image_inside", '<p><a href="x"><img src="http://x.test/i.png" alt="i"></a></p>'],
  ["image_http", '<p><img src="http://x.test/i.png" alt="a"></p>'],
  ["image_title", '<p><img src="/api/x.png" alt="a" title="t"></p>'],
  ["image_data", '<p><img src="data:image/png;base64,AAAA" alt="a"></p>'],
  ["image_data_svg", '<p><img src="data:image/svg+xml,%3Csvg%3E" alt="a"></p>'],
  ["image_javascript", '<p>x <img src="javascript:alert(1)" alt="a b"> y</p>'],
  ["image_dropped_no_alt", '<p>x <img src="javascript:alert(1)"> y</p>'],
  ["image_dropped_empty_alt", '<p>x <img src="javascript:alert(1)" alt=""> y</p>'],
  ["image_dropped_entity_alt", '<p>x <img src="file:///a" alt="a &amp; &lt;b&gt;"> y</p>'],
  ["image_relative", '<p><img src="a.png" alt="a"></p>'],
  ["image_empty_src", '<p><img src="" alt="a"></p>'],
  ["image_no_src", '<p><img alt="a"></p>'],
  ["image_protocol_relative", '<p><img src="//x.test/a.png" alt="a"></p>'],
  ["image_fragment", '<p><img src="#x" alt="a"></p>'],
  ["image_two_in_a_row", '<p><img src="http://x.test/1.png" alt="1"><img src="x:y" alt="2"><img src="/3.png" alt="3"></p>'],
  ["image_alt_only_space", '<p><img src="x:y" alt=" "></p>'],
  ["image_with_zoom_attributes", '<p><img src="/a.png" alt="a" data-aiia-zoom="1" tabindex="3" role="img"></p>'],
  ["image_in_link_with_href", '<p><a href="http://x.test/"><img src="/a.png" alt="a"></a></p>'],
  ["image_in_link_without_href", '<p><a><img src="/a.png" alt="a"></a></p>'],
  ["image_in_removed_link", '<p><a href="nope"><img src="/a.png" alt="a"></a></p>'],
  ["image_alt_with_spaces", '<p><img src="/a.png" alt="  padded  "></p>'],
  ["image_in_table", '<table><tbody><tr><td><img src="/a.png" alt="a"></td></tr></tbody></table>'],
  ["code_plain", "<pre><code>a\nb\n</code></pre>"],
  ["code_language", '<pre><code class="language-js">a\n</code></pre>'],
  ["code_language_upper", '<pre><code class="language-C++">a\n</code></pre>'],
  ["code_language_text", '<pre><code class="language-text">a\n</code></pre>'],
  ["code_language_none", '<pre><code class="x">a\n</code></pre>'],
  ["code_no_code_element", "<pre>a\nb</pre>"],
  ["code_empty", "<pre><code></code></pre>"],
  ["code_entities", "<pre><code>&lt;b&gt; &amp; &quot;</code></pre>"],
  ["code_two_blocks", '<pre><code class="language-a">1\n</code></pre><p>x</p><pre><code class="language-b">2\n</code></pre>'],
  ["code_in_list", "<ul><li><pre><code>a\n</code></pre></li></ul>"],
  ["code_in_quote", "<blockquote><pre><code>a\n</code></pre></blockquote>"],
  ["code_with_inline_markup", "<pre><code>a<b>b</b>c</code></pre>"],
  ["code_with_span_tokens", '<pre class="language-js"><code class="language-js"><span class="token keyword">let</span> a</code></pre>'],
  ["code_inline_untouched", "<p><code>a</code> and <code>~~b~~</code></p>"],
  ["code_pre_with_class", '<pre class="x"><code class="language-py">a\n</code></pre>'],
  ["code_pre_empty", "<pre></pre>"],
  ["code_crlf", "<pre><code>a\r\nb</code></pre>"],
  ["table_all", "<table><thead><tr><th>a</th></tr></thead><tbody><tr><td>b</td></tr></tbody></table>"],
  ["task_list", '<ul><li><input checked="" disabled="" type="checkbox"> a</li></ul>'],
  ["math_span", '<p>a <span class="tex2jax_process">$x$</span> b</p>'],
  ["entities", "<p>&amp; &lt; &gt; &quot; &#35; &copy;</p>"],
  ["comment", "<p>a</p><!-- c --><p>b</p>"],
  ["whitespace_only", "  \n  "],
  ["line_breaks", "<p>a<br>b<br />c</p><hr>"],
  ["nested_lists", "<ul><li>a<ul><li>b</li></ul></li></ul><ol start=\"3\"><li>c</li></ol>"],
  ["headings", "<h1>a</h1><h2>b</h2><h3>c</h3><h4>d</h4><h5>e</h5><h6>f</h6>"],
];
