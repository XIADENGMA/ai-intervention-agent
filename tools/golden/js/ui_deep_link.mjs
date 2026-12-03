// Record what the address of the page asks for, as `getDeepLinkedTaskIdFromUrl` of
// `multi_task.js` reads it: a task id from `task_id`, `taskId` or `tid`, and the Bark test flag
// from `aiia_test`. The Rust module `deep_link` must give the same answers.
//
// The inputs are query strings. The old page decodes them with the browser's `URLSearchParams`, and
// so does the Rust page, so the replay test only needs a decoder that agrees with it on these
// strings. The recorded answers show whether it does.
//
//     node tools/golden/js/ui_deep_link.mjs

import { rng, trickyStrings, writeVectors } from "./_util.mjs";
import { makePage, peek, poke } from "./_s3_env.mjs";

const r = rng(20261204);
const location = { search: "" };
const page = makePage({ location });
const { ctx } = page;

const cases = [];
function record(search) {
  location.search = search;
  poke(ctx, "barkTestOpenedPending", false);
  const id = ctx.getDeepLinkedTaskIdFromUrl();
  cases.push({ search, task_id: id, bark_test: peek(ctx, "barkTestOpenedPending") });
}

const enc = encodeURIComponent;
const long = (count, unit = "a") => unit.repeat(count);

for (const search of [
  "", "?", "?x=1", "?task_id=abc", "?taskId=abc", "?tid=abc", "?task_id=&taskId=b", "?task_id=&taskId=&tid=c", "?taskId=b&task_id=a",
  "?task_id=%20a%20", "?task_id=a+b", "?task_id=a%2Bb", "?task_id=%E4%B8%AD%E6%96%87", "?task_id=%zz", "?task_id=%", "?task_id=%4", "?task_id=a%",
  "?task_id=%F0%9F%98%80", "?task_id=%ED%A0%80", "?task_id=%C0%80", "?task_id=a&task_id=b", "?task_id=a=b", "?task_id", "?=x&task_id=z",
  "?&&task_id=a&&", "?task_id=%20", "?task_id=%C2%A0a%C2%A0", "?task_id=%EF%BB%BFbom", "?task_id=%E2%80%A8x", "?task_id=%C2%85nel",
  "?TASK_ID=a", "?Task_Id=a", "?task%5Fid=a", "?task_id%00=a", "?task_id=a#frag",
  "?task=a", "?id=a", "?taskid=a", "?task-id=a", "?taskID=a", "?TaskId=a", "?TID=a", "?Tid=a", "?task=a&tid=b", "?id=a&task_id=b",
  "?aiia_test=1", "?aiia_test=true", "?aiia_test=TRUE", "?aiia_test=Yes", "?aiia_test=YES&task_id=a", "?aiia_test=%20yes%20", "?aiia_test=1&tid=z",
  "?aiia_test=0&tid=z", "?aiia_test=&task_id=q", "?aiia_test=1x&task_id=q", "?aiia_test=on", "?aiia_test=%C4%B0", "?aiia_test=%E2%84%AA",
  "?aiia_test=%C5%BFes", "?aiia_test=%E2%80%A8true%E2%80%A8", "?task_id=a&aiia_test=true", "?aiia_test=true&aiia_test=0", "?aiia_test=0&aiia_test=true",
  `?task_id=${long(199)}`, `?task_id=${long(200)}`, `?task_id=${long(201)}`, `?task_id=${long(200)}%20`, `?task_id=%20${long(200)}`,
  `?task_id=${enc(long(100, "😀"))}`, `?task_id=${enc(long(101, "😀"))}`, `?task_id=${enc(long(99, "😀") + "ab")}`, `?task_id=${enc(long(99, "😀") + "abc")}`,
  `?task_id=${enc(long(200, "中"))}`, `?task_id=${enc(long(201, "中"))}`, `?tid=${long(201)}&task_id=ok`, `?task_id=${long(201)}&tid=ok`,
]) {
  record(search);
}

const NAMES = ["task_id", "taskId", "tid", "aiia_test", "other"];
const VALUES = ["", "1", "true", "yes", "0", "abc", "t-1", "a b", " x ", "%20", "a%2Bb"];
for (let i = 0; i < 300; i += 1) {
  const count = r.int(0, 4);
  const parts = [];
  for (let j = 0; j < count; j += 1) {
    const name = r.pick(NAMES);
    let value = r.pick(VALUES);
    if (r.chance(0.3)) value = enc(r.pick(trickyStrings(r.int(1, 1e6), 1, 12)));
    parts.push(r.chance(0.1) ? name : `${name}=${value}`);
  }
  record(parts.length || r.chance(0.2) ? `?${parts.join("&")}` : "");
}

writeVectors("ui_deep_link", { cases });
