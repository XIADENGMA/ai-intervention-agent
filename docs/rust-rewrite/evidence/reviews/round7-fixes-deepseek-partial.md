# review4-deepseek findings

| ID | Severity | Confidence | Where | What is wrong | How I know | Suggested fix |
|---|---|---|---|---|---|---|
| F1 | P3 | 90% | .github/workflows/release.yml wheel-set step | macOS patterns `macosx_*_arm64` / `macosx_*_x86_64` accept any deployment target, so swapped/mislabeled macOS wheels pass | ran step on `macosx_10_12_arm64` + `macosx_11_0_x86_64`: rc=0 | pin the two full tags in the expected list |
