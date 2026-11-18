import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "@vscode/test-cli";

// macOS 的 IPC socket 路径上限较短；项目目录较深时 VS Code 会打印 WARNING。
// 使用短路径 user-data-dir，保持本地/CI 输出干净。
// Each checkout has its own user-data dir: its name carries a hash of the checkout path. VS Code
// keeps the user settings in that dir, and this file writes serverUrl into them. Two runs that share
// a dir share the settings: when the second run starts, the window of the first run takes the new
// serverUrl and one of its tests fails. Two checkouts on one machine (two git worktrees, two
// agents) can run at the same time.
const CHECKOUT = path.dirname(fileURLToPath(import.meta.url));
const CHECKOUT_ID = createHash("sha256").update(CHECKOUT).digest("hex").slice(0, 8);
const USER_DATA_DIR = `/tmp/aiia-vscode-user-data-${CHECKOUT_ID}`;

// the extension activated in the test window must not reach a Web UI running on this
// machine (the default serverUrl is http://localhost:8080): it would poll it and, now that a panel
// never opened does not keep the host quiet, notify the user about its tasks. Port 9 refuses at once.
// Tests that need a server point serverUrl at their own and restore this value afterwards.
const settingsFile = path.join(USER_DATA_DIR, "User", "settings.json");
mkdirSync(path.dirname(settingsFile), { recursive: true });
let settings = {};
try {
  settings = JSON.parse(readFileSync(settingsFile, "utf8"));
} catch {
  settings = {};
}
settings["ai-intervention-agent.serverUrl"] = "http://127.0.0.1:9";
writeFileSync(settingsFile, `${JSON.stringify(settings, null, 2)}\n`);

export default defineConfig({
  files: "test/**/*.test.js",
  // 固定 VS Code 版本，避免 CI 频繁查询 update 服务导致网络波动
  // 如需升级，请同时更新 .github/workflows/vscode.yml 的缓存 key
  version: "1.110.0",
  launchArgs: [`--user-data-dir=${USER_DATA_DIR}`],
});
