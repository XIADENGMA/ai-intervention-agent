// Loads the WebAssembly app of the page.
//
// The page names this file with `?v=HASH`. The glue and the module are fetched with the same
// hash, so they cannot come from two builds. `cargo xtask build-ui` writes this file next to
// `app.js` and `app_bg.wasm`.
const version = new URL(import.meta.url).searchParams.get("v");
const suffix = version ? `?v=${encodeURIComponent(version)}` : "";

try {
  const glue = await import(`./app.js${suffix}`);
  await glue.default({
    module_or_path: new URL(`./app_bg.wasm${suffix}`, import.meta.url),
  });
} catch (error) {
  console.error("[aiia] the page code did not load", error);
  showFailure();
}

// Nothing else will fill the page now: a file is missing, or the browser does not run
// WebAssembly. Say so on the page, in the form of the error screen of the app
// (`crates/aiia-ui/src/boot.rs`): the same id, `role="alert"`, English text because no
// translation exists yet. The button reloads the page.
function showFailure() {
  const screen = document.createElement("div");
  screen.id = "aiia-boot-error";
  screen.setAttribute("role", "alert");
  screen.style.cssText =
    "position:fixed;inset:0;z-index:2147483647;padding:2rem;background:#fff;color:#b00020;" +
    "font:16px/1.5 system-ui,sans-serif;overflow:auto";
  const text = document.createElement("p");
  text.textContent =
    "The page code did not load. Reload the page. If it fails again, check that the browser allows WebAssembly.";
  const reload = document.createElement("button");
  reload.type = "button";
  reload.textContent = "Reload";
  reload.addEventListener("click", () => location.reload());
  screen.append(text, reload);
  document.body.append(screen);
}
