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
}
