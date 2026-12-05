What the files in this folder show

The question: is `cargo-audit audit` clean, and does the step of the release job do what its comment says?

host-round8-Q11.txt
    Stage Q11 of the eighth Mac round, as it ran. Exit code 0, and 30 lines of
    "error: couldn't check if the package is yanked: registry: request could not be completed in the
    allotted timeframe". rustsec 0.34 asks the crates.io index for all 452 crates at once and gives each
    request 10 seconds. Behind the proxy of this Mac about 30 of them run out of time. The advisory check
    itself is complete: it reads the local copy of the database. The file holds the output only. The
    exit code and the time of the stage are in ../round8/summary.txt (Q11: exit 0 after 12 s).

host-reruns.txt
    Three more runs on the Mac: 26, 30 and 30 such lines. The count does not fall from run to run.

host-clean-cargo-home.txt
    The same run with CARGO_HOME pointing at an empty directory, so that the tool asks index.crates.io
    and not the USTC mirror that ~/.cargo/config.toml names: 30 lines again. The mirror is not the cause.

The same binary in a Linux container on the same Mac (cargo-audit 0.23.0, aarch64): 452 answers, no
"error:" line and no "warning:" line, 15 s. Stage 12-cargo-audit of the Linux runs from run 9 on keeps
that result (evidence/final/linux-run9/12-cargo-audit.log).

runner-sim-a.sh.txt, runner-sim-a.out.txt
    The build job of release.yml on a runner-like toolchain: rustup with the stable toolchain only, the
    repository's rust-toolchain.toml in the working directory, the pinned cargo-audit. Without
    RUSTUP_TOOLCHAIN the run took 43.5 s, and rustup had installed the pinned toolchain 1.100.1 by the
    end of it: cargo-audit runs `cargo -V` in the working directory (tame-index, to name the index
    directory), and the rustup proxy installs the toolchain of rust-toolchain.toml for that call. The second
    half of this file is confounded: the uninstall ran next to rust-toolchain.toml, and rustup put the
    toolchain back at once. Only the first half counts.

runner-sim-b.sh.txt, runner-sim-b.out.txt
    The second try, with the state read from a directory that has no rust-toolchain.toml, before and after.
    With RUSTUP_TOOLCHAIN=stable: 14.5 s, and no pinned toolchain on disk afterwards. Without it: 34.0 s,
    and the pinned toolchain on disk afterwards. This is the basis of the `env:` of the audit step in
    release.yml and of the test that pins it.

container-no-cargo.txt
    A plain container with no `cargo` at all (Debian slim, no `.cargo/audit.toml` in the directory, so the
    two accepted notices print). The tool prints
    "warning: couldn't update crates.io index: registry: No such file or directory (os error 2)" and skips
    the yanked check, because `cargo -V` cannot start. A runner has cargo, so this case does not apply there.
