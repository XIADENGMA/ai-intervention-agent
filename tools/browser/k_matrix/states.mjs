// The nine states of the matrix. Each state says what to send to both servers (`seed`), what the
// browser context needs before the page opens (`prepare`), and the steps that bring a page into the
// state and take its pictures (`run`). The steps are the same for both pages. A step reads only what
// both pages have: ids, roles, the keyboard.
//
// `run` gets a cell `c`:
//   c.page, c.kind ("old" or "new"), c.engine, c.viewport, c.theme, c.lang
//   c.shot(name, { full, clip })   take a picture and the DOM at this moment
//   c.settle()                      let fonts and paint finish
//   c.tabWalk(name)                 press Tab through the page and keep what had focus
//   c.note(text)                    a line for the report
//
// A state that cannot reach its end throws; the cell then fails with that message.

import fs from "node:fs";
import path from "node:path";
import { fetchReadable, sleep, wasmManifest } from "../../ui-dev/lib.mjs";
import { FIXED_TIME, freezeDate, stretchToastTimer } from "./harness.mjs";
import { markdownPrompt, OPTIONS, OPTION_DEFAULTS, PASTED_PICTURE, PROMPT_PICTURE } from "./fixtures.mjs";

const wait = (page, fn, arg, timeout = 15000) => page.waitForFunction(fn, arg, { timeout, polling: 100 });

// ---- seeds -----------------------------------------------------------------------------------

const LONG_ID = "k-task-long";

// One task with the Markdown prompt, three options (the second ticked) and a prompt picture. No
// countdown: its value would depend on when the page loads.
async function seedLongTask(api) {
  const answer = await api("POST", "/api/tasks", {
    task_id: LONG_ID,
    prompt: markdownPrompt(LONG_ID),
    predefined_options: OPTIONS,
    predefined_options_defaults: OPTION_DEFAULTS,
    auto_resubmit_timeout: 0,
    prompt_images: [{ data: PROMPT_PICTURE.toString("base64") }],
  });
  if (answer.status !== 200) throw new Error(`seed task: ${answer.status} ${answer.text}`);
}

// A short task whose page fits a desktop viewport, with options and none ticked.
async function seedShortTask(api) {
  const answer = await api("POST", "/api/tasks", {
    task_id: "k-task-short",
    prompt: "## Quick check\n\nReply with a note, or add a picture.",
    predefined_options: ["Looks good", "Needs work"],
    predefined_options_defaults: [false, false],
    auto_resubmit_timeout: 0,
  });
  if (answer.status !== 200) throw new Error(`seed task: ${answer.status} ${answer.text}`);
}

// A short task without options: Submit with nothing typed is an error.
async function seedBareTask(api) {
  const answer = await api("POST", "/api/tasks", {
    task_id: "k-task-bare",
    prompt: "## Quick check\n\nReply with a note, or add a picture.",
    auto_resubmit_timeout: 0,
  });
  if (answer.status !== 200) throw new Error(`seed task: ${answer.status} ${answer.text}`);
}

// Three tasks; the second one is activated and has a countdown of 300 s.
async function seedThreeTasks(api) {
  const make = async (id, prompt, timeout, options) => {
    const answer = await api("POST", "/api/tasks", { task_id: id, prompt, predefined_options: options, auto_resubmit_timeout: timeout });
    if (answer.status !== 200) throw new Error(`seed ${id}: ${answer.status} ${answer.text}`);
  };
  await make("k-tab-a", "## First task\n\nRename the module and run the tests.", 0, ["Done", "Skip"]);
  await make("k-tab-b", "## Second task\n\nPick the release channel.\n\n- stable\n- beta", 300, ["Stable", "Beta", "Nightly"]);
  await make("k-tab-c", "## Third task\n\nWrite a short summary of the change.", 0, []);
  const active = await api("POST", "/api/tasks/k-tab-b/activate");
  if (active.status !== 200) throw new Error(`activate: ${active.status} ${active.text}`);
}

// The `/` picker lists what is on the disk of the machine. Both homes get the same files.
export function writeSkills(homes) {
  const files = {
    ".cursor/commands/review-pr.md": "---\ndescription: Review the open pull request\n---\nReview the pull request.\n",
    ".agents/skills/release-notes/SKILL.md": "---\nname: release-notes\ndescription: Draft release notes from the merged changes since the last tag\n---\nBody of the skill.\n",
    ".claude/skills/triage-bugs/SKILL.md": "---\nname: Triage bugs\ndescription: Group the new bug reports by area, ask for a missing step to reproduce, and propose an owner for each group of reports\n---\nBody of the skill.\n",
  };
  for (const home of homes) {
    for (const [relative, text] of Object.entries(files)) {
      const target = path.join(home, relative);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(target, text);
    }
  }
}

// ---- steps -----------------------------------------------------------------------------------

// The sprout of the waiting page loops. Both pages stop it where it starts: the window is told that
// it lost focus (both pages listen to `blur`), the animation is dropped and made again, and it
// stays at its first frame.
async function freezeSprout(c) {
  const { page, kind } = c;
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  if (kind === "old") {
    await page.evaluate(() => {
      retireHourglassAnimation();
      _hourglassLifecycleRetired = false;
      initHourglassAnimation();
    });
  } else {
    const version = wasmManifest().version;
    await page.evaluate(async (v) => {
      const glue = await import(`/static/js/wasm/app.js?v=${v}`);
      glue.animation_call("retire");
      glue.animation_call("reactivate");
    }, version);
  }
  await wait(page, () => !!document.querySelector("#hourglass-lottie canvas, #hourglass-lottie svg"), null, 10000);
  await sleep(400);
}

const taskReady = (page, expectOptions, expectImage = true) =>
  wait(
    page,
    ({ options, image }) => {
      const d = document.getElementById("description");
      if (!d || !d.querySelector("h1, h2")) return false;
      if (document.querySelectorAll("#options-container .option-item").length !== options) return false;
      if (image && ![...d.querySelectorAll("img")].every((i) => i.complete && i.naturalWidth > 0)) return false;
      return true;
    },
    { options: expectOptions, image: expectImage },
  );

// Prism loads when a code block is on the page. The highlight is part of the picture.
const highlighted = (page) => wait(page, () => document.querySelectorAll("#description pre code .token").length > 0, null, 12000);

// A paste of one picture, as the browser sends it.
async function pastePicture(page, name = "pasted.png") {
  const bytes = [...PASTED_PICTURE];
  await page.evaluate(
    ({ list, fileName }) => {
      const transfer = new DataTransfer();
      transfer.items.add(new File([Uint8Array.from(list)], fileName, { type: "image/png", lastModified: 1_700_000_000_000 }));
      const event = new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true, cancelable: true });
      // Firefox ignores `clipboardData` in the constructor, so the instance gets the property.
      if (event.clipboardData !== transfer) Object.defineProperty(event, "clipboardData", { value: transfer });
      (document.activeElement || document.body).dispatchEvent(event);
    },
    { list: bytes, fileName: name },
  );
}

// The toast shows after the work that it reports is done, so wait for it to come, and then for it
// to go. Waiting for "not shown" alone would pass before it came.
async function toastCameAndWent(page) {
  await wait(
    page,
    () => {
      const t = document.getElementById("_aiia-toast");
      return !!t && t.style.opacity === "1";
    },
    null,
    12000,
  );
  await wait(
    page,
    () => {
      const t = document.getElementById("_aiia-toast");
      return !t || t.style.opacity === "0";
    },
    null,
    12000,
  );
  await sleep(200);
}

// ---- the states ------------------------------------------------------------------------------

export const STATES = [
  {
    id: "waiting",
    title: "waiting page, no task",
    async run(c) {
      await wait(c.page, () => {
        const box = document.getElementById("no-content-container");
        return !!box && getComputedStyle(box).display !== "none";
      });
      await freezeSprout(c);
      await c.settle();
      await c.shot("waiting");
    },
  },
  {
    id: "task",
    title: "one task: Markdown prompt, three options, one picture",
    seed: seedLongTask,
    async run(c) {
      await taskReady(c.page, 3);
      await highlighted(c.page);
      await c.settle();
      await c.shot("task", { full: true });
      if (c.theme === "light") await c.tabWalk("task");
    },
  },
  {
    id: "tabs",
    title: "three tasks, the second active, with a countdown",
    seed: seedThreeTasks,
    async prepare(context) {
      // The countdown reads the clock and the server's `remaining_time`. The clock stands still at
      // FIXED_TIME and both answers are set to the same numbers, so the ring shows 5:00.
      await freezeDate(context);
      await context.route(/\/api\/tasks(\/[^/?]+)?(\?.*)?$/, async (route) => {
        if (route.request().method() !== "GET") return route.fallback();
        const response = await fetchReadable(route);
        let json;
        try {
          json = await response.json();
        } catch {
          return route.fulfill({ response });
        }
        const seconds = FIXED_TIME / 1000;
        const fix = (task) => {
          if (task && typeof task === "object" && "remaining_time" in task) {
            task.remaining_time = task.auto_resubmit_timeout > 0 ? task.auto_resubmit_timeout : 0;
            task.deadline = seconds + task.remaining_time;
          }
        };
        if (typeof json.server_time === "number") json.server_time = seconds;
        if (Array.isArray(json.tasks)) json.tasks.forEach(fix);
        fix(json.task);
        return route.fulfill({ response, json });
      });
    },
    async run(c) {
      await wait(c.page, () => document.querySelectorAll(".task-tab").length === 3);
      await wait(c.page, () => !!document.querySelector("#options-container .option-item"));
      await c.settle();
      await c.shot("tabs", { full: true });
    },
  },
  {
    id: "composer",
    title: "composer: typed text, a pasted picture, the slash menu",
    seed: seedShortTask,
    skills: true,
    async run(c) {
      const { page } = c;
      await taskReady(page, 2, false);
      await c.settle();
      await page.click("#feedback-text");
      await page.keyboard.type("Looks fine to me, with one more thing: ");
      await pastePicture(page);
      await wait(page, () => document.querySelectorAll("#image-previews .image-preview-item").length === 1);
      await toastCameAndWent(page);
      await c.settle();
      // The whole page comes first, without the menu. A picture of the whole page resizes the
      // viewport, and the menu places itself again on each resize, above or below the box by the
      // order in which `resize` and the visual viewport report, so a picture of it would depend on
      // the timing of the page. The menu is taken at the size of the viewport.
      await c.shot("composer", { full: true });
      await page.click("#feedback-text");
      await page.keyboard.press("Control+End");
      await page.keyboard.type("/");
      await wait(page, () => !!document.querySelector(".aiia-slash-popup:not([hidden]) .aiia-slash-item"), null, 10000);
      await c.settle();
      await c.shot("composer with the slash menu");
    },
  },
  {
    id: "settings",
    title: "settings dialog, one picture per section",
    seed: seedShortTask,
    async run(c) {
      const { page } = c;
      await taskReady(page, 2, false);
      await c.settle();
      await page.click("#settings-btn");
      await sleep(900);
      // The path of the config file holds the name of the work folder, which differs between the two
      // servers. Both pages show the same text.
      await page.evaluate(() => {
        document.getElementById("config-file-path").value = "/fixed/config.toml";
      });
      await page.evaluate(() => {
        if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
      });
      await sleep(300);
      const plan = await page.evaluate(() => {
        const content = document.querySelector("#settings-panel .settings-content");
        const rect = content.getBoundingClientRect();
        const body = document.querySelector("#settings-panel .settings-body");
        const origin = body.getBoundingClientRect().top - body.scrollTop;
        return {
          rect: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
          total: body.scrollHeight,
          view: body.clientHeight,
          // Where each section starts, from the top of what scrolls.
          tops: [...body.querySelectorAll(".settings-main-title")].map((heading) => Math.round(heading.getBoundingClientRect().top - origin)),
        };
      });
      // One picture of the top of each section. A section taller than the dialog gets more, each
      // one dialog height further down, so that every part of the body is in some picture.
      const starts = plan.tops.length ? plan.tops.map((top, at) => (at === 0 ? 0 : top)) : [0];
      const last = Math.max(0, plan.total - plan.view);
      let shots = 0;
      for (let at = 0; at < starts.length; at += 1) {
        const end = at + 1 < starts.length ? starts[at + 1] : plan.total;
        let part = 0;
        let previous = -1;
        for (let from = starts[at]; from < end; from += plan.view) {
          const top = Math.min(from, last);
          if (top === previous) break;
          previous = top;
          part += 1;
          await page.evaluate((value) => {
            document.querySelector("#settings-panel .settings-body").scrollTop = value;
          }, top);
          await sleep(150);
          await c.shot(`settings section ${at + 1} part ${part}`, { clip: plan.rect });
          shots += 1;
        }
      }
      c.note(`settings sections: ${starts.length}, pictures: ${shots}`);
      if (c.theme === "light") await c.tabWalk("settings");
    },
  },
  {
    id: "help",
    title: "shortcut help",
    seed: seedShortTask,
    async run(c) {
      const { page } = c;
      await taskReady(page, 2, false);
      await c.settle();
      await page.evaluate(() => {
        if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
      });
      await page.keyboard.press("?");
      await wait(page, () => {
        const overlay = document.getElementById("aiia-keyboard-shortcut-help-overlay");
        return !!overlay && getComputedStyle(overlay).display !== "none" && !overlay.hidden;
      });
      await sleep(300);
      await c.settle();
      await c.shot("help");
      if (c.theme === "light") await c.tabWalk("help");
    },
  },
  {
    id: "viewer",
    title: "image viewer",
    seed: seedLongTask,
    async run(c) {
      const { page } = c;
      await taskReady(page, 3);
      await highlighted(page);
      await c.settle();
      await page.click('#description img[data-aiia-zoom="1"]');
      await wait(page, () => {
        const modal = document.getElementById("image-modal");
        const image = document.getElementById("modal-image");
        return !!modal && !modal.hidden && getComputedStyle(modal).display !== "none" && !!image && image.complete && image.naturalWidth > 0;
      });
      await sleep(400);
      await c.settle();
      await c.shot("viewer");
    },
  },
  {
    id: "toast",
    title: "a toast and an inline status message",
    seed: seedBareTask,
    async prepare(context) {
      await stretchToastTimer(context);
    },
    async run(c) {
      const { page } = c;
      // The page says "loading" in the description until the task is in, so wait for its heading.
      await taskReady(page, 0, false);
      await c.settle();
      await page.click("#submit-btn");
      await wait(page, () => {
        const box = document.getElementById("status-message");
        return !!box && getComputedStyle(box).display !== "none" && box.textContent.trim().length > 0;
      });
      await page.click("#feedback-text");
      await pastePicture(page);
      await wait(page, () => {
        const t = document.getElementById("_aiia-toast");
        return !!t && t.style.opacity === "1" && t.textContent.trim().length > 0;
      });
      await c.settle();
      await c.shot("toast and inline");
    },
  },
  {
    id: "closed",
    title: "the closed card: service stopped",
    ownPair: true,
    stopsServer: true,
    async run(c) {
      const { page } = c;
      await wait(page, () => {
        const button = document.getElementById("close-btn");
        return !!button && button.offsetParent !== null;
      });
      await c.settle();
      await page.click("#close-btn");
      // The card keeps the key of its title, in either page.
      await wait(page, () => document.querySelector("#no-content-container .no-content-title")?.getAttribute("data-i18n") === "status.closedTitle");
      // The server is gone a moment later. Both pages then say so in the live-updates badge (which
      // the card hides, but which stays in the tree). They notice at different times, so wait for
      // the end of it.
      await wait(page, () => document.getElementById("sse-status-indicator")?.getAttribute("data-sse-state") === "reconnecting", null, 15000);
      await sleep(600);
      await c.settle();
      await c.shot("closed");
    },
  },
];
