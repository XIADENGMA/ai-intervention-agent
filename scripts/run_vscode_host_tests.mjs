import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath, pathToFileURL } from "node:url";

const ANSI_ESCAPE = /\u001b\[[0-9;]*m/g;

const WORKBENCH_NETWORK_LINES = [
  /^\[LM\] Failed to request chat control data\b/,
  /^Error while getting the latest version for the extension \S+/,
  /^Failed to fetch(: (Failed|TypeError): Failed to fetch)?$/,
  /^\[\d+:\d+\/\d+\.\d+:ERROR:net\/socket\/ssl_client_socket_impl\.cc:\d+\] handshake failed\b/,
];

const WORKBENCH_STACK_LINE = /^\s+at .*vscode-file:\/\/vscode-app\//;

// @vscode/test-electron 3 starts VS Code with --no-cached-data. The option parser of VS Code
// reads every --no-<name> as <name>=false, finds no option called "cached-data" (it has
// "no-cached-data") and prints this line on every start. Exactly this line, not every
// "not in the list of known options" line: a misspelt option of ours must still show.
const LAUNCH_OPTION_LINES = [
  /^Warning: 'cached-data' is not in the list of known options, but still passed to Electron\/Chromium\.$/,
];

export function isLaunchOptionNoise(rawLine) {
  const line = rawLine.replace(ANSI_ESCAPE, "");
  return LAUNCH_OPTION_LINES.some((pattern) => pattern.test(line));
}

// VS Code logs this line when it quits: it ends its file watcher with SIGTERM (code 15) and calls
// that a crash. Some runs on Linux print it after the last test, with exit code 0 for the run.
// Exactly this line, not every "crashed" line: another process type, exit code or reason must
// still show.
const SHUTDOWN_LINES = [
  /^\[main \d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z\] \[UtilityProcess id: \d+, type: fileWatcher, pid: \d+\]: crashed with code 15 and reason 'killed'$/,
];

export function isShutdownNoise(rawLine) {
  const line = rawLine.replace(ANSI_ESCAPE, "");
  return SHUTDOWN_LINES.some((pattern) => pattern.test(line));
}

// A headless Linux machine, such as a CI runner, has no D-Bus and no GPU. Chromium logs every
// failed try to use them as an ERROR line, about a dozen of them at the start of each run. These
// four messages are the ones seen on GitHub's ubuntu-latest and in a container; the process id,
// the time and the source line are free. Any other Chromium error, and any D-Bus method or GPU
// message not listed here, must still show.
const HEADLESS_LINES = [
  /^\[\d+:\d{4}\/\d{6}\.\d{6}:ERROR:dbus\/bus\.cc:\d+\] Failed to connect to the bus: (?:Could not parse server address: Unknown address type \(examples of valid types are "tcp" and on UNIX "unix"\)|Failed to connect to socket \/run\/dbus\/system_bus_socket: No such file or directory)$/,
  /^\[\d+:\d{4}\/\d{6}\.\d{6}:ERROR:dbus\/object_proxy\.cc:\d+\] Failed to call method: org\.freedesktop\.(?:DBus\.NameHasOwner: object_path= \/org\/freedesktop\/DBus|login1\.Manager\.Inhibit: object_path= \/org\/freedesktop\/login1): unknown error type: ?$/,
  /^\[\d+:\d{4}\/\d{6}\.\d{6}:ERROR:components\/viz\/service\/main\/viz_main_impl\.cc:\d+\] Exiting GPU process due to errors during initialization$/,
  /^\[\d+:\d{4}\/\d{6}\.\d{6}:ERROR:gpu\/ipc\/client\/command_buffer_proxy_impl\.cc:\d+\] ContextResult::kTransientFailure: Failed to send GpuControl\.CreateCommandBuffer\.$/,
];

export function isHeadlessNoise(rawLine) {
  const line = rawLine.replace(ANSI_ESCAPE, "");
  return HEADLESS_LINES.some((pattern) => pattern.test(line));
}

export function createWorkbenchNetworkFilter() {
  let insideNoise = false;
  return function isWorkbenchNetworkNoise(rawLine) {
    const line = rawLine.replace(ANSI_ESCAPE, "");
    if (WORKBENCH_NETWORK_LINES.some((pattern) => pattern.test(line))) {
      insideNoise = true;
      return true;
    }
    if (insideNoise && WORKBENCH_STACK_LINE.test(line)) {
      return true;
    }
    insideNoise = false;
    return false;
  };
}

function pipeFiltered(stream, target, onHidden) {
  const isNetworkNoise = createWorkbenchNetworkFilter();
  const lines = readline.createInterface({
    input: stream,
    crlfDelay: Infinity,
  });
  lines.on("line", (line) => {
    // The network filter sees every line first: it keeps the state of the stack pass, and
    // any other line, a launch, shutdown or headless line too, ends that pass.
    if (isNetworkNoise(line)) {
      onHidden("network");
      return;
    }
    if (isLaunchOptionNoise(line)) {
      onHidden("launch");
      return;
    }
    if (isShutdownNoise(line)) {
      onHidden("shutdown");
      return;
    }
    if (isHeadlessNoise(line)) {
      onHidden("headless");
      return;
    }
    target.write(`${line}\n`);
  });
  return new Promise((resolve) => lines.once("close", resolve));
}

export async function runFiltered(command, args, options = {}) {
  const child = spawn(command, args, {
    cwd: options.cwd,
    env: options.env ?? process.env,
    stdio: ["inherit", "pipe", "pipe"],
  });
  const hidden = { network: 0, launch: 0, shutdown: 0, headless: 0 };
  const countHidden = (kind) => {
    hidden[kind] += 1;
  };
  const drained = Promise.all([
    pipeFiltered(child.stdout, process.stdout, countHidden),
    pipeFiltered(child.stderr, process.stderr, countHidden),
  ]);
  const exitCode = await new Promise((resolve) => {
    child.once("error", (error) => {
      process.stderr.write(`${error.message}\n`);
      resolve(1);
    });
    child.once("close", (code) => resolve(code ?? 1));
  });
  await drained;
  if (hidden.network > 0) {
    process.stdout.write(
      `(left out ${hidden.network} line${hidden.network === 1 ? "" : "s"} VS Code printed about its own ` +
        "marketplace, chat and alert lookups; the test instance has no reliable network)\n",
    );
  }
  if (hidden.launch > 0) {
    process.stdout.write(
      `(left out ${hidden.launch} line${hidden.launch === 1 ? "" : "s"} VS Code printed about ` +
        "--no-cached-data, a flag @vscode/test-electron passes to it)\n",
    );
  }
  if (hidden.shutdown > 0) {
    process.stdout.write(
      `(left out ${hidden.shutdown} line${hidden.shutdown === 1 ? "" : "s"} VS Code printed about ` +
        "ending its file watcher when it quit)\n",
    );
  }
  if (hidden.headless > 0) {
    process.stdout.write(
      `(left out ${hidden.headless} line${hidden.headless === 1 ? "" : "s"} VS Code printed about ` +
        "a Linux machine with no D-Bus and no GPU)\n",
    );
  }
  return exitCode;
}

function defaultCommand() {
  const require = createRequire(import.meta.url);
  const cliBin = path.join(
    path.dirname(require.resolve("@vscode/test-cli")),
    "bin.mjs",
  );
  const extensionDir = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "..",
    "packages",
    "vscode",
  );
  return {
    command: process.execPath,
    args: [cliBin, "--config", ".vscode-test.mjs"],
    cwd: extensionDir,
  };
}

async function main() {
  const separator = process.argv.indexOf("--");
  let plan;
  if (separator === -1) {
    plan = defaultCommand();
  } else {
    const [command, ...args] = process.argv.slice(separator + 1);
    plan = { command, args, cwd: process.cwd() };
  }
  const env = { ...process.env };
  if (process.stdout.isTTY && env.FORCE_COLOR === undefined) {
    env.FORCE_COLOR = "1";
  }
  process.exitCode = await runFiltered(plan.command, plan.args, {
    cwd: plan.cwd,
    env,
  });
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href
) {
  await main();
}
