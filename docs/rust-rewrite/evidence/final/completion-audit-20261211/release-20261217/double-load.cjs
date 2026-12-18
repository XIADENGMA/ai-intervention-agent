// Load one classic script twice in a real browser page and report what the page says.
const fs = require("node:fs");
const { chromium, webkit } = require("/private/tmp/aiia-pw/node_modules/playwright");
const files = {
  before: "/tmp/aiia-f3/strip-markdown.before.js",
  after: "/Users/xiadengma/Downloads/arch/ai-intervention-agent/packages/vscode/strip-markdown.js",
};
(async () => {
  for (const [engineName, engine] of [["chromium", chromium], ["webkit", webkit]]) {
    const browser = await engine.launch();
    for (const [label, file] of Object.entries(files)) {
      const page = await browser.newPage();
      const errors = [];
      page.on("pageerror", (error) => errors.push(error.message));
      page.on("console", (msg) => { if (msg.type() === "error") errors.push("console: " + msg.text()); });
      const source = fs.readFileSync(file, "utf8");
      await page.setContent(`<!doctype html><html><body><script>${source}</script><script>${source}</script></body></html>`);
      const state = await page.evaluate(() => ({
        type: typeof globalThis.AIIA_stripMarkdown,
        plain: typeof globalThis.AIIA_stripMarkdown === "function" ? globalThis.AIIA_stripMarkdown("**bold** and `code`") : null,
        leaked: typeof globalThis.NOTIFICATION_MARKDOWN_FENCE,
      }));
      console.log(JSON.stringify({ engine: engineName, file: label, errors, ...state }));
      await page.close();
    }
    await browser.close();
  }
})().catch((error) => { console.error(error); process.exit(1); });
