// Hand-written Markdown inputs for the render recorders, and a seeded generator for random ones.
//
// The 115 cases of `inputs/ui_render_corpus.json` were chosen when the pipeline was researched:
// 59 chunks of the repository's own documents and 56 edge cases. The cases here add what that set
// misses: the places where `marked` and a CommonMark parser are known to disagree, every way that
// a link or an image can be hostile, and the tables of the old Python tests for the page.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { rng } from "./_util.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));

export function readInput(name) {
  return JSON.parse(fs.readFileSync(path.join(HERE, "inputs", name), "utf8"));
}

// Raw HTML at the start of a line, in every container a line can sit in, and every kind of start.
const HTML_LINES = [
  ["html_after_quote_lazy", "> text\n<div>x</div>"],
  ["html_after_item_lazy", "- item\n<div>x</div>"],
  ["html_after_item_indented", "- item\n  <div>x</div>"],
  ["html_in_quote", "> <div>x</div>"],
  ["html_in_quote_after_text", "> text\n> <div>x</div>"],
  ["html_in_item", "- <div>x</div>"],
  ["html_in_ordered_item", "1. <b>x</b> y"],
  ["html_in_nested", "> - <div>x</div>\n> - y"],
  ["html_indent_one", " <div>x</div>"],
  ["html_indent_three", "   <div>x</div>\nnext"],
  ["html_indent_four_is_code", "    <div>x</div>"],
  ["html_after_tab", "\t<div>x</div>"],
  ["html_after_heading", "# h\n<div>x</div>\ntext"],
  ["html_after_fence", "```\ncode\n```\n<div>x</div>"],
  ["html_after_table", "| a |\n|---|\n| b |\n<div>x</div>"],
  ["html_interrupts_paragraph", "text\n<div>\nmore"],
  ["html_does_not_interrupt_inline_tag", "text\n<span>\nmore"],
  ["html_comment_interrupts", "text\n<!-- c -->\nmore"],
  ["html_pi_interrupts", "text\n<?x y?>\nmore"],
  ["html_declaration_interrupts", "text\n<!DOCTYPE html>\nmore"],
  ["html_cdata_interrupts", "text\n<![CDATA[x]]>\nmore"],
  ["html_script_interrupts", "text\n<script>\nalert(1)\n</script>\nmore"],
  ["html_pre_interrupts", "text\n<pre>\n**x**\n</pre>\nmore"],
  ["html_style_interrupts", "text\n<style>\n**x**\n</style>\nmore"],
  ["html_textarea_interrupts", "text\n<textarea>\n**x**\n</textarea>\nmore"],
  ["html_textarea_upper_does_not_interrupt", "text\n<TEXTAREA rows=2>\n**x**\n</TEXTAREA>\nmore"],
  ["html_upper_tag_does_not_interrupt", "text\n<DIV>\nmore\n<Div>\nmore\n<P>\nmore"],
  ["html_upper_raw_does_not_interrupt", "text\n<SCRIPT>\nmore\n<Pre>\nmore\n<STYLE>\nmore\n<Textarea>\nmore"],
  ["html_lower_cdata_does_not_interrupt", "text\n<![cdata[x]]>\nmore"],
  ["html_lower_declaration_interrupts", "text\n<!doctype html>\nmore"],
  ["html_upper_tag_in_quote_does_not_interrupt", "> text\n> <DIV>\n> more"],
  ["html_upper_tag_lazy_after_quote_does_not_interrupt", "> text\n<DIV>\nmore\n\n> text\n<![cdata[x]]>\nmore"],
  ["html_upper_tag_in_quote_in_item_does_not_interrupt", "- > item\n  > <DIV>\n  > more"],
  ["html_upper_tag_after_item_ends_it", "- item\n<DIV>\nmore\n\n1. item\n<Script>\nmore\n\n* item\n<![cdata[x]]>\nmore"],
  ["html_upper_tag_indented_in_item", "- item\n  <DIV>\n  more"],
  ["html_raw_name_prefix_does_not_interrupt", "text\n<prefix>\n**x**\n<styled>\n**y**\n<textareas>\nmore"],
  ["html_new_item_after_tag_line_is_no_underline", "* <DIV>\n* ---\n\n<script>\n1. ---\n\n<BR/>\n+ ---"],
  ["html_numbered_line_in_paragraph_is_text", "a\n2. b\n<DIV>\n\nc\n3) d\n<Pre>\n\n|---|\n2) ===\n<DIV>\n\ne\n2. - f\n<DIV>"],
  ["html_one_in_paragraph_starts_a_list", "a\n1. b\n<DIV>\n\nc\n1) d\n<Pre>"],
  ["html_fence_ends_with_its_item", "+ ```\n- > <br>\n\n- ```js\n- <br>\n\n* ```\n* <br>"],
  ["html_fence_in_quote_ends_at_a_blank_line", "> ```\n\n> <script>\n> **bold**\n\n> ```js\n\n> <style>\n> **bold**"],
  ["html_fence_in_quote_ends_at_a_line_with_four_blanks", "> ```\n    > x\n> <script>\n> **bold**\n\n> ```\n     > x\n> <style>\n> **bold**"],
  ["html_fence_ends_with_item_on_a_continuation_line", "2) <textarea>\n   ```js\n> - <br>"],
  ["html_fence_stays_open_over_blank_lines_in_an_item", "- a\n  ```\n\n  <br>\n  ```\nafter"],
  ["html_tab_continuation_in_item", "- i\n\t</DIV>\n\n1. text\n\t<custom-tag> text\n\n- a\n\t<![cdata[x]]>"],
  ["html_thematic_break_is_no_list_marker", "- - -\n-->\n<STYLE>\n\n* * *\ntext\n<STYLE>\n<P>\n\n1. - - -\n<custom-tag>\n<P>"],
  ["html_item_after_heading_in_item", "- a\n  ## h\n <Pre>\n\n- <br>\n  ## h\n<Pre>"],
  ["html_lazy_line_after_hr_item_is_new_paragraph", "1. ---\n<custom-tag>\n<P>\n\n- ***\nlazy\n<DIV>"],
  ["html_item_keeps_tight_with_break_line", "- a\n  <b>\n  ---\n\n* <?x y?>\n    ---"],
  ["html_cut_before_line_above_dashes", "a\n<SPAN>\n---\n\n<b>\ntext\n---\n\n<!DOCTYPE x>\n<SPAN>\n---\n\n<b>\n<i>\ntext\n---\nafter"],
  ["html_cut_before_line_above_dashes_in_quote", "> a\n> <SPAN>\n> ---\n\n> <b>\n> text\n> ---"],
  ["html_cut_not_in_item", "- a\n  <b>\n  ---"],
  ["tilde_fence_keeps_the_indent_of_its_lines", "  ~~~\n  <br>\n    x\n\n x\n  ~~~\n\ntext\n\n   ~~~js\n   a\n  b\n   ~~~"],
  ["backtick_fence_takes_the_indent_off_its_lines", "  ```\n  <br>\n    x\n\n x\n  ```\n\ntext"],
  ["html_definition_then_dashes", "[r]: http://x.test/\n---\n\n[a]: http://x.test/a\n[b]: http://x.test/b\n---\n\n- [r]: http://x.test/\n  ---"],
  ["html_lone_dash_after_tag_line", "<div>\n- \n\n<span>\n-\n\ntext\n- "],
  ["html_lone_dash_after_tag_line_in_list_is_item", "- <i>\n- \n- <b>"],
  ["html_delimiter_row_then_equals", "|---|\n===\n\n| - |\n==="],
  ["html_table_delimiter_row_keeps_table", "| a |\n|---|\n| b |\n---"],
  ["html_script_with_blank_line", "<script>\na\n\nb\n</script>\n\nafter **x**"],
  ["html_style_block", "<style>\np { color: red }\n</style>\n\ntext"],
  ["html_pre_block_with_blank", "<pre>\na\n\n**b**\n</pre>\n\ntext"],
  ["html_textarea_block", "<textarea>\n**x**\n</textarea>"],
  ["html_cdata_block", "<![CDATA[\n**x**\n]]>\n\nafter"],
  ["html_comment_with_blank", "<!-- a\n\n**b**\n-->\n\nafter"],
  ["html_comment_closed_same_line", "<!-- a --> **b**\n\nafter"],
  ["html_unclosed_comment", "<!-- never closed\n\n**bold**"],
  ["html_type7_alone", "<custom-tag>\ntext\n</custom-tag>"],
  ["html_type7_with_text_after", "<custom-tag> text"],
  ["html_closing_tag_alone", "</div>\ntext"],
  ["html_block_run", "<div>\n<div>\n<div>\ntext\n</div>\n</div>\n</div>"],
  ["html_run_of_tags", "<p>\n<b>\n<i>\ntext"],
  ["html_markdown_after_tag_line", "<div>\n\n# Heading\n\n- a\n- b\n\n</div>"],
  ["html_img_line", '<img src="a.png" width="10">\ntext'],
  ["html_center_readme", '<div align="center">\n<img src="logo.png" alt="logo">\n\n# Title\n\n</div>'],
  ["html_tag_then_list", "<ul>\n- a\n- b\n</ul>"],
  ["html_tag_with_trailing_space", "<div> \n**x**"],
  ["html_uppercase_tag", "<DIV>x</DIV>\n**y**"],
  ["html_tag_name_prefix_of_block", "<divx>y</divx>\ntext\n<pretty>\nmore"],
  ["html_tag_with_tab", "<div\tclass=a>x</div>"],
  ["html_self_closing_block", "<hr/>\ntext\n<br/>\nmore"],
  ["html_multiline_tag", '<div\nclass="a"\n>x</div>'],
  ["html_attr_gt", '<a title=">">x</a>'],
  ["html_after_blank_in_quote", "> a\n>\n> <div>x</div>"],
  ["html_in_loose_item", "- a\n\n  <div>x</div>\n\n- b"],
  ["html_entity_in_tag", '<a title="&amp;">x</a>'],
  ["html_br_variants", "a<br>b<br/>c<br />d<BR>e<br  />f<br\n/>g"],
  ["html_br_after_text_line", "line one<br>\nline two"],
  ["html_br_alone_line", "<br>\ntext\n\n<br/>"],
  ["html_tag_line_after_cr", "a\r<div>**b**\rc"],
  ["html_tag_line_after_crlf", "a\r\n<div>**b**\r\nc"],
  ["html_tag_line_after_blank_crlf", "a\r\n\r\n<div>**b**</div>\r\n- c\r\n"],
  ["html_in_quote_crlf", "> a\r\n> <div>**b**</div>\r\n"],
  ["html_comment_crlf", "text\r\n<!-- c -->\r\nmore **d**"],
  ["html_setext_after_tag_crlf", "<br>\r\n---\r\ntext\r<br>\r===\rmore"],
  ["html_br_in_emphasis", "**a<br>b** and *c<br>d*"],
  ["html_br_in_code_span", "`a<br>b`"],
  ["html_nested_angle", "<<b>>x</b>"],
  ["html_lt_forms", "a <1 b <- c < d <3 e <=> f <> g"],
];

const IMAGE_AND_LINK_FORMS = [
  ["alt_emphasis", "![a *b* c](x.png)"],
  ["alt_escape", "![a \\* b](x.png)"],
  ["alt_code", "![a `c` b](x.png)"],
  ["alt_entity", "![&amp; &lt;](x.png)"],
  ["alt_brackets", "![a [b] c](x.png)"],
  ["alt_tag", "![<b>x</b>](x.png)"],
  ["alt_quote", '![say "hi"](x.png)'],
  ["alt_apostrophe", "![it's](x.png)"],
  ["alt_empty", "![](x.png)"],
  ["alt_space", "![ ](x.png)"],
  ["alt_link_inside", "![a [b](u) c](x.png)"],
  ["alt_image_inside", "![a ![b](y.png) c](x.png)"],
  ["alt_strike", "![a ~~b~~ c](x.png)"],
  ["alt_dropped_image_text", "before ![a *b* c](javascript:alert(1)) after"],
  ["alt_dropped_image_empty", "before ![](javascript:alert(1)) after"],
  ["alt_dropped_image_tag", "![<img src=x onerror=alert(1)>](javascript:alert(1))"],
  ["alt_title", '![a](x.png "t\'q \\"z\\"")'],
  ["image_in_link", "[![a](x.png)](https://e.test/)"],
  ["image_in_text_link", "[![a](x.png)](src/app.py)"],
  ["image_in_hash_link", "[![a](x.png)](#top)"],
  ["image_in_mailto_link", "[![a](x.png)](mailto:a@b.c)"],
  ["image_dropped_in_link", "[![a](javascript:alert(1))](https://e.test/)"],
  ["image_reference", "![a][r]\n\n[r]: x.png 'title'"],
  ["image_reference_collapsed", "![r][]\n\n[r]: /api/x.png"],
  ["image_reference_unknown", "![a][nope]"],
  ["image_src_space", "![a](x y.png)"],
  ["image_src_angle", "![a](<x y.png>)"],
  ["image_src_unicode", "![a](é.png)"],
  ["image_src_percent", "![a](a%20b%zz.png)"],
  ["image_src_quote", '![a](x".png)'],
  ["image_src_entity", "![a](a&amp;b.png)"],
  ["image_src_data_png", "![a](data:image/png;base64,AAAA)"],
  ["image_src_data_html", "![a](data:text/html;base64,AAAA)"],
  ["image_src_double_slash", "![a](//evil.test/x.png)"],
  ["image_src_backslash", "![a](\\\\evil.test\\x.png)"],
  ["image_src_scheme_case", "![a](HtTpS://E.TEST/x.png)"],
  ["image_src_file", "![a](file:///etc/passwd)"],
  ["image_src_blob", "![a](blob:https://e.test/x)"],
  ["image_src_http_nohost", "![a](http://)"],
  ["image_src_relative", "![a](../up/x.png?v=1#f)"],
  ["image_src_entity_tab", "![a](jav&#x09;ascript:alert(1))"],
  ["link_entity_amp", "[a](http://x.test/?a=1&amp;b=2)"],
  ["link_raw_amp", "[a](http://x.test/?a=1&b=2&copy=3)"],
  ["link_angle_space", "[a](<http://x.test/a b>)"],
  ["link_space_breaks", "[a](http://x.test/a b)"],
  ["link_unicode", "[a](http://x.test/é中文)"],
  ["link_percent", "[a](http://x.test/100%)"],
  ["link_percent_encoded", "[a](http://x.test/a%20b%E4%B8%AD)"],
  ["link_brackets_in_url", "[a](http://x.test/[x])"],
  ["link_parens_in_url", "[a](http://x.test/a_(b)_c)"],
  ["link_quote_in_url", '[a](http://x.test/"q")'],
  ["link_backslash_in_url", "[a](http://x.test/a\\b)"],
  ["link_escaped_paren", "[a](http://x.test/a\\)b)"],
  ["link_title_quotes", "[a](http://x.test/ \"t 'q' \\\"z\\\" &amp; <b>\")"],
  ["link_title_paren", "[a](http://x.test/ (t))"],
  ["link_title_single", "[a](http://x.test/ 't')"],
  ["link_reference_title", "[a][r]\n\n[r]: http://x.test/ \"T &amp; U\""],
  ["link_reference_case", "[A][R]\n\n[r]: http://x.test/"],
  ["link_reference_unknown", "[a][nope] and [b]"],
  ["link_reference_multiline_def", "[a][r]\n\n[r]:\n  http://x.test/\n  \"title\""],
  ["link_nested_brackets", "[a [b] c](http://x.test/)"],
  ["link_in_link", "[a [b](http://y.test/) c](http://x.test/)"],
  ["link_emphasis_inside", "[**a** _b_ `c`](http://x.test/)"],
  ["link_autolink_trailing", "http://x.test/a. http://x.test/b, (http://x.test/c) http://x.test/d! http://x.test/e?"],
  ["link_autolink_underscore", "http://x.test/a_b_ and https://x.test/*a*"],
  ["link_autolink_tilde", "http://x.test/~user ~~http://x.test/a~~"],
  ["link_autolink_in_emphasis", "**http://x.test/a** _www.x.test_"],
  ["link_autolink_in_code", "`http://x.test/a`"],
  ["link_autolink_angle_javascript", "<javascript:alert(1)>"],
  ["link_autolink_angle_data", "<data:text/html,x>"],
  ["link_autolink_angle_mailto", "<mailto:a@b.c> <a@b.c> <a+b@c.d>"],
  ["link_autolink_angle_ftp", "<ftp://x.test/a> <ssh://x.test> <tel:+1234>"],
  ["link_autolink_email_bare", "a@b.c and a.b+c@d-e.fg and @user and a@b"],
  ["link_autolink_www_bare", "www.x.test www.x www.x.test/a?b=c#d (www.x.test)"],
  ["link_autolink_ftp_bare", "ftp://x.test/a and mailto:a@b.c"],
  ["link_javascript_entity", "[x](java&#115;cript:alert(1))"],
  ["link_javascript_hex_entity", "[x](&#x6A;avascript:alert(1))"],
  ["link_javascript_tab_entity", "[x](java&Tab;script:alert(1))"],
  ["link_javascript_newline_entity", "[x](java&NewLine;script:alert(1))"],
  ["link_javascript_leading_entity_space", "[x](&#32;javascript:alert(1))"],
  ["link_javascript_fullwidth_colon", "[x](javascript\uFF1Aalert(1))"],
  ["link_javascript_upper", "[x](JAVASCRIPT:alert(1))"],
  ["link_javascript_reference", "[x][r]\n\n[r]: javascript:alert(1)"],
  ["link_javascript_angle", "[x](<javascript:alert(1)>)"],
  ["link_javascript_escaped", "[x](javascript\\:alert(1))"],
  ["link_data_html", "[x](data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==)"],
  ["link_vbscript", "[x](vbscript:msgbox(1))"],
  ["link_file", "[x](file:///etc/passwd)"],
  ["link_empty", "[x]() [y](<>) [z]( )"],
  ["link_hash_only", "[x](#) [y](#a-b) [z](#%20)"],
  ["link_query_only", "[x](?q=1) [y](.) [z](..)"],
  ["link_relative_variants", "[a](src/app.py) [b](./a) [c](../b) [d](/abs) [e](~/x)"],
  ["link_protocol_relative", "[a](//x.test/a) [b](///x.test) [c](//)"],
  ["link_backslash_start", "[a](\\\\x.test\\a) [b](\\x.test/a)"],
  ["link_mailto_tel", "[a](mailto:a@b.c) [b](MAILTO:A@B.C) [c](tel:+123) [d](TEL:+123) [e](sms:+123)"],
  ["link_http_case", "[a](HTTP://X.TEST) [b](Https://x.test) [c](hTTp://x.test)"],
  ["link_scheme_like", "[a](a1+b-c.d:x) [b](1a:x) [c](a_b:x) [d](-a:x) [e](:x)"],
  ["link_control_char", "[a](http://x.test/\u0001) [b](\u0001http://x.test/)"],
  ["link_nbsp_before", "[a](\u00a0http://x.test/)"],
  ["link_long_url", `[a](http://x.test/${"a".repeat(3000)})`],
];

const CODE_FORMS = [
  ["code_lang_cpp", "```c++\nint x;\n```"],
  ["code_lang_csharp", "```c#\nint x;\n```"],
  ["code_lang_objc", "```objective-c\nint x;\n```"],
  ["code_lang_attrs", "```js {1,3} title=x\nlet a;\n```"],
  ["code_lang_language_prefix", "```language-foo\nx\n```"],
  ["code_lang_plus_first", "```+x\nx\n```"],
  ["code_lang_underscore_digit", "```py_3\nx\n```"],
  ["code_lang_upper", "```Python\nx\n```"],
  ["code_lang_text", "```text\nx\n```"],
  ["code_lang_text_upper", "```TEXT\nx\n```"],
  ["code_lang_entity", "```a&amp;b\nx\n```"],
  ["code_lang_escape", "```a\\_b\nx\n```"],
  ["code_lang_tab", "```\tjs\nx\n```"],
  ["code_lang_spaces", "```   js   \nx\n```"],
  ["code_lang_unicode", "```中文\nx\n```"],
  ["code_lang_quote", '```a"b\nx\n```'],
  ["code_lang_tilde_with_backtick", "~~~a`b\nx\n~~~"],
  ["code_lang_backtick_with_backtick", "```a`b\nx\n```"],
  ["code_empty_fence", "```\n```"],
  ["code_blank_only", "```\n\n\n```"],
  ["code_one_blank", "```\n\n```"],
  ["code_trailing_blank_1", "```\na\n```"],
  ["code_trailing_blank_2", "```\na\n\n```"],
  ["code_trailing_blank_3", "```\na\n\n\n```"],
  ["code_trailing_blank_4", "```\na\n\n\n\n```"],
  ["code_leading_blank", "```\n\na\n```"],
  ["code_indented_fence_content", "  ```\n  a\n    b\n c\n  ```"],
  ["code_four_backticks", "````\n```\ninner\n```\n````"],
  ["code_tilde_in_backtick", "```\n~~~\n```"],
  ["code_unclosed", "```\na\nb"],
  ["code_unclosed_blank_end", "```\na\n\n"],
  ["code_closing_shorter", "````\na\n```\nb"],
  ["code_closing_longer", "```\na\n`````\nb"],
  ["code_closing_with_trailing_space", "```\na\n```   \nb"],
  ["code_closing_with_text", "```\na\n``` b\nc\n```"],
  ["code_in_list", "- a\n  ```\n  code\n  ```\n- b"],
  ["code_in_list_tight_two_blocks", "- a\n  ```\n  x\n  ```\n  b"],
  ["code_in_quote", "> ```\n> code\n> ```"],
  ["code_in_quote_unclosed", "> ```\n> code\nlazy"],
  ["code_indented_with_blanks", "    a\n\n    b\n\n\n    c"],
  ["code_indented_tab", "\ta\n\t\tb"],
  ["code_indented_trailing_blanks", "    a\n\n\nafter"],
  ["code_indented_after_paragraph", "para\n    not code"],
  ["code_indented_in_list", "- a\n\n      code"],
  ["code_with_tabs_and_html", "```html\n<a href=\"x\">\t&amp;</a>\n```"],
  ["code_with_crlf", "```js\r\nlet a;\r\nlet b;\r\n```\r\n"],
  ["code_with_nbsp", "```\na\u00a0b\u3000c\n```"],
  ["code_two_adjacent", "```a\nx\n```\n```b\ny\n```"],
  ["code_inline_variants", "`a` ``b`c`` ` d ` `` e `` `\\`` `a\nb`"],
  ["code_inline_spaces", "`  a  ` `   ` `a  b`"],
  ["code_inline_unclosed", "`a and ``b` and ```c"],
  ["code_inline_html", "`<b>x</b>` `&amp;` `\\*`"],
  ["code_inline_in_heading", "## a `b` c"],
  ["code_math_in_fence", "```\n$a$ \\(b\\)\n```"],
];

const BLOCK_FORMS = [
  ["list_start_zero", "0. a\n1. b"],
  ["list_start_three", "3. a\n4. b"],
  ["list_start_padded", "001. a\n002. b"],
  ["list_start_big", "123456789. a\n123456790. b"],
  ["list_start_too_big", "1234567890. a"],
  ["list_paren_after_dot", "1. a\n2) b"],
  ["list_bullets_switch", "- a\n* b\n+ c"],
  ["list_empty_items", "-\n- a\n-"],
  ["list_empty_item_blank", "- a\n-\n- b"],
  ["list_empty_ordered_item_at_end", "- 1."],
  ["definition_angle_space_at_end", "see [a]\n\n[a]: <x y>"],
  ["definition_angle_space_alone", "[b]: <x y>"],
  ["list_item_only_nested", "- - a\n  - b"],
  ["list_deep_nested", "- a\n  - b\n    - c\n      - d\n        - e"],
  ["list_after_paragraph_nonone", "text\n2. b"],
  ["list_after_paragraph_one", "text\n1. b"],
  ["list_after_paragraph_bullet", "text\n- b"],
  ["list_dash_no_space", "-a\n-b"],
  ["list_task_loose", "- [x] a\n\n- [ ] b"],
  ["list_task_with_code", "- [x] a\n  ```\n  c\n  ```"],
  ["list_task_ordered", "1. [x] a\n2. [ ] b"],
  ["list_task_capital", "- [X] a\n- [x]a\n- [ ]b\n- [] c\n- [  ] d\n- [-] e"],
  ["list_task_in_quote", "> - [x] a\n> - [ ] b"],
  ["list_task_text_after", "- [ ] **bold** `code`"],
  ["list_task_only", "- [x]\n- [ ]"],
  ["list_mixed_loose", "- a\n- b\n\n- c"],
  ["list_loose_nested_tight", "- a\n\n  - b\n  - c\n\n- d"],
  ["list_tight_nested_loose", "- a\n  - b\n\n  - c\n- d"],
  ["list_with_quote", "- a\n  > q\n- b"],
  ["list_with_heading", "- # h\n  text"],
  ["list_with_table", "- a\n\n  | x |\n  |---|\n  | y |\n"],
  ["list_with_hr", "- a\n\n  ---\n\n- b"],
  ["list_continuation_lazy", "- a\nb\n- c"],
  ["list_continuation_indent", "- a\n  b\n    c"],
  ["list_numbers_unordered_mix", "1. a\n- b\n2. c"],
  ["list_separate_by_comment", "- a\n\n<!-- -->\n\n- b"],
  ["list_trailing_spaces_break", "- a  \n  b"],
  ["list_star_emphasis_conflict", "* a *b* c\n* **d**"],
  ["quote_nested", "> a\n>> b\n> > > c"],
  ["quote_lazy", "> a\nb\n> c"],
  ["quote_empty", ">\n> a\n>"],
  ["quote_with_list", "> - a\n> - b\n>\n> text"],
  ["quote_with_code_indent", ">     code\n> text"],
  ["quote_no_space", ">a\n>b"],
  ["quote_then_paragraph", "> a\n\nb"],
  ["quote_with_heading", "> # h\n> text"],
  ["quote_with_hr", "> a\n> ---\n> b"],
  ["quote_with_table", "> | a |\n> |---|\n> | b |"],
  ["quote_breaks", "> a\n> b\n> c"],
  ["heading_levels", "# a\n## b\n### c\n#### d\n##### e\n###### f\n####### g"],
  ["heading_closing_hashes", "# a #\n## b ##   \n### c \\###\n#### d#"],
  ["heading_empty", "#\n##\n# \n#  #"],
  ["heading_no_space", "#a\n##b"],
  ["heading_indent", "   # a\n    # b"],
  ["heading_inline", "# a **b** `c` [d](http://x.test) ~~e~~"],
  ["heading_after_paragraph", "text\n# h\ntext"],
  ["setext_h1", "a\n==="],
  ["setext_h2", "a\n---"],
  ["setext_multiline", "a\nb\n---"],
  ["setext_short", "a\n-"],
  ["setext_indented", "a\n   ---\n b\n    ==="],
  ["setext_after_quote", "> a\n---"],
  ["setext_in_list", "- a\n  ---"],
  ["hr_variants", "---\n***\n___\n- - -\n* * *\n_ _ _\n----------"],
  ["hr_after_paragraph", "a\n***\nb"],
  ["hr_too_short", "--\n**\n__"],
  ["hr_mixed", "-*-\n- * -"],
  ["hr_indent", "   ---\n    ---"],
  ["paragraph_breaks_trailing_spaces", "a  \nb   \nc \nd"],
  ["paragraph_breaks_backslash", "a\\\nb\\\\\nc\\"],
  ["paragraph_trailing_spaces_end", "a  \n\nb  "],
  ["paragraph_leading_spaces", "   a\n  b\n c"],
  ["paragraph_tabs", "a\tb\n\tc"],
  ["paragraph_many_blank_lines", "a\n\n\n\n\nb"],
  ["paragraph_cr_only", "a\rb\r\rc"],
  ["paragraph_crlf_mixed", "a\r\nb\nc\r\n\r\nd"],
  ["paragraph_line_separators", "a\u2028b\u2029c\u0085d\u000be\u000cf"],
  ["paragraph_bom", "\uFEFF# a\n\nb"],
  ["paragraph_nul", "a\u0000b"],
  ["paragraph_control_chars", "a\u0001b\u001fc\u007fd"],
  ["paragraph_nbsp_spaces", "a\u00a0\u00a0b\u3000\u3000c"],
  ["paragraph_leading_blank_lines", "\n\n\na"],
  ["paragraph_only_newlines", "\n\n\n"],
  ["paragraph_single_char", "a"],
  ["paragraph_unicode", "é e\u0301 中文 \u05d0\u05d1 \u0627\u0644 😀 👨\u200d👩\u200d👧"],
];

const TABLE_FORMS = [
  ["table_align_all", "| a | b | c | d |\n|:--|:-:|--:|---|\n| 1 | 2 | 3 | 4 |"],
  ["table_no_edge_pipes", "a | b\n--|--\n1 | 2"],
  ["table_escaped_pipe", "| a |\n|---|\n| x \\| y |"],
  ["table_pipe_in_code", "| a |\n|---|\n| `x | y` |"],
  ["table_pipe_in_code_escaped", "| a |\n|---|\n| `x \\| y` |"],
  ["table_header_only", "| a | b |\n|---|---|"],
  ["table_interrupts_paragraph", "text\n| a |\n|---|\n| b |"],
  ["table_then_text", "| a |\n|---|\n| b |\ntext after"],
  ["table_then_blank_text", "| a |\n|---|\n| b |\n\ntext after"],
  ["table_in_quote", "> | a |\n> |---|\n> | b |"],
  ["table_in_list", "- | a |\n  |---|\n  | b |"],
  ["table_cell_html", "| a |\n|---|\n| <b>x</b> <br> y |"],
  ["table_cell_link", "| a |\n|---|\n| [l](http://x.test) ![i](x.png) |"],
  ["table_cell_empty", "| a | b |\n|---|---|\n|  |  |\n| 1 |  |"],
  ["table_cell_spaces", "|a|b|\n|-|-|\n|  x  |y|"],
  ["table_delimiter_mismatch", "| a | b |\n|---|\n| 1 | 2 |"],
  ["table_delimiter_extra", "| a |\n|---|---|\n| 1 | 2 |"],
  ["table_delimiter_spaces", "| a | b |\n| --- | :---: |\n| 1 | 2 |"],
  ["table_delimiter_short_dash", "| a |\n|-|\n| 1 |"],
  ["table_delimiter_no_dash", "| a |\n|:|\n| 1 |"],
  ["table_multiple_rows", "| a |\n|---|\n| 1 |\n| 2 |\n| 3 |"],
  ["table_blank_row_ends", "| a |\n|---|\n| 1 |\n\n| 2 |"],
  ["table_header_emphasis", "| **a** | _b_ |\n|---|---|\n| ~~c~~ | `d` |"],
  ["table_strike_literal", "| a |\n|---|\n| ~~ x ~~ |"],
  ["table_math", "| a |\n|---|\n| $x|y$ | \\(z\\) |"],
  ["table_two", "| a |\n|---|\n| 1 |\n\n| b |\n|---|\n| 2 |"],
  ["table_long_row", `| a |\n|---|\n| ${"x ".repeat(500)} |`],
  ["table_nbsp_cell", "| a |\n|---|\n| \u00a0 |"],
  ["table_trailing_spaces", "| a |   \n|---|  \n| b |   "],
  ["table_no_leading_space_delim", "a|b\n-|-\nc|d"],
  ["table_delim_only_in_paragraph", "|---|---|"],
];

const INLINE_FORMS = [
  ["emph_basic", "*a* _b_ **c** __d__ ***e*** ___f___"],
  ["emph_intraword_star", "foo*bar*baz a*b* *c*d"],
  ["emph_intraword_underscore", "foo_bar_baz _a_b a_b_"],
  ["emph_flanking_space", "* a * ** b ** _ c _"],
  ["emph_punctuation", "*(a)* **\"b\"** _[c]_ *a*. **b**, _c_!"],
  ["emph_nested_mixed", "*a **b** c* **a *b* c** *a _b_ c*"],
  ["emph_rule_of_three", "*a**b*c** **a*b**c*"],
  ["emph_unmatched", "*a **b c* d** *"],
  ["emph_many_stars", "***a** b* ****a**** *****a*****"],
  ["emph_across_lines", "*a\nb* **c\nd**"],
  ["emph_across_paragraphs", "*a\n\nb*"],
  ["emph_in_link_text", "[*a* **b**](http://x.test)"],
  ["emph_in_code", "`*a*` `**b**`"],
  ["emph_escaped", "\\*a\\* \\_b\\_"],
  ["emph_unicode_punct", "*“a”* **「b」** _«c»_"],
  ["emph_cjk_mixed", "**中文**English *日本語*text 한국어**bold**"],
  ["emph_underscore_cjk", "_中文_ 中文_中文_中文"],
  ["emph_star_after_cjk_punct", "**你好，**世界 **你好。**世界 **（括号）**文字"],
  ["emph_star_before_cjk_punct", "世界**，你好** 世界**（你好）**"],
  ["emph_emoji", "**😀**text text**😀** *🎉*"],
  ["strike_double", "~~a~~ ~~b c~~ ~~ d ~~"],
  ["strike_single", "~a~ ~b c~ ~ d ~"],
  ["strike_triple", "~~~a~~~ ~~~~b~~~~"],
  ["strike_adjacent", "~~a~~~~b~~"],
  ["strike_inner_tilde", "~~a~b~~ ~~a~~b~~"],
  ["strike_across_lines", "~~a\nb~~"],
  ["strike_in_link", "[~~a~~](http://x.test) [~~ b ~~](http://x.test)"],
  ["strike_literal_in_link_text", "[a ~~ b ~~ c](http://x.test)"],
  ["strike_in_heading", "# a ~~b~~ c ~~ d ~~ e"],
  ["strike_with_emphasis", "**~~a~~** ~~**b**~~ ~~_c_~~ *~~d~~*"],
  ["strike_literal_with_emphasis", "**~~ a ~~** ~~ **b** ~~"],
  ["strike_unmatched", "~~a ~~b ~~c"],
  ["strike_in_code", "`~~a~~` ~~`b`~~"],
  ["strike_literal_around_code", "~~ `a` ~~"],
  ["strike_literal_around_math", "~~ $a$ ~~ and ~~ \\(b\\) ~~"],
  ["strike_literal_slot_inside", "~~a $x$ b~~ ~~ $y$ ~~"],
  ["strike_literal_after_br", "~~ a<br>b ~~"],
  ["strike_literal_in_cell", "| a |\n|---|\n| ~~ x ~~ y ~~ z ~~ |"],
  ["strike_literal_newline_regex", "~~ a ~~ ~~ b\n~~ c ~~"],
  ["strike_tildes_only", "~~ ~~ ~~~~ ~~~ ~"],
  ["strike_after_text_escape", "a\\~~b~~ ~~c\\~~"],
  ["strike_unicode", "~~中文~~ ~~ 中文 ~~ ~~😀~~"],
  ["entity_numeric", "&#35; &#x23; &#0; &#x110000; &#128512; &#xD800; &#65;&#66;"],
  ["entity_named", "&amp; &lt; &gt; &quot; &apos; &nbsp;| &copy; &AMP; &Amp; &hearts; &ThickSpace;"],
  ["entity_no_semicolon", "&amp &lt &copy &notit; &notanentity; &ampfoo; &copyright;"],
  ["entity_invalid", "&; &#; &#x; &foo; &#123456789; &#xZZ;"],
  ["entity_in_code", "`&amp;` &amp; ```\n&amp;\n```"],
  ["entity_decoded_markup", "&lt;script&gt;alert(1)&lt;/script&gt; &#60;b&#62;x&#60;/b&#62;"],
  ["entity_star", "&#42;a&#42; &ast;b&ast;"],
  ["escape_all", "\\! \\\" \\# \\$ \\% \\& \\' \\( \\) \\* \\+ \\, \\- \\. \\/ \\: \\; \\< \\= \\> \\? \\@ \\[ \\\\ \\] \\^ \\_ \\` \\{ \\| \\} \\~"],
  ["escape_non_punct", "\\a \\1 \\ \\中 \\😀"],
  ["escape_html", "\\<b\\>x\\</b\\> \\<div\\>"],
  ["lt_gt_amp", "a < b > c & d && e <> f"],
  ["quote_chars", "\"double\" 'single' `tick` “curly” ‘curly’"],
  ["hard_wrapped_prose", "This is a long line that\nwraps at about forty characters\nso that every line is short."],
  ["inline_html_comment_in_text", "a <!-- c --> b <!--c--> d <!-- --> e <!---> f <!--> g"],
  ["inline_html_pi_cdata", "a <?php x ?> b <![CDATA[ y ]]> c <!DOCTYPE d> e"],
  ["inline_html_attrs", "a <b class=\"x\" id='y' z=w q> b </b > c <i/> d <br/ > e"],
  ["inline_html_unclosed", "a <b b <c d> e <f g=\"h"],
  ["inline_html_in_emphasis", "*a <b>c* d</b> **<i>x</i>**"],
  ["inline_html_in_link_text", "[a <b>b</b> c](http://x.test) [<img src=x>](http://x.test)"],
  ["inline_html_in_heading", "# a <b>b</b> c"],
  ["inline_html_in_list", "- a <b>b</b>\n- <i>c</i>"],
  ["inline_html_closing_only", "a </b> c </ b> d </b x> e"],
  ["inline_script", "a <script>alert(1)</script> b <style>x</style> c <iframe src=x></iframe>"],
  ["inline_tag_with_slot", "a <b title=$x$>c</b> d $y$"],
  ["inline_tag_newline", "a <b\ntitle=x>c</b>"],
  ["inline_tag_gt_in_attr", 'a <b title="x>y">c</b>'],
  ["math_slot_literal", "%%AIIA_MATH_SLOT_0%% and $a$ and %%AIIA_MATH_SLOT_1%% and %%AIIA_MATH_SLOT_9%%"],
  ["math_slot_in_link", "[a $b$](http://x.test/$c$) [d](http://x.test/ \"t $e$\")"],
  ["math_slot_in_reference_destination", "[a][r]\n\n[r]: http://x.test/$b$ \"t\""],
  ["math_slot_in_reference_title", "[a][r]\n\n[r]: http://x.test/ \"$b$\""],
  ["math_in_heading_setext", "$a$\n===\n$b$\n---"],
  ["math_in_quote_nested", "> > $$\n> > a\n> > $$"],
  ["math_around_emphasis_chars", "*$a$* **$b$** _$c$_ __$d$__ ~~$e$~~"],
  ["math_display_in_paragraph", "text $$\nx\n$$ more text"],
  ["math_display_in_list", "- a\n\n  $$\n  x\n  $$\n\n- b"],
  ["math_with_html_chars", "$a<b>c$ $a&b$ $$x<y$$ $\"q\"$ $'s'$"],
  ["math_with_newline_in_cell", "| a |\n|---|\n| $x$ |\n\n$$\n| y |\n$$"],
  ["math_astral", "$😀$ and \\(中文\\) and $$\u{20bb7}$$"],
  ["math_whitespace_edge", "$\u00a0a$ and $a\u00a0$ and $\u3000a\u3000$ and $\ufeffa$"],
  ["math_unicode_trim", "$$\u0085$$ $$\u00a0$$ $$\ufeff$$ $$\u2028$$ $$\u200b$$"],
  ["math_in_image_alt_title", "![$a$](x.png \"$b$\")"],
  ["math_environment_bare", "\\begin{align}\na &= b\n\\end{align}\nand \\begin{gather*}x\\end{gather*}"],
  ["math_environment_unknown_and_too_long", "\\begin{aligned}x\\end{aligned} \\begin{averyveryverylongenvironmentname}x\\end{averyveryverylongenvironmentname}"],
  ["math_dollar_backtick_mix", "$a`b$c`d$ `$e` $f$"],
  ["math_image_destination_dollars", "![a](x.png) $b$ ![c $d$](y.png) $e$"],
  ["math_bare_url_dollar", "https://x.test/$a$ www.x.test/$b$ $c$"],
  ["math_long_inline", `$${"a".repeat(2001)}$ $${"b".repeat(1990)}$`],
  ["math_long_display", `$$${"a".repeat(30001)}$$ x`],
];

const HOSTILE_FORMS = [
  ["hostile_meta_refresh", '<meta http-equiv="refresh" content="0;url=http://evil.test/"> approve?'],
  ["hostile_script", "<script>alert(1)</script>"],
  ["hostile_script_multiline", "<script>\nalert(1)\n</script>\n\n**x**"],
  ["hostile_img_onerror", "<img src=x onerror=alert(1)>"],
  ["hostile_img_in_code_open", "t <code><img src=x onerror=alert(1) more"],
  ["hostile_pre_open", "a <pre> b <img src=x onerror=alert(1) c"],
  ["hostile_kbd_open", "x <kbd><svg onload=alert(1) rest"],
  ["hostile_iframe", "<iframe src=//evil.test></iframe>"],
  ["hostile_svg", "<svg onload=alert(1)>"],
  ["hostile_anchor", '<a href="javascript:alert(1)">x</a>'],
  ["hostile_style", "<style>body{display:none}</style>"],
  ["hostile_link_title_attr", '[x](http://e.test/ "a\\" onmouseover=\\"alert(1)")'],
  ["hostile_link_text_tag", "[<img src=x onerror=alert(1)>](http://e.test/)"],
  ["hostile_image_alt_attr", '![" onerror="alert(1)](http://e.test/p.png)'],
  ["hostile_image_title_attr", '![a](http://e.test/p.png "\\" onerror=\\"alert(1)")'],
  ["hostile_image_src_attr", '![a](http://e.test/p.png" onerror="alert(1))'],
  ["hostile_href_quote", '[x](http://e.test/" onmouseover="alert(1))'],
  ["hostile_href_angle", "[x](<http://e.test/\" onmouseover=\"alert(1)>)"],
  ["hostile_lang_attr", '```js" onclick="alert(1)\nx\n```'],
  ["hostile_lang_tag", "```<script>alert(1)</script>\nx\n```"],
  ["hostile_lang_entity", "```&quot; onclick=&quot;alert(1)\nx\n```"],
  ["hostile_table_align", "| a |\n|:-\" onclick=\"x|\n| b |"],
  ["hostile_heading_tag", "# <script>alert(1)</script>"],
  ["hostile_entity_script", "&lt;script&gt;alert(1)&lt;/script&gt;"],
  ["hostile_entity_numeric_lt", "&#60;img src=x onerror=alert(1)&#62;"],
  ["hostile_comment_break_out", "<!-- --><script>alert(1)</script><!-- -->"],
  ["hostile_cdata", "<![CDATA[<script>alert(1)</script>]]>"],
  ["hostile_pi", "<?xml version=\"1.0\"?><script>alert(1)</script>"],
  ["hostile_nested_tags", "<<script>script>alert(1)<</script>/script>"],
  ["hostile_closing_tag_attr", "</a onclick=alert(1)>"],
  ["hostile_autolink_javascript", "<javascript:alert(1)> <JAVASCRIPT:alert(1)>"],
  ["hostile_autolink_vbscript", "<vbscript:msgbox(1)>"],
  ["hostile_unicode_tag_start", "<\u0131mg src=x onerror=alert(1)>"],
  ["hostile_null_in_tag", "<img\u0000src=x onerror=alert(1)>"],
  ["hostile_math_attr_destination", '[x](http://e.test/$" onmouseover=alert(1) x="$)'],
  ["hostile_math_attr_title", '[x](http://e.test/ "t $a\\" onmouseover=\\"alert(1)$ b")'],
  ["hostile_math_in_tag", '<a title="$x$">y</a>'],
  ["hostile_slot_in_href", "[a][r]\n\n[r]: javascript:$x$"],
  ["hostile_data_image_svg", "![a](data:image/svg+xml;base64,PHN2ZyBvbmxvYWQ9YWxlcnQoMSk+)"],
  ["hostile_data_image_upper", "![a](DATA:IMAGE/PNG;base64,AAAA)"],
  ["hostile_javascript_image", "![a](javascript:alert(1))"],
  ["hostile_javascript_image_ref", "![a][r]\n\n[r]: javascript:alert(1)"],
  ["hostile_javascript_in_text_link_image", "[![a](javascript:alert(1))](javascript:alert(2))"],
  ["hostile_long_alt", `![${"a".repeat(5000)}](javascript:alert(1))`],
];

const SHAPES = [
  ["shape_deep_quotes", `${"> ".repeat(60)}deep`],
  ["shape_deep_lists", Array.from({ length: 40 }, (_, depth) => `${"  ".repeat(depth)}- item ${depth}`).join("\n")],
  ["shape_deep_ordered", Array.from({ length: 30 }, (_, depth) => `${"   ".repeat(depth)}1. item ${depth}`).join("\n")],
  ["shape_long_paragraph", `${"word ".repeat(1500)}end`],
  ["shape_many_paragraphs", Array.from({ length: 300 }, (_, k) => `para ${k} **b** _i_ \`c\``).join("\n\n")],
  ["shape_many_emphasis", "*a* ".repeat(500)],
  ["shape_many_links", Array.from({ length: 200 }, (_, k) => `[l${k}](http://x.test/${k})`).join(" ")],
  ["shape_many_code_blocks", Array.from({ length: 40 }, (_, k) => `\`\`\`js\nlet a${k};\n\`\`\``).join("\n\n")],
  ["shape_wide_table", `${"| a ".repeat(60)}|\n${"|---".repeat(60)}|\n${"| 1 ".repeat(60)}|`],
  ["shape_long_table", `| a | b |\n|---|---|\n${"| 1 | 2 |\n".repeat(300)}`],
  ["shape_long_code_line", `\`\`\`\n${"x".repeat(5000)}\n\`\`\``],
  ["shape_blank_lines_many", `a${"\n".repeat(500)}b`],
  ["shape_spaces_run", `a${" ".repeat(1500)}b`],
  ["shape_star_run", `a${"*".repeat(3000)}b`],
  ["shape_underscore_run", `a${"_".repeat(3000)}b`],
  ["shape_tilde_run", `a${"~".repeat(3000)}b`],
  ["shape_backtick_run", `a${"`".repeat(3000)}b`],
  ["shape_bracket_run", `${"[".repeat(500)}a${"]".repeat(500)}`],
  ["shape_paren_run", `[a](${"(".repeat(200)}x${")".repeat(200)})`],
  ["shape_blob", `data ${"AbC1+/=".repeat(400)} end`],
  ["shape_base64_image", `![a](data:image/png;base64,${"AAAA".repeat(2000)})`],
  ["shape_angle_run", "<".repeat(2000)],
  ["shape_pipe_run", "|".repeat(2000)],
  ["shape_hash_run", "#".repeat(2000)],
  ["shape_dash_run", "-".repeat(2000)],
  ["shape_gt_run", ">".repeat(2000)],
];

// A formula that is one character too long stays text. The limit counts from the opener to the
// closer, so each form has its own lengths. These are the two sides of every edge.
function mathLimits() {
  const cases = [];
  for (const length of [1998, 1999, 2000, 2001]) {
    cases.push([`math_limit_inline_${length}`, `x $${"a".repeat(length)}$ y`]);
  }
  for (const length of [29997, 29998, 29999, 30000]) {
    const body = "a".repeat(length);
    cases.push([`math_limit_dollars_${length}`, `x $$${body}$$ y`]);
    cases.push([`math_limit_paren_${length}`, `x \\(${body}\\) y`]);
    cases.push([`math_limit_bracket_${length}`, `x \\[${body}\\] y`]);
  }
  for (const length of [29983, 29984, 29985, 29986]) {
    cases.push([`math_limit_environment_${length}`, `x \\begin{equation}${"a".repeat(length)}\\end{equation} y`]);
  }
  return cases;
}

export const HAND_CASES = [
  ...HTML_LINES,
  ...IMAGE_AND_LINK_FORMS,
  ...CODE_FORMS,
  ...BLOCK_FORMS,
  ...TABLE_FORMS,
  ...INLINE_FORMS,
  ...HOSTILE_FORMS,
  ...SHAPES,
  ...mathLimits(),
].map(([name, text]) => ({ name: `hand:${name}`, text }));

// Pieces for the random generator: every kind of construct the page can show, and the ones that
// the old tests found dangerous.
const WORDS = ["alpha", "beta", "gamma", "x", "y", "中文", "日本語", "한국어", "é", "😀", "foo_bar", "a*b", "1.", "2)"];
const INLINE_PIECES = [
  "*em*", "**strong**", "_em_", "__strong__", "***both***", "~~del~~", "~~ lit ~~", "~one~", "`code`", "``a`b``",
  "[link](http://x.test/a)", "[l](#top)", "[m](mailto:a@b.c)", "[r](src/app.py)", "[j](javascript:alert(1))",
  "![img](http://x.test/i.png)", "![i](/api/x.png \"t\")", "![d](data:image/png;base64,AAAA)", "![j](javascript:alert(1))",
  "<http://x.test/a>", "<a@b.c>", "http://x.test/bare.", "www.x.test", "a@b.c",
  "<b>x</b>", "<br>", "<br/>", "<i>", "</i>", "<img src=x onerror=alert(1)>", "<!-- c -->", "<span class=a>",
  "&amp;", "&lt;b&gt;", "&copy;", "&#35;", "&notit;", "\\*", "\\_", "\\`", "\\<", "<", ">", "&", '"', "'",
  "$x^2$", "$a_b*c_d$", "\\(f(x)\\)", "\\[y\\]", "$5", "$", "%%AIIA_MATH_SLOT_0%%",
];
const FRAGMENTS = readInput("ui_render_harvest.json").r1058_fragments;
const LINE_PREFIXES = ["", "", "", "", "- ", "* ", "1. ", "2) ", "> ", "> > ", "  ", "   ", "    ", "\t", "- [ ] ", "- [x] ", "# ", "## ", "- > ", "> - "];
const CODE_LANGS = ["", "js", "python", "c++", "html", "text", "a b", "language-x", "中文"];

function pick(r, items) {
  return items[r.int(0, items.length - 1)];
}

function inlineRun(r) {
  const count = r.int(1, 8);
  let text = "";
  for (let k = 0; k < count; k += 1) {
    const piece = r.chance(0.55) ? pick(r, INLINE_PIECES) : r.chance(0.7) ? pick(r, WORDS) : pick(r, FRAGMENTS);
    text += k === 0 ? piece : `${r.chance(0.85) ? " " : ""}${piece}`;
  }
  return text;
}

function block(r) {
  const kind = r.int(0, 15);
  switch (kind) {
    case 0:
      return `${"#".repeat(r.int(1, 6))} ${inlineRun(r)}`;
    case 1: {
      const lang = pick(r, CODE_LANGS);
      const fence = r.chance(0.2) ? "~~~" : r.chance(0.1) ? "````" : "```";
      const lines = Array.from({ length: r.int(0, 4) }, () => (r.chance(0.2) ? "" : inlineRun(r)));
      return `${fence}${lang}\n${lines.join("\n")}\n${r.chance(0.9) ? fence : ""}`;
    }
    case 2:
      return Array.from({ length: r.int(1, 4) }, (_, k) => `${pick(r, ["- ", "* ", "+ ", `${k + 1}. `, "- [ ] ", "- [x] "])}${inlineRun(r)}`).join("\n");
    case 3:
      return Array.from({ length: r.int(1, 3) }, () => `${pick(r, ["> ", ">", "> > "])}${inlineRun(r)}`).join("\n");
    case 4: {
      const columns = r.int(1, 4);
      const row = () => `| ${Array.from({ length: columns }, () => (r.chance(0.2) ? "" : inlineRun(r))).join(" | ")} |`;
      const align = `|${Array.from({ length: columns }, () => pick(r, ["---", ":--", "--:", ":-:"])).join("|")}|`;
      return [row(), align, ...Array.from({ length: r.int(0, 3) }, row)].join("\n");
    }
    case 5:
      return pick(r, ["---", "***", "___", "- - -"]);
    case 6:
      return `<${pick(r, ["div", "details", "summary", "p", "span", "script", "pre", "style", "custom-tag", "!--", "?php", "![CDATA["])}${pick(r, ["", ">", " class=a>", " onclick=x>"])}${r.chance(0.5) ? `\n${inlineRun(r)}\n</div>` : ""}`;
    case 7:
      return `    ${inlineRun(r)}\n    ${inlineRun(r)}`;
    case 8:
      return `${inlineRun(r)}\n${pick(r, ["===", "---", ""])}`;
    case 9:
      return Array.from({ length: r.int(2, 5) }, () => `${pick(r, LINE_PREFIXES)}${r.chance(0.3) ? pick(r, FRAGMENTS) : inlineRun(r)}`).join("\n");
    case 10:
      return `[${pick(r, ["a", "b", "r"])}]: ${pick(r, ["http://x.test/", "javascript:alert(1)", "/rel", "<x y>"])}${r.chance(0.5) ? ` "${pick(r, ["t", "$m$", "a&amp;b"])}"` : ""}`;
    case 11:
      return `$$\n${pick(r, ["a", "\\frac{a}{b}", "x < y", "a & b"])}\n$$`;
    case 12:
      return `\\begin{${pick(r, ["align", "align*", "gather", "itemize"])}}\n${pick(r, ["a &= b", "x"])}\n\\end{${pick(r, ["align", "align*", "gather", "itemize"])}}`;
    default:
      return Array.from({ length: r.int(1, 3) }, () => inlineRun(r)).join(r.chance(0.5) ? "\n" : "  \n");
  }
}

// One random document: a few blocks, joined the way people join them, sometimes tightly.
export function fuzzMarkdown(seed, count) {
  const r = rng(seed);
  const cases = [];
  for (let k = 0; k < count; k += 1) {
    const blocks = Array.from({ length: r.int(1, 5) }, () => block(r));
    let text = "";
    blocks.forEach((one, index) => {
      if (index > 0) text += r.chance(0.7) ? "\n\n" : r.chance(0.5) ? "\n" : "\n\n\n";
      text += one;
    });
    if (r.chance(0.3)) text += "\n";
    if (r.chance(0.05)) text = text.replace(/\n/g, "\r\n");
    cases.push({ name: `fuzz:${seed}:${k}`, text });
  }
  return cases;
}

// Short documents of two to four lines. Each line is a container marker and a line of text, raw
// HTML or block syntax. The long random documents seldom put two such lines side by side, and the
// rules for raw HTML as text depend on the line above, on the container and on the case of a tag.
const MIX_MARKERS = ["", "", "", "", "> ", "> > ", "- ", "* ", "+ ", "1. ", "2) ", "  ", "   ", "    ", "\t", "- > ", "> - ", "- - "];
const MIX_LINES = [
  "text", "more **b**", "a_b", "`c`", "", "",
  "<div>", "<DIV>", "<Div class=a>", "<div/>", "</div>", "</DIV>", "<span>", "<SPAN>", "<br>", "<BR/>", "<p>", "<P>", "<hr>",
  "<h1>x</h1>", "<table>", "<ul>", "<li>x</li>", "<details>", "<summary>x</summary>", "<a href=x>t</a> **b**", "<b>x</b> *y*",
  "<i>", "<img src=x>", "<custom-tag>", "<custom-tag> text", "<script>", "<SCRIPT>", "<Pre>", "<pre>", "<style x>", "<STYLE>",
  "<textarea>", "<TEXTAREA>", "<!-- c -->", "<!--", "-->", "<?x y?>", "<!doctype x>", "<!DOCTYPE x>", "<![CDATA[x]]>", "<![cdata[x]]>",
  "# h", "## h", "---", "===", "***", "- - -", "```", "```js", "~~~", "| a |", "|---|", "| b |", "> q", "- i", "1. i",
  "[r]: http://x.test/", "    code", "\tcode",
];

export function lineMixtures(seed, count) {
  const r = rng(seed);
  const cases = [];
  for (let k = 0; k < count; k += 1) {
    const shared = r.chance(0.5) ? pick(r, MIX_MARKERS) : null;
    const lines = Array.from({ length: r.int(2, 4) }, () => `${shared ?? pick(r, MIX_MARKERS)}${pick(r, MIX_LINES)}`);
    let text = lines.join("\n");
    if (r.chance(0.1)) text += "\n";
    cases.push({ name: `lines:${seed}:${k}`, text });
  }
  return cases;
}
