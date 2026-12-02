# Uncommitted work in the main tree

`main-wip.tar.gz` is a read-only snapshot of work that the owner has not committed on `main`. It is not part of the port. Frontend workers read it so that they know which features are coming.

Unpack it outside the repository:

```sh
mkdir -p /private/tmp/wip-main && tar -xzf docs/rust-rewrite/wip-main/main-wip.tar.gz -C /private/tmp/wip-main
```

The archive holds `wip-main-pack/main-wip.patch` (the tracked changes, without the precompressed and minified copies), `untracked/` (eight new tests and one new script) and a README with the details. It was taken on 2026-12-02 from base commit `084c664f`. It is a tarball so that the repository hooks do not rewrite the patch.

The five new Lottie assets (`checkmark.json`, `confetti.json`, `fireworks.json`, `shapes.json`, `windows.json`) stay in the main tree under `/Users/xiadengma/Downloads/arch/ai-intervention-agent/src/ai_intervention_agent/static/lottie/`. Read them from there.

A worker whose slice the patch touches must write down in its report what the Rust page will need. It must not copy the patch into code. The work is ported after the owner commits it.
