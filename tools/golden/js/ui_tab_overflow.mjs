// Record `_updateTabsOverflowHint` of `multi_task.js`: the two flags that tell whether tabs wait
// beyond the left or the right edge of the bar. The page reads three numbers of the bar. The
// Rust function `aiia_ui_core::tab_overflow::overflow` must give the same two flags for them.
//
//     node tools/golden/js/ui_tab_overflow.mjs

import { rng, writeVectors } from "./_util.mjs";
import { Box, makePage } from "./_s3_env.mjs";

const r = rng(20261206);

function run(scrollLeft, clientWidth, scrollWidth) {
  const tabs = new Box("task-tabs", { scrollLeft, clientWidth, scrollWidth });
  const container = new Box("task-tabs-container");
  const { ctx } = makePage({ elements: { "task-tabs": tabs, "task-tabs-container": container } });
  ctx._updateTabsOverflowHint();
  return {
    left: container.dataset.overflowLeft === "true",
    right: container.dataset.overflowRight === "true",
  };
}

const LEFTS = [null, 0, 0.5, 1, 1.0001, 1.5, 2, 10, 100.25, 300];
const WIDTHS = [null, 0, 100, 300, 640.5];
const TOTALS = [null, 0, 99, 100, 101, 102, 299, 300, 301, 302, 640, 900, 941.5, 1200];

const cases = [];
for (const scrollLeft of LEFTS) {
  for (const clientWidth of WIDTHS) {
    for (const scrollWidth of TOTALS) {
      cases.push({ scroll_left: scrollLeft, client_width: clientWidth, scroll_width: scrollWidth });
    }
  }
}
for (let i = 0; i < 300; i += 1) {
  cases.push({
    scroll_left: r.int(0, 4000) / 4,
    client_width: r.int(0, 2000),
    scroll_width: r.int(0, 4000),
  });
}

for (const item of cases) {
  item.want = run(item.scroll_left, item.client_width, item.scroll_width);
}

writeVectors("ui_tab_overflow", { cases });
