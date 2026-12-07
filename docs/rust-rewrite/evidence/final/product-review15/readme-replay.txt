# Round 15: the quick start of README.md, replayed in a clean clone
# Question: does a stranger who follows the quick start get a working binary? Each replay ran in a new clone under a scratch
# folder, with its own CARGO_INSTALL_ROOT (replay 2 has the steps 01 to 12; replay 1 stopped at step 05, and that is why
# section 26 of docs/troubleshooting.md exists). Made by the kept scripts readme-replay.sh.txt, readme-web-smoke.py.txt,
# strip-product-check.sh.txt and readme-fix-replay.sh.txt. Step 11 builds the binary again with DYLD_FALLBACK_LIBRARY_PATH
# set; step 12 runs the fix block of section 26 in a replica of the broken PATH.

################ replay 1 (stopped at step 05, the pitfall of the PATH)

==== 01-clone.log
Cloning into '/private/tmp/readme-replay/ai-intervention-agent'...
done.
Updating files:  76% (4035/5293)
Updating files:  77% (4076/5293)
Updating files:  78% (4129/5293)
Updating files:  79% (4182/5293)
Updating files:  80% (4235/5293)
Updating files:  81% (4288/5293)
Updating files:  82% (4341/5293)
Updating files:  83% (4394/5293)
Updating files:  84% (4447/5293)
Updating files:  85% (4500/5293)
Updating files:  86% (4552/5293)
Updating files:  87% (4605/5293)
Updating files:  88% (4658/5293)
Updating files:  89% (4711/5293)
Updating files:  90% (4764/5293)
Updating files:  91% (4817/5293)
Updating files:  92% (4870/5293)
Updating files:  93% (4923/5293)
Updating files:  94% (4976/5293)
Updating files:  95% (5029/5293)
Updating files:  96% (5082/5293)
Updating files:  97% (5135/5293)
Updating files:  98% (5188/5293)
Updating files:  99% (5241/5293)
Updating files: 100% (5293/5293)
Updating files: 100% (5293/5293), done.

==== 02-rustup-toolchain-install.log
info: using existing install for 1.100.1-aarch64-apple-darwin
info: the active toolchain `1.100.1-aarch64-apple-darwin` has been installed
info: it's active because: overridden by '/private/tmp/readme-replay/ai-intervention-agent/rust-toolchain.toml'
info: self-update is disabled for this build of rustup
info: any updates to rustup will need to be fetched with your system package manager

==== 03-install-wasm-bindgen-cli.log
    Updating `ustc` index
 Downloading crates ...
  Downloaded wasm-bindgen-cli v0.2.130 (registry `ustc`)
  Installing wasm-bindgen-cli v0.2.130
    Updating `ustc` index
warning: package `pin-project-lite v0.2.17` in Cargo.lock is yanked in registry `crates-io`
    Updating `ustc` index
 Downloading crates ...
  Downloaded alloc-no-stdlib v2.0.4 (registry `ustc`)
  Downloaded alloc-stdlib v0.2.4 (registry `ustc`)
  Downloaded ascii v1.1.0 (registry `ustc`)
  Downloaded chunked_transfer v1.5.0 (registry `ustc`)
  Downloaded base64 v0.13.1 (registry `ustc`)
  Downloaded defmt v1.2.0 (registry `ustc`)
  Downloaded brotli-decompressor v5.0.3 (registry `ustc`)
  Downloaded defmt-parser v1.1.0 (registry `ustc`)
  Downloaded defmt-macros v1.2.0 (registry `ustc`)
  Downloaded env_filter v2.0.0 (registry `ustc`)
  Downloaded gimli v0.32.3 (registry `ustc`)
  Downloaded env_logger v0.11.11 (registry `ustc`)
  Downloaded fallible-iterator v0.3.0 (registry `ustc`)
  Downloaded leb128 v0.2.7 (registry `ustc`)
  Downloaded buf_redux v0.8.4 (registry `ustc`)
  Downloaded id-arena v2.3.0 (registry `ustc`)
  Downloaded leb128fmt v0.1.0 (registry `ustc`)
  Downloaded quick-error v1.2.3 (registry `ustc`)
  Downloaded multipart v0.18.0 (registry `ustc`)
  Downloaded num_threads v0.1.8 (registry `ustc`)
  Downloaded safemem v0.3.3 (registry `ustc`)
  Downloaded sha1_smol v1.0.1 (registry `ustc`)
  Downloaded rouille v3.6.2 (registry `ustc`)
  Downloaded tiny_http v0.12.0 (registry `ustc`)
  Downloaded threadpool v1.8.1 (registry `ustc`)
  Downloaded ureq v3.5.0 (registry `ustc`)
  Downloaded twoway v0.1.8 (registry `ustc`)
  Downloaded ureq-proto v0.6.5 (registry `ustc`)
  Downloaded utf8-zero v0.8.1 (registry `ustc`)
  Downloaded walrus v0.27.3 (registry `ustc`)
  Downloaded wasm-bindgen-cli-support v0.2.130 (registry `ustc`)
  Downloaded wasm-bindgen-test-shared v0.2.130 (registry `ustc`)
  Downloaded wasm-encoder v0.245.1 (registry `ustc`)
  Downloaded wasmparser v0.245.1 (registry `ustc`)
  Downloaded walrus-macro v0.26.0 (registry `ustc`)
   Compiling proc-macro2 v1.0.107
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling libc v0.2.191
   Compiling stable_deref_trait v1.2.1
   Compiling cfg-if v1.0.5
   Compiling serde_core v1.0.229
   Compiling memchr v2.8.3
   Compiling log v0.4.34
   Compiling crossbeam-utils v0.8.23
   Compiling utf_types v1.0.0
   Compiling shlex v2.0.1
   Compiling find-msvc-tools v0.1.15
   Compiling writeable v0.6.4
   Compiling litemap v0.8.3
   Compiling crossbeam-epoch v0.9.21
   Compiling cc v1.10.0
   Compiling utf8_iter v1.1.0
   Compiling icu_normalizer_data v2.4.0
   Compiling bitflags v2.13.2
   Compiling crossbeam-deque v0.8.8
   Compiling icu_properties_data v2.4.0
   Compiling zerocopy v0.8.63
   Compiling itoa v1.0.18
   Compiling getrandom v0.2.17
   Compiling rayon-core v1.13.0
   Compiling httparse v1.10.1
   Compiling syn v3.0.9
   Compiling serde v1.0.229
   Compiling autocfg v1.5.1
   Compiling getrandom v0.4.3
   Compiling equivalent v1.0.3
   Compiling zmij v1.0.23
   Compiling smallvec v1.16.4
   Compiling ring v0.17.14
   Compiling heck v0.5.0
   Compiling rustix v1.1.6
   Compiling utf8parse v0.2.2
   Compiling once_cell v1.21.4
   Compiling zeroize v1.9.1
   Compiling unicase v2.10.0
   Compiling hashbrown v0.17.1
   Compiling mime_guess v2.0.5
   Compiling rustls-pki-types v1.15.1
   Compiling anstyle-parse v1.0.0
   Compiling num-traits v0.2.19
   Compiling rand_core v0.6.4
   Compiling indexmap v2.14.2
   Compiling errno v0.3.14
   Compiling aho-corasick v1.1.5
   Compiling serde_json v1.0.154
   Compiling foldhash v0.2.0
   Compiling colorchoice v1.0.5
   Compiling anstyle v1.0.14
   Compiling either v1.19.0
   Compiling untrusted v0.9.0
   Compiling crc32fast v1.5.3
   Compiling percent-encoding v2.3.2
   Compiling is_terminal_polyfill v1.70.2
   Compiling regex-syntax v0.8.11
   Compiling anstyle-query v1.1.5
   Compiling anyhow v1.0.104
   Compiling anstream v1.0.0
   Compiling synstructure v0.14.0
   Compiling rayon v1.12.0
   Compiling hashbrown v0.16.1
   Compiling ppv-lite86 v0.2.21
   Compiling regex-automata v0.4.18
   Compiling zerofrom-derive v0.1.8
   Compiling yoke-derive v0.8.4
   Compiling zerofrom v0.1.8
   Compiling zerovec-derive v0.11.7
   Compiling yoke v0.8.4
   Compiling displaydoc v0.2.7
   Compiling serde_derive v1.0.229
   Compiling rand_chacha v0.3.1
   Compiling zerotrie v0.2.5
   Compiling zerovec v0.11.9
   Compiling tinystr v0.8.5
   Compiling potential_utf v0.1.6
   Compiling syn v2.0.119
   Compiling icu_collections v2.4.0
   Compiling icu_locale_core v2.4.0
   Compiling semver v1.0.28
   Compiling adler2 v2.0.1
   Compiling leb128fmt v0.1.0
   Compiling icu_provider v2.4.0
   Compiling wasm-bindgen-shared v0.2.130
   Compiling icu_normalizer v2.4.0
   Compiling icu_properties v2.4.0
   Compiling bytes v1.12.1
   Compiling fastrand v2.5.0
   Compiling simd-adler32 v0.3.10
   Compiling core-foundation-sys v0.8.7
   Compiling alloc-no-stdlib v2.0.4
   Compiling rustls v0.23.46
   Compiling mime v0.3.17
   Compiling idna_adapter v1.2.2
   Compiling fallible-iterator v0.3.0
   Compiling safemem v0.3.3
   Compiling idna v1.1.0
   Compiling buf_redux v0.8.4
   Compiling alloc-stdlib v0.2.4
   Compiling gimli v0.32.3
   Compiling iana-time-zone v0.1.65
   Compiling miniz_oxide v0.9.1
   Compiling walrus-macro v0.26.0
   Compiling tempfile v3.27.0
   Compiling http v1.5.0
   Compiling wasmparser v0.245.1
   Compiling wasm-encoder v0.245.1
   Compiling rustls-webpki v0.103.16
   Compiling regex v1.13.1
   Compiling rand v0.8.8
   Compiling id-arena v2.3.0
   Compiling form_urlencoded v1.2.2
   Compiling num_threads v0.1.8
   Compiling num_cpus v1.17.0
   Compiling twoway v0.1.8
   Compiling powerfmt v0.2.1
   Compiling num-conv v0.2.2
   Compiling base64 v0.23.1
   Compiling strsim v0.11.1
   Compiling subtle v2.6.1
   Compiling httpdate v1.0.3
   Compiling ascii v1.1.0
   Compiling time-core v0.1.9
   Compiling deranged v0.5.9
   Compiling leb128 v0.2.7
   Compiling jiff-core v0.1.1
   Compiling clap_lex v1.1.1
   Compiling quick-error v1.2.3
   Compiling chunked_transfer v1.5.0
   Compiling tiny_http v0.12.0
   Compiling clap_builder v4.6.7
   Compiling multipart v0.18.0
   Compiling ureq-proto v0.6.5
   Compiling time v0.3.55
   Compiling jiff v0.2.38
   Compiling threadpool v1.8.1
   Compiling walrus v0.27.3
   Compiling url v2.5.8
   Compiling flate2 v1.1.10
   Compiling chrono v0.4.45
   Compiling env_filter v2.0.0
   Compiling brotli-decompressor v5.0.3
   Compiling clap_derive v4.6.7
   Compiling webpki-roots v1.0.11
   Compiling filetime v0.2.29
   Compiling base64 v0.13.1
   Compiling utf8-zero v0.8.1
   Compiling sha1_smol v1.0.1
   Compiling base64 v0.22.1
   Compiling rustc-demangle v0.1.28
   Compiling rouille v3.6.2
   Compiling wasm-bindgen-cli-support v0.2.130
   Compiling ureq v3.5.0
   Compiling clap v4.6.7
   Compiling env_logger v0.11.11
   Compiling wasm-bindgen-test-shared v0.2.130
   Compiling shlex v1.3.0
   Compiling wasm-bindgen-cli v0.2.130
    Finished `release` profile [optimized] target(s) in 1m 03s
warning: the following packages contain code that will be rejected by a future version of Rust: buf_redux v0.8.4, multipart v0.18.0
note: to see what the problems were, use the option `--future-incompat-report`, or run `cargo report future-incompatibilities --id 1`
  Installing /private/tmp/readme-replay/root/bin/wasm-bindgen
  Installing /private/tmp/readme-replay/root/bin/wasm-bindgen-test-runner
  Installing /private/tmp/readme-replay/root/bin/wasm2es6js
   Installed package `wasm-bindgen-cli v0.2.130` (executables `wasm-bindgen`, `wasm-bindgen-test-runner`, `wasm2es6js`)

==== 04-wasm-opt-present.log
wasm-opt version 134

==== 05-build-ui.log
   Compiling proc-macro2 v1.0.107
   Compiling libc v0.2.191
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling stable_deref_trait v1.2.1
   Compiling shlex v2.0.1
   Compiling find-msvc-tools v0.1.16
   Compiling pkg-config v0.3.34
   Compiling fs_extra v1.3.0
   Compiling dunce v1.0.5
   Compiling pin-project-lite v0.2.19
   Compiling bytes v1.12.2
   Compiling itoa v1.0.19
   Compiling memchr v2.8.3
   Compiling futures-core v0.3.34
   Compiling utf_types v1.0.0
   Compiling aws-lc-rs v1.19.0
   Compiling writeable v0.6.4
   Compiling litemap v0.8.3
   Compiling once_cell v1.21.4
   Compiling smallvec v1.16.6
   Compiling utf8_iter v1.1.0
   Compiling icu_normalizer_data v2.4.0
   Compiling icu_properties_data v2.4.0
   Compiling zeroize v1.9.2
   Compiling http v1.6.0
   Compiling futures-sink v0.3.34
   Compiling serde_core v1.0.229
   Compiling percent-encoding v2.3.2
   Compiling rustls-pki-types v1.16.0
   Compiling syn v3.0.10
   Compiling futures-io v0.3.34
   Compiling rustls v0.23.46
   Compiling jobserver v0.1.35
   Compiling mio v1.2.5
   Compiling socket2 v0.6.5
   Compiling httparse v1.10.1
   Compiling untrusted v0.9.0
   Compiling cc v1.12.0
   Compiling slab v0.4.12
   Compiling futures-task v0.3.34
   Compiling http-body v1.1.0
   Compiling tokio v1.54.1
   Compiling bitflags v2.13.2
   Compiling futures-util v0.3.34
   Compiling typenum v1.20.1
   Compiling zmij v1.0.23
   Compiling hashbrown v0.17.2
   Compiling cfg-if v1.0.5
   Compiling tower-service v0.3.3
   Compiling serde v1.0.229
   Compiling subtle v2.6.1
   Compiling cmake v0.1.58
   Compiling equivalent v1.0.3
   Compiling try-lock v0.2.5
   Compiling core-foundation-sys v0.8.7
   Compiling want v0.3.2
   Compiling indexmap v2.14.2
   Compiling hybrid-array v0.4.15
   Compiling aws-lc-sys v0.47.0
   Compiling form_urlencoded v1.2.3
   Compiling tracing-core v0.1.36
   Compiling unicase v2.10.0
   Compiling atomic-waker v1.1.2
   Compiling serde_json v1.0.154
   Compiling mime_guess v2.0.5
   Compiling tracing v0.1.44
   Compiling security-framework-sys v2.17.0
   Compiling core-foundation v0.10.1
   Compiling futures-channel v0.3.34
   Compiling sync_wrapper v1.0.2
   Compiling synstructure v0.14.0
   Compiling tower-layer v0.3.3
   Compiling utf8parse v0.2.2
   Compiling foldhash v0.2.0
   Compiling crc32fast v1.5.6
   Compiling ipnet v2.12.3
   Compiling alloc-no-stdlib v3.0.0
   Compiling rustix v1.1.6
   Compiling base64 v0.23.1
   Compiling getrandom v0.4.3
   Compiling alloc-stdlib v0.3.0
   Compiling security-framework v3.7.0
   Compiling anstyle-parse v1.0.0
   Compiling block-buffer v0.12.1
   Compiling crypto-common v0.2.2
   Compiling hyper v1.13.0
   Compiling tower v0.5.3
   Compiling zerofrom-derive v0.1.8
   Compiling yoke-derive v0.8.4
   Compiling zerovec-derive v0.11.7
   Compiling displaydoc v0.2.7
   Compiling serde_derive v1.0.229
   Compiling hyper-util v0.1.21
   Compiling errno v0.3.15
   Compiling aho-corasick v1.1.5
   Compiling is_terminal_polyfill v1.70.2
   Compiling zerofrom v0.1.8
   Compiling anstyle-query v1.1.5
   Compiling simd-adler32 v0.3.10
   Compiling yoke v0.8.4
   Compiling anyhow v1.0.105
   Compiling const-oid v0.10.3
   Compiling zerovec v0.11.9
   Compiling zerotrie v0.2.5
   Compiling log v0.4.35
   Compiling ryu v1.0.23
   Compiling colorchoice v1.0.5
   Compiling regex-syntax v0.8.12
   Compiling anstyle v1.0.14
   Compiling adler2 v2.0.1
   Compiling thiserror v2.0.21
   Compiling tinystr v0.8.5
   Compiling potential_utf v0.1.6
   Compiling icu_locale_core v2.4.0
   Compiling icu_collections v2.4.0
   Compiling winnow v1.0.5
   Compiling mime v0.3.18
   Compiling miniz_oxide v0.9.1
   Compiling anstream v1.0.0
   Compiling digest v0.11.3
   Compiling icu_provider v2.4.0
   Compiling thiserror-impl v2.0.21
   Compiling icu_normalizer v2.4.0
   Compiling icu_properties v2.4.0
   Compiling regex-automata v0.4.19
   Compiling toml_parser v1.1.7+spec-1.1.0
   Compiling serde_urlencoded v0.7.1
   Compiling brotli-decompressor v6.4.1
   Compiling http-body-util v0.1.5
   Compiling cpufeatures v0.3.1
   Compiling idna_adapter v1.2.2
   Compiling clap_lex v1.1.2
   Compiling idna v1.1.0
   Compiling toml_datetime v1.1.3+spec-1.1.0
   Compiling strsim v0.11.1
   Compiling toml_writer v1.2.0+spec-1.1.0
   Compiling heck v0.5.0
   Compiling twox-hash v2.1.5
   Compiling url v2.5.9
   Compiling fastrand v2.5.0
   Compiling ruzstd v0.9.1
   Compiling tempfile v3.27.0
   Compiling flate2 v1.1.11
   Compiling regex v1.13.2
   Compiling tower-http v0.6.11
   Compiling brotli v9.1.3
   Compiling clap_derive v4.6.9
   Compiling toml_edit v0.25.21+spec-1.1.0
   Compiling clap_builder v4.6.10
   Compiling sha2 v0.11.3
   Compiling similar v3.2.1
   Compiling aiia-ui-lottie v1.9.2 (/private/tmp/readme-replay/ai-intervention-agent/crates/aiia-ui-lottie)
   Compiling clap v4.6.10
   Compiling rustls-webpki v0.103.17
   Compiling tokio-rustls v0.26.6
   Compiling rustls-platform-verifier v0.7.1
   Compiling hyper-rustls v0.27.10
   Compiling reqwest v0.13.5
   Compiling aiia-contract v1.9.2 (/private/tmp/readme-replay/ai-intervention-agent/crates/aiia-contract)
   Compiling xtask v1.9.2 (/private/tmp/readme-replay/ai-intervention-agent/xtask)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 32.70s
     Running `target/debug/xtask build-ui`
==> check the tools
Error: the wasm32 target is not installed. Run `rustup target add wasm32-unknown-unknown`
################ replay 2 (all 12 steps)

==== 01-clone.log
Cloning into '/private/tmp/readme-replay2/ai-intervention-agent'...
done.
Updating files:  94% (5008/5293)
Updating files:  95% (5029/5293)
Updating files:  96% (5082/5293)
Updating files:  97% (5135/5293)
Updating files:  98% (5188/5293)
Updating files:  99% (5241/5293)
Updating files: 100% (5293/5293)
Updating files: 100% (5293/5293), done.

==== 02-rustup-toolchain-install.log
info: using existing install for 1.100.1-aarch64-apple-darwin
info: the active toolchain `1.100.1-aarch64-apple-darwin` has been installed
info: it's active because: overridden by '/private/tmp/readme-replay2/ai-intervention-agent/rust-toolchain.toml'
info: self-update is disabled for this build of rustup
info: any updates to rustup will need to be fetched with your system package manager

==== 03-install-wasm-bindgen-cli.log
    Updating `ustc` index
  Installing wasm-bindgen-cli v0.2.130
    Updating `ustc` index
warning: package `pin-project-lite v0.2.17` in Cargo.lock is yanked in registry `crates-io`
    Updating `ustc` index
   Compiling proc-macro2 v1.0.107
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling libc v0.2.191
   Compiling stable_deref_trait v1.2.1
   Compiling cfg-if v1.0.5
   Compiling serde_core v1.0.229
   Compiling memchr v2.8.3
   Compiling log v0.4.34
   Compiling crossbeam-utils v0.8.23
   Compiling utf_types v1.0.0
   Compiling writeable v0.6.4
   Compiling litemap v0.8.3
   Compiling shlex v2.0.1
   Compiling find-msvc-tools v0.1.15
   Compiling crossbeam-epoch v0.9.21
   Compiling cc v1.10.0
   Compiling utf8_iter v1.1.0
   Compiling bitflags v2.13.2
   Compiling zerocopy v0.8.63
   Compiling crossbeam-deque v0.8.8
   Compiling icu_properties_data v2.4.0
   Compiling icu_normalizer_data v2.4.0
   Compiling syn v3.0.9
   Compiling getrandom v0.2.17
   Compiling rayon-core v1.13.0
   Compiling httparse v1.10.1
   Compiling serde v1.0.229
   Compiling itoa v1.0.18
   Compiling hashbrown v0.17.1
   Compiling autocfg v1.5.1
   Compiling zmij v1.0.23
   Compiling smallvec v1.16.4
   Compiling getrandom v0.4.3
   Compiling unicase v2.10.0
   Compiling equivalent v1.0.3
   Compiling ring v0.17.14
   Compiling zeroize v1.9.1
   Compiling rustix v1.1.6
   Compiling once_cell v1.21.4
   Compiling heck v0.5.0
   Compiling utf8parse v0.2.2
   Compiling rustls-pki-types v1.15.1
   Compiling indexmap v2.14.2
   Compiling anstyle-parse v1.0.0
   Compiling mime_guess v2.0.5
   Compiling num-traits v0.2.19
   Compiling rand_core v0.6.4
   Compiling errno v0.3.14
   Compiling aho-corasick v1.1.5
   Compiling anyhow v1.0.104
   Compiling untrusted v0.9.0
   Compiling foldhash v0.2.0
   Compiling colorchoice v1.0.5
   Compiling anstyle v1.0.14
   Compiling either v1.19.0
   Compiling crc32fast v1.5.3
   Compiling percent-encoding v2.3.2
   Compiling serde_json v1.0.154
   Compiling regex-syntax v0.8.11
   Compiling is_terminal_polyfill v1.70.2
   Compiling anstyle-query v1.1.5
   Compiling synstructure v0.14.0
   Compiling anstream v1.0.0
   Compiling rayon v1.12.0
   Compiling hashbrown v0.16.1
   Compiling ppv-lite86 v0.2.21
   Compiling rand_chacha v0.3.1
   Compiling regex-automata v0.4.18
   Compiling zerofrom-derive v0.1.8
   Compiling zerofrom v0.1.8
   Compiling yoke-derive v0.8.4
   Compiling zerovec-derive v0.11.7
   Compiling displaydoc v0.2.7
   Compiling serde_derive v1.0.229
   Compiling yoke v0.8.4
   Compiling zerovec v0.11.9
   Compiling zerotrie v0.2.5
   Compiling syn v2.0.119
   Compiling safemem v0.3.3
   Compiling tinystr v0.8.5
   Compiling potential_utf v0.1.6
   Compiling adler2 v2.0.1
   Compiling icu_collections v2.4.0
   Compiling icu_locale_core v2.4.0
   Compiling fallible-iterator v0.3.0
   Compiling bytes v1.12.1
   Compiling semver v1.0.28
   Compiling icu_provider v2.4.0
   Compiling leb128fmt v0.1.0
   Compiling icu_properties v2.4.0
   Compiling icu_normalizer v2.4.0
   Compiling fastrand v2.5.0
   Compiling mime v0.3.17
   Compiling simd-adler32 v0.3.10
   Compiling idna_adapter v1.2.2
   Compiling core-foundation-sys v0.8.7
   Compiling alloc-no-stdlib v2.0.4
   Compiling wasm-bindgen-shared v0.2.130
   Compiling rustls v0.23.46
   Compiling alloc-stdlib v0.2.4
   Compiling iana-time-zone v0.1.65
   Compiling idna v1.1.0
   Compiling miniz_oxide v0.9.1
   Compiling walrus-macro v0.26.0
   Compiling tempfile v3.27.0
   Compiling wasmparser v0.245.1
   Compiling wasm-encoder v0.245.1
   Compiling http v1.5.0
   Compiling gimli v0.32.3
   Compiling rustls-webpki v0.103.16
   Compiling buf_redux v0.8.4
   Compiling regex v1.13.1
   Compiling id-arena v2.3.0
   Compiling rand v0.8.8
   Compiling form_urlencoded v1.2.2
   Compiling num_threads v0.1.8
   Compiling num_cpus v1.17.0
   Compiling twoway v0.1.8
   Compiling chunked_transfer v1.5.0
   Compiling powerfmt v0.2.1
   Compiling num-conv v0.2.2
   Compiling base64 v0.23.1
   Compiling subtle v2.6.1
   Compiling strsim v0.11.1
   Compiling quick-error v1.2.3
   Compiling httpdate v1.0.3
   Compiling ascii v1.1.0
   Compiling time-core v0.1.9
   Compiling deranged v0.5.9
   Compiling jiff-core v0.1.1
   Compiling leb128 v0.2.7
   Compiling clap_lex v1.1.1
   Compiling clap_builder v4.6.7
   Compiling tiny_http v0.12.0
   Compiling time v0.3.55
   Compiling walrus v0.27.3
   Compiling jiff v0.2.38
   Compiling multipart v0.18.0
   Compiling ureq-proto v0.6.5
   Compiling threadpool v1.8.1
   Compiling url v2.5.8
   Compiling flate2 v1.1.10
   Compiling chrono v0.4.45
   Compiling env_filter v2.0.0
   Compiling brotli-decompressor v5.0.3
   Compiling clap_derive v4.6.7
   Compiling webpki-roots v1.0.11
   Compiling filetime v0.2.29
   Compiling sha1_smol v1.0.1
   Compiling base64 v0.13.1
   Compiling rustc-demangle v0.1.28
   Compiling utf8-zero v0.8.1
   Compiling base64 v0.22.1
   Compiling wasm-bindgen-cli-support v0.2.130
   Compiling ureq v3.5.0
   Compiling rouille v3.6.2
   Compiling clap v4.6.7
   Compiling env_logger v0.11.11
   Compiling wasm-bindgen-test-shared v0.2.130
   Compiling shlex v1.3.0
   Compiling wasm-bindgen-cli v0.2.130
    Finished `release` profile [optimized] target(s) in 1m 09s
warning: the following packages contain code that will be rejected by a future version of Rust: buf_redux v0.8.4, multipart v0.18.0
note: to see what the problems were, use the option `--future-incompat-report`, or run `cargo report future-incompatibilities --id 1`
  Installing /private/tmp/readme-replay2/root/bin/wasm-bindgen
  Installing /private/tmp/readme-replay2/root/bin/wasm-bindgen-test-runner
  Installing /private/tmp/readme-replay2/root/bin/wasm2es6js
   Installed package `wasm-bindgen-cli v0.2.130` (executables `wasm-bindgen`, `wasm-bindgen-test-runner`, `wasm2es6js`)

==== 04-wasm-opt-present.log
wasm-opt version 134

==== 05-build-ui.log
   Compiling libc v0.2.191
   Compiling proc-macro2 v1.0.107
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling stable_deref_trait v1.2.1
   Compiling shlex v2.0.1
   Compiling find-msvc-tools v0.1.16
   Compiling pkg-config v0.3.34
   Compiling fs_extra v1.3.0
   Compiling dunce v1.0.5
   Compiling memchr v2.8.3
   Compiling pin-project-lite v0.2.19
   Compiling bytes v1.12.2
   Compiling itoa v1.0.19
   Compiling futures-core v0.3.34
   Compiling smallvec v1.16.6
   Compiling aws-lc-rs v1.19.0
   Compiling utf_types v1.0.0
   Compiling writeable v0.6.4
   Compiling litemap v0.8.3
   Compiling once_cell v1.21.4
   Compiling utf8_iter v1.1.0
   Compiling zeroize v1.9.2
   Compiling icu_normalizer_data v2.4.0
   Compiling icu_properties_data v2.4.0
   Compiling http v1.6.0
   Compiling serde_core v1.0.229
   Compiling futures-sink v0.3.34
   Compiling percent-encoding v2.3.2
   Compiling rustls-pki-types v1.16.0
   Compiling slab v0.4.12
   Compiling futures-task v0.3.34
   Compiling syn v3.0.10
   Compiling jobserver v0.1.35
   Compiling mio v1.2.5
   Compiling socket2 v0.6.5
   Compiling bitflags v2.13.2
   Compiling rustls v0.23.46
   Compiling cc v1.12.0
   Compiling futures-io v0.3.34
   Compiling untrusted v0.9.0
   Compiling httparse v1.10.1
   Compiling tokio v1.54.1
   Compiling http-body v1.1.0
   Compiling futures-util v0.3.34
   Compiling core-foundation-sys v0.8.7
   Compiling tower-service v0.3.3
   Compiling zmij v1.0.23
   Compiling hashbrown v0.17.2
   Compiling typenum v1.20.1
   Compiling serde v1.0.229
   Compiling cfg-if v1.0.5
   Compiling subtle v2.6.1
   Compiling try-lock v0.2.5
   Compiling cmake v0.1.58
   Compiling equivalent v1.0.3
   Compiling indexmap v2.14.2
   Compiling hybrid-array v0.4.15
   Compiling want v0.3.2
   Compiling aws-lc-sys v0.47.0
   Compiling form_urlencoded v1.2.3
   Compiling tracing-core v0.1.36
   Compiling unicase v2.10.0
   Compiling atomic-waker v1.1.2
   Compiling serde_json v1.0.154
   Compiling mime_guess v2.0.5
   Compiling tracing v0.1.44
   Compiling security-framework-sys v2.17.0
   Compiling core-foundation v0.10.1
   Compiling futures-channel v0.3.34
   Compiling sync_wrapper v1.0.2
   Compiling base64 v0.23.1
   Compiling tower-layer v0.3.3
   Compiling synstructure v0.14.0
   Compiling getrandom v0.4.3
   Compiling ipnet v2.12.3
   Compiling utf8parse v0.2.2
   Compiling foldhash v0.2.0
   Compiling crc32fast v1.5.6
   Compiling alloc-no-stdlib v3.0.0
   Compiling rustix v1.1.6
   Compiling alloc-stdlib v0.3.0
   Compiling hyper v1.13.0
   Compiling tower v0.5.3
   Compiling anstyle-parse v1.0.0
   Compiling security-framework v3.7.0
   Compiling crypto-common v0.2.2
   Compiling block-buffer v0.12.1
   Compiling errno v0.3.15
   Compiling hyper-util v0.1.21
   Compiling zerofrom-derive v0.1.8
   Compiling yoke-derive v0.8.4
   Compiling zerovec-derive v0.11.7
   Compiling displaydoc v0.2.7
   Compiling serde_derive v1.0.229
   Compiling aho-corasick v1.1.5
   Compiling thiserror v2.0.21
   Compiling winnow v1.0.5
   Compiling zerofrom v0.1.8
   Compiling regex-syntax v0.8.12
   Compiling adler2 v2.0.1
   Compiling yoke v0.8.4
   Compiling mime v0.3.18
   Compiling is_terminal_polyfill v1.70.2
   Compiling zerovec v0.11.9
   Compiling zerotrie v0.2.5
   Compiling anstyle-query v1.1.5
   Compiling simd-adler32 v0.3.10
   Compiling log v0.4.35
   Compiling anyhow v1.0.105
   Compiling ryu v1.0.23
   Compiling tinystr v0.8.5
   Compiling potential_utf v0.1.6
   Compiling colorchoice v1.0.5
   Compiling icu_locale_core v2.4.0
   Compiling icu_collections v2.4.0
   Compiling const-oid v0.10.3
   Compiling anstyle v1.0.14
   Compiling digest v0.11.3
   Compiling anstream v1.0.0
   Compiling toml_parser v1.1.7+spec-1.1.0
   Compiling miniz_oxide v0.9.1
   Compiling regex-automata v0.4.19
   Compiling icu_provider v2.4.0
   Compiling thiserror-impl v2.0.21
   Compiling icu_properties v2.4.0
   Compiling icu_normalizer v2.4.0
   Compiling serde_urlencoded v0.7.1
   Compiling brotli-decompressor v6.4.1
   Compiling http-body-util v0.1.5
   Compiling cpufeatures v0.3.1
   Compiling twox-hash v2.1.5
   Compiling toml_writer v1.2.0+spec-1.1.0
   Compiling heck v0.5.0
   Compiling idna_adapter v1.2.2
   Compiling clap_lex v1.1.2
   Compiling fastrand v2.5.0
   Compiling idna v1.1.0
   Compiling toml_datetime v1.1.3+spec-1.1.0
   Compiling strsim v0.11.1
   Compiling tempfile v3.27.0
   Compiling url v2.5.9
   Compiling clap_builder v4.6.10
   Compiling flate2 v1.1.11
   Compiling brotli v9.1.3
   Compiling toml_edit v0.25.21+spec-1.1.0
   Compiling tower-http v0.6.11
   Compiling clap_derive v4.6.9
   Compiling regex v1.13.2
   Compiling ruzstd v0.9.1
   Compiling sha2 v0.11.3
   Compiling similar v3.2.1
   Compiling aiia-ui-lottie v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-ui-lottie)
   Compiling clap v4.6.10
   Compiling rustls-webpki v0.103.17
   Compiling tokio-rustls v0.26.6
   Compiling rustls-platform-verifier v0.7.1
   Compiling hyper-rustls v0.27.10
   Compiling reqwest v0.13.5
   Compiling aiia-contract v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-contract)
   Compiling xtask v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/xtask)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 34.42s
     Running `target/debug/xtask build-ui`
==> check the tools
  wasm-bindgen 0.2.130 (matches Cargo.lock)
  wasm-opt version 134
==> cargo build (release-wasm)
   Compiling proc-macro2 v1.0.107
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling memchr v2.8.3
   Compiling version_check v0.9.5
   Compiling pin-project-lite v0.2.19
   Compiling thiserror v2.0.21
   Compiling wasm-bindgen-shared v0.2.130
   Compiling serde_core v1.0.229
   Compiling semver v1.0.28
   Compiling futures-core v0.3.34
   Compiling rustversion v1.0.23
   Compiling futures-sink v0.3.34
   Compiling serde v1.0.229
   Compiling rustc_version v0.4.1
   Compiling futures-channel v0.3.34
   Compiling futures-task v0.3.34
   Compiling slab v0.4.12
   Compiling futures-io v0.3.34
   Compiling bumpalo v3.20.4
   Compiling equivalent v1.0.3
   Compiling cfg-if v1.0.5
   Compiling hashbrown v0.17.2
   Compiling stable_deref_trait v1.2.1
   Compiling zmij v1.0.23
   Compiling itoa v1.0.19
   Compiling wasm-bindgen v0.2.130
   Compiling unicode-segmentation v1.13.3
   Compiling serde_json v1.0.154
   Compiling syn v3.0.10
   Compiling syn v2.0.119
   Compiling foldhash v0.2.0
   Compiling proc-macro2-diagnostics v0.11.0
   Compiling indexmap v2.14.2
   Compiling libc v0.2.191
   Compiling convert_case v0.11.0
   Compiling writeable v0.6.4
   Compiling utf_types v1.0.0
   Compiling litemap v0.8.3
   Compiling utf8_iter v1.1.0
   Compiling generic-array v0.14.7
   Compiling unicode-xid v0.2.6
   Compiling or_poisoned v0.1.0
   Compiling paste v1.0.15
   Compiling icu_normalizer_data v2.4.0
   Compiling smallvec v1.16.6
   Compiling icu_properties_data v2.4.0
   Compiling proc-macro-utils v0.10.0
   Compiling const_format_proc_macros v0.2.37
   Compiling slotmap v1.1.1
   Compiling throw_error v0.3.1
   Compiling event-listener v5.4.2
   Compiling rustc-hash v2.1.3
   Compiling konst_macro_rules v0.2.19
   Compiling anyhow v1.0.105
   Compiling rstml v0.13.1
   Compiling camino v1.2.6
   Compiling typenum v1.20.1
   Compiling konst v0.2.20
   Compiling event-listener-strategy v0.5.4
   Compiling reactive_graph v0.2.16
   Compiling server_fn_macro v0.8.12
   Compiling send_wrapper v0.6.0
   Compiling siphasher v1.0.4
   Compiling phf_shared v0.14.0
   Compiling const_format v0.2.37
   Compiling async-lock v3.5.0
   Compiling xxhash-rust v0.8.21
   Compiling guardian v1.3.0
   Compiling percent-encoding v2.3.2
   Compiling fastrand v2.5.0
   Compiling either v1.19.0
   Compiling thiserror v1.0.69
   Compiling phf_generator v0.14.0
   Compiling synstructure v0.14.0
   Compiling wasm-bindgen-macro-support v0.2.130
   Compiling itertools v0.14.0
   Compiling crypto-common v0.1.7
   Compiling block-buffer v0.10.4
   Compiling manyhow-macros v0.14.1
   Compiling tachys v0.2.19
   Compiling prettyplease v0.3.0
   Compiling bytes v1.12.2
   Compiling winnow v1.0.5
   Compiling reactive_stores_macro v0.4.4
   Compiling thiserror-impl v1.0.69
   Compiling serde_derive v1.0.229
   Compiling thiserror-impl v2.0.21
   Compiling futures-macro v0.3.34
   Compiling zerofrom-derive v0.1.8
   Compiling yoke-derive v0.8.4
   Compiling zerovec-derive v0.11.7
   Compiling futures-util v0.3.34
   Compiling displaydoc v0.2.7
   Compiling derive-where v1.7.0
   Compiling zerofrom v0.1.8
   Compiling yoke v0.8.4
   Compiling pin-project-internal v1.2.0
   Compiling zerovec v0.11.9
   Compiling quote-use-macros v0.9.0
   Compiling zerotrie v0.2.5
   Compiling getrandom v0.4.3
   Compiling quote-use v0.9.0
   Compiling tinystr v0.8.5
   Compiling potential_utf v0.1.6
   Compiling toml_parser v1.1.7+spec-1.1.0
   Compiling icu_locale_core v2.4.0
   Compiling icu_collections v2.4.0
   Compiling pin-project v1.2.0
   Compiling async-trait v0.1.92
   Compiling http v1.6.0
   Compiling icu_provider v2.4.0
   Compiling futures-executor v0.3.34
   Compiling oco_ref v0.2.1
   Compiling manyhow v0.14.1
   Compiling futures v0.3.34
   Compiling icu_properties v2.4.0
   Compiling hydration_context v0.3.2
   Compiling icu_normalizer v2.4.0
   Compiling wasm-bindgen-macro v0.2.130
   Compiling digest v0.10.7
   Compiling phf_codegen v0.14.0
   Compiling form_urlencoded v1.2.3
   Compiling either_of v0.1.9
   Compiling cpufeatures v0.2.17
   Compiling server_fn v0.8.13
   Compiling aho-corasick v1.1.5
   Compiling same-file v1.0.6
   Compiling idna_adapter v1.2.2
   Compiling next_tuple v0.1.0
   Compiling idna v1.1.0
   Compiling erased v0.1.2
   Compiling collection_literals v1.0.3
   Compiling drain_filter_polyfill v0.1.3
   Compiling toml_datetime v1.1.3+spec-1.1.0
   Compiling tinyvec v1.13.3
   Compiling js-sys v0.3.107
   Compiling const_str_slice_concat v0.1.0
   Compiling serde_spanned v1.1.3
   Compiling entities v1.0.1
   Compiling html-escape v0.2.15
   Compiling regex-syntax v0.8.12
   Compiling interpolator v0.5.0
   Compiling comrak v1.2.0
   Compiling attribute-derive-macro v0.11.0
   Compiling toml v1.2.3+spec-1.1.0
   Compiling unicode-normalization v0.1.26
   Compiling convert_case v0.6.0
   Compiling url v2.5.9
   Compiling walkdir v2.5.1
   Compiling sha2 v0.10.9
   Compiling regex-automata v0.4.19
   Compiling serde_qs v0.15.0
   Compiling fearless_simd_macros v0.1.0
   Compiling server_fn_macro_default v0.8.6
   Compiling typed-builder-macro v0.23.2
   Compiling leptos_macro v0.8.20
   Compiling fearless_simd v1.3.0
   Compiling base64 v0.22.1
   Compiling const-str v1.1.0
   Compiling base16 v0.2.1
   Compiling pathdiff v0.2.3
   Compiling typed-builder v0.23.2
   Compiling config v0.15.27
   Compiling regex v1.13.2
   Compiling wasm_split_macros v0.2.2
   Compiling leptos_hot_reload v0.8.7
   Compiling uuid v1.29.3
   Compiling attribute-derive v0.11.0
   Compiling caseless v0.2.2
   Compiling phf v0.14.0
   Compiling codee v0.3.5
   Compiling convert_case_extras v0.2.0
   Compiling leptos v0.8.23
   Compiling async-once-cell v0.5.4
   Compiling typed-arena v2.0.2
   Compiling finl_unicode v1.5.1
   Compiling memchr-n v0.1.10
   Compiling wasm_split_helpers v0.2.3
   Compiling leptos_config v0.8.10
   Compiling aiia-types v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-types)
   Compiling web-sys v0.3.107
   Compiling wasm-bindgen-futures v0.4.80
   Compiling any_spawner v0.3.0
   Compiling aiia-ui-core v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-ui-core)
   Compiling aiia-ui-render v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-ui-render)
   Compiling gloo-utils v0.2.0
   Compiling aiia-ui-web v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-ui-web)
   Compiling aiia-ui-lottie v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-ui-lottie)
   Compiling gloo-net v0.6.0
   Compiling reactive_stores v0.4.4
   Compiling wasm-streams v0.5.0
   Compiling leptos_server v0.8.8
   Compiling leptos_dom v0.8.8
   Compiling aiia-ui v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-ui)
    Finished `release-wasm` profile [optimized] target(s) in 1m 02s
  4620646 bytes
==> wasm-bindgen --target web
  app_bg.wasm 1433946 bytes, app.js 137195 bytes
==> wasm-opt -Oz
  app_bg.wasm 1291202 bytes
==> write the files
  /private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent/assets/wasm
  version ceb98b2e588b

file                raw        gzip      brotli
boot.js            1698         906         701
app.js           137195       20183       16606
app_bg.wasm     1291202      505840      402458
total           1430095      526929      419765
budget 430 KB = 430000 bytes brotli: ok
run `cargo xtask size-gate` to enforce the budget

==== 06-install-binary.log
  Installing ai-intervention-agent v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent)
    Updating `ustc` index
   Compiling proc-macro2 v1.0.107
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling libc v0.2.191
   Compiling cfg-if v1.0.5
   Compiling shlex v2.0.1
   Compiling log v0.4.35
   Compiling find-msvc-tools v0.1.16
   Compiling smallvec v1.16.6
   Compiling scopeguard v1.2.0
   Compiling pin-project-lite v0.2.19
   Compiling once_cell v1.21.4
   Compiling stable_deref_trait v1.2.1
   Compiling itoa v1.0.19
   Compiling lock_api v0.4.14
   Compiling bytes v1.12.2
   Compiling futures-core v0.3.34
   Compiling pkg-config v0.3.34
   Compiling dunce v1.0.5
   Compiling parking_lot_core v0.9.12
   Compiling fs_extra v1.3.0
   Compiling bitflags v2.13.2
   Compiling tracing-core v0.1.36
   Compiling memchr v2.8.3
   Compiling litemap v0.8.3
   Compiling http v1.6.0
   Compiling aws-lc-rs v1.19.0
   Compiling writeable v0.6.4
   Compiling syn v3.0.10
   Compiling jobserver v0.1.35
   Compiling syn v2.0.119
   Compiling serde_core v1.0.229
   Compiling cc v1.12.0
   Compiling utf_types v1.0.0
   Compiling typenum v1.20.1
   Compiling errno v0.3.15
   Compiling socket2 v0.6.5
   Compiling mio v1.2.5
   Compiling parking_lot v0.12.5
   Compiling signal-hook-registry v1.4.8
   Compiling http-body v1.1.0
   Compiling utf8_iter v1.1.0
   Compiling cmake v0.1.58
   Compiling httparse v1.10.1
   Compiling slab v0.4.12
   Compiling zeroize v1.9.2
   Compiling futures-task v0.3.34
   Compiling percent-encoding v2.3.2
   Compiling icu_normalizer_data v2.4.0
   Compiling icu_properties_data v2.4.0
   Compiling hybrid-array v0.4.15
   Compiling objc2 v0.6.5
   Compiling core-foundation-sys v0.8.7
   Compiling tower-service v0.3.3
   Compiling rustversion v1.0.23
   Compiling aws-lc-sys v0.47.0
   Compiling rustls-pki-types v1.16.0
   Compiling try-lock v0.2.5
   Compiling zmij v1.0.23
   Compiling hashbrown v0.17.2
   Compiling serde v1.0.229
   Compiling equivalent v1.0.3
   Compiling rustls v0.23.46
   Compiling objc2-encode v4.1.0
   Compiling cmov v0.5.4
   Compiling synstructure v0.14.0
   Compiling getrandom v0.4.3
   Compiling untrusted v0.9.0
   Compiling indexmap v2.14.2
   Compiling ctutils v0.4.8
   Compiling crypto-common v0.2.2
   Compiling block-buffer v0.12.1
   Compiling want v0.3.2
   Compiling form_urlencoded v1.2.3
   Compiling sync_wrapper v1.0.2
   Compiling tracing-attributes v0.1.31
   Compiling tower-layer v0.3.3
   Compiling const-oid v0.10.3
   Compiling zerofrom-derive v0.1.8
   Compiling yoke-derive v0.8.4
   Compiling zerovec-derive v0.11.7
   Compiling displaydoc v0.2.7
   Compiling tokio-macros v2.7.2
   Compiling futures-macro v0.3.34
   Compiling serde_derive v1.0.229
   Compiling tokio v1.54.1
   Compiling tracing v0.1.44
   Compiling serde_json v1.0.154
   Compiling zerofrom v0.1.8
   Compiling yoke v0.8.4
   Compiling futures-util v0.3.34
   Compiling subtle v2.6.1
   Compiling httpdate v1.0.3
   Compiling atomic-waker v1.1.2
   Compiling unicase v2.10.0
   Compiling zerovec v0.11.9
   Compiling zerotrie v0.2.5
   Compiling mime_guess v2.0.5
   Compiling digest v0.11.3
   Compiling encoding_rs v0.8.44
   Compiling aho-corasick v1.1.5
   Compiling tinystr v0.8.5
   Compiling potential_utf v0.1.6
   Compiling icu_locale_core v2.4.0
   Compiling icu_collections v2.4.0
   Compiling cpufeatures v0.3.1
   Compiling spin v0.9.9
   Compiling futures-channel v0.3.34
   Compiling same-file v1.0.6
   Compiling regex-syntax v0.8.12
   Compiling version_check v0.9.5
   Compiling base64 v0.23.1
   Compiling autocfg v1.5.1
   Compiling icu_provider v2.4.0
   Compiling icu_properties v2.4.0
   Compiling icu_normalizer v2.4.0
   Compiling ipnet v2.12.3
   Compiling utf8parse v0.2.2
   Compiling foldhash v0.2.0
   Compiling idna_adapter v1.2.2
   Compiling idna v1.1.0
   Compiling regex-automata v0.4.19
   Compiling anstyle-parse v1.0.0
   Compiling sha2 v0.11.3
   Compiling num-traits v0.2.19
   Compiling multer v3.1.0
   Compiling walkdir v2.5.1
   Compiling hyper v1.13.0
   Compiling tower v0.5.3
   Compiling objc2-core-foundation v0.3.2
   Compiling block2 v0.6.2
   Compiling hyper-util v0.1.21
   Compiling mac-notification-sys v0.6.15
   Compiling security-framework-sys v2.17.0
   Compiling core-foundation v0.10.1
   Compiling http-body-util v0.1.5
   Compiling powerfmt v0.2.1
   Compiling simdutf8 v0.1.5
   Compiling colorchoice v1.0.5
   Compiling anstyle v1.0.14
   Compiling num-conv v0.2.2
   Compiling multiversion_no_op v1.0.0
   Compiling mime v0.3.18
   Compiling cfg_aliases v0.2.2
   Compiling anstyle-query v1.1.5
   Compiling rustix v1.1.6
   Compiling alloc-no-stdlib v3.0.0
   Compiling deranged v0.5.9
   Compiling time-core v0.1.9
   Compiling is_terminal_polyfill v1.70.2
   Compiling crc32fast v1.5.6
   Compiling anstream v1.0.0
   Compiling alloc-stdlib v0.3.0
   Compiling nix v0.31.4
   Compiling time v0.3.55
   Compiling security-framework v3.7.0
   Compiling objc2-foundation v0.3.2
   Compiling rust-embed-utils v8.14.0
   Compiling url v2.5.9
   Compiling uuid v1.29.3
   Compiling winnow v1.0.5
   Compiling adler2 v2.0.1
   Compiling lazy_static v1.5.1
   Compiling fastrand v2.5.0
   Compiling heck v0.5.0
   Compiling clap_lex v1.1.2
   Compiling ryu v1.0.23
   Compiling thiserror v2.0.21
   Compiling anyhow v1.0.105
   Compiling unicode-general-category v1.1.0
   Compiling simd-adler32 v0.3.10
   Compiling strsim v0.11.1
   Compiling miniz_oxide v0.9.1
   Compiling clap_builder v4.6.10
   Compiling toml_parser v1.1.7+spec-1.1.0
   Compiling serde_urlencoded v0.7.1
   Compiling clap_derive v4.6.9
   Compiling sharded-slab v0.1.7
   Compiling tower-http v0.6.11
   Compiling rust-embed-impl v8.14.0
   Compiling brotli-decompressor v6.4.1
   Compiling axum-core v0.5.6
   Compiling matchers v0.2.0
   Compiling flume v0.12.0
   Compiling thiserror-impl v2.0.21
   Compiling axum-macros v0.5.1
   Compiling serde_path_to_error v0.1.20
   Compiling iana-time-zone v0.1.65
   Compiling socket-pktinfo v0.4.2
   Compiling if-addrs v0.15.0
   Compiling tracing-log v0.2.0
   Compiling thread_local v1.1.10
   Compiling tinyvec v1.13.3
   Compiling ai-intervention-agent v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent)
   Compiling matchit v0.8.4
   Compiling toml_datetime v1.1.3+spec-1.1.0
warning: stripping debug info with `rust-objcopy` failed: signal: 6 (SIGABRT)
  |
  = note: dyld[27962]: Library not loaded: @rpath/libLLVM.dylib
            Referenced from: <0CD2A5EB-71C0-36E9-A5D6-21645D10A1A1> /Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/rust-objcopy
            Reason: tried: '/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/../lib/libLLVM.dylib' (no such file), '/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/../lib/libLLVM.dylib' (no such file), '/Users/xiadengma/lib/libLLVM.dylib' (no such file), '/usr/local/lib/libLLVM.dylib' (no such file), '/usr/lib/libLLVM.dylib' (no such file, not in dyld cache)


warning: `ai-intervention-agent` (build script) generated 1 warning
   Compiling nu-ansi-term v0.50.3
   Compiling toml_writer v1.2.0+spec-1.1.0
   Compiling twox-hash v2.1.5
   Compiling tracing-subscriber v0.3.23
   Compiling ruzstd v0.9.1
   Compiling toml_edit v0.25.21+spec-1.1.0
   Compiling unicode-normalization v0.1.26
   Compiling axum v0.8.9
   Compiling mdns-sd v0.22.0
   Compiling chrono v0.4.45
   Compiling tempfile v3.27.0
   Compiling brotli v9.1.3
   Compiling flate2 v1.1.11
   Compiling clap v4.6.10
   Compiling rust-embed v8.14.0
   Compiling regex v1.13.2
   Compiling aiia-types v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-types)
   Compiling hmac v0.13.0
   Compiling notify-rust v4.19.0
   Compiling minijinja v3.1.0
   Compiling rustls-webpki v0.103.17
   Compiling tokio-rustls v0.26.6
   Compiling rustls-platform-verifier v0.7.1
   Compiling hyper-rustls v0.27.10
   Compiling reqwest v0.13.5
warning: stripping debug info with `rust-objcopy` failed: signal: 6 (SIGABRT)
  |
  = note: dyld[35739]: Library not loaded: @rpath/libLLVM.dylib
            Referenced from: <0CD2A5EB-71C0-36E9-A5D6-21645D10A1A1> /Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/rust-objcopy
            Reason: tried: '/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/../lib/libLLVM.dylib' (no such file), '/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/../lib/libLLVM.dylib' (no such file), '/Users/xiadengma/lib/libLLVM.dylib' (no such file), '/usr/local/lib/libLLVM.dylib' (no such file), '/usr/lib/libLLVM.dylib' (no such file, not in dyld cache)


warning: `ai-intervention-agent` (bin "ai-intervention-agent") generated 1 warning
    Finished `release` profile [optimized] target(s) in 3m 29s
  Installing /private/tmp/readme-replay2/root/bin/ai-intervention-agent
   Installed package `ai-intervention-agent v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent)` (executable `ai-intervention-agent`)

==== 07-binary-version.log
ai-intervention-agent 1.9.2

==== 08-alternative-build.log
warning: stripping debug info with `rust-objcopy` failed: signal: 6 (SIGABRT)
  |
  = note: dyld[27962]: Library not loaded: @rpath/libLLVM.dylib
            Referenced from: <0CD2A5EB-71C0-36E9-A5D6-21645D10A1A1> /Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/rust-objcopy
            Reason: tried: '/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/../lib/libLLVM.dylib' (no such file), '/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/../lib/libLLVM.dylib' (no such file), '/Users/xiadengma/lib/libLLVM.dylib' (no such file), '/usr/local/lib/libLLVM.dylib' (no such file), '/usr/lib/libLLVM.dylib' (no such file, not in dyld cache)


warning: `ai-intervention-agent` (build script) generated 1 warning
warning: stripping debug info with `rust-objcopy` failed: signal: 6 (SIGABRT)
  |
  = note: dyld[35739]: Library not loaded: @rpath/libLLVM.dylib
            Referenced from: <0CD2A5EB-71C0-36E9-A5D6-21645D10A1A1> /Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/rust-objcopy
            Reason: tried: '/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/../lib/libLLVM.dylib' (no such file), '/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/../lib/libLLVM.dylib' (no such file), '/Users/xiadengma/lib/libLLVM.dylib' (no such file), '/usr/local/lib/libLLVM.dylib' (no such file), '/usr/lib/libLLVM.dylib' (no such file, not in dyld cache)


warning: `ai-intervention-agent` (bin "ai-intervention-agent") generated 1 warning
    Finished `release` profile [optimized] target(s) in 0.14s

==== 09-python-sdk-client.log
binary /private/tmp/readme-replay2/root/bin/ai-intervention-agent
ok   initialize: protocol 2025-11-25, server AI Intervention Agent MCP 1.9.2
ok   tools/list: ['interactive_feedback'], 22 parameters
ok   resources/read: ['aiia://server/info'], keys ['build', 'error_stats', 'fastmcp', 'interactive_feedback', 'middleware']
ok   empty message: code -32602: Invalid params: Invalid argument: message is empty (a blank message co
ok   tools/call: ['answered with status 200'], '用户输入: typed in the page\n请积极调用 interactive_feedback'
every check holds

==== 10-web-smoke.log
GET / -> 200, 97590 bytes, content-type text/html; charset=utf-8
page names wasm: [] scripts: ['/static/js/mathjax-loader.js', '/static/js/marked.js', '/static/js/prism.min.js']
GET /static/js/mathjax-loader.js -> 200, 1627 bytes, application/javascript; charset=utf-8
GET /static/js/marked.js -> 200, 47956 bytes, application/javascript; charset=utf-8
GET /static/js/prism.min.js -> 200, 24821 bytes, application/javascript; charset=utf-8
GET /static/js/wasm/boot.js -> 200, 1698 bytes, application/javascript; charset=utf-8
GET /static/js/wasm/app_bg.wasm -> 200, 1291202 bytes, application/wasm
GET /api/health -> 200 b'{"status":"ok","version":"1.9.2"}\n'
process ended with 0
WEB SMOKE OK

==== 11-strip-workaround-product.log
sysroot: /Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin
     Removed 32 files, 226.7MiB total
start 03:02:34
   Compiling ai-intervention-agent v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent)
    Finished `release` profile [optimized] target(s) in 2m 16s
cargo exit 0
end 03:04:51
-rwxr-xr-x  1 xiadengma  wheel  23479400 Dec  7 03:02 /private/tmp/readme-replay2/binary-without-workaround
-rwxr-xr-x  1 xiadengma  wheel  20378816 Dec  7 03:04 target/release/ai-intervention-agent
     255
   19778
ai-intervention-agent 1.9.2
script exit 0

==== 12-fix-block.log
--- before the fix
/opt/homebrew/Cellar/rust/1.100.1
--- the block of the page
/Users/xiadengma/.rustup/toolchains/1.100.1-aarch64-apple-darwin
build-ui start 03:11:50
   Compiling aws-lc-sys v0.47.0
   Compiling aws-lc-rs v1.19.0
   Compiling rustls v0.23.46
   Compiling rustls-webpki v0.103.17
   Compiling tokio-rustls v0.26.6
   Compiling rustls-platform-verifier v0.7.1
   Compiling hyper-rustls v0.27.10
   Compiling reqwest v0.13.5
   Compiling aiia-contract v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/aiia-contract)
   Compiling xtask v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/xtask)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 17.84s
     Running `target/debug/xtask build-ui`
==> check the tools
  wasm-bindgen 0.2.130 (matches Cargo.lock)
  wasm-opt version 134
==> cargo build (release-wasm)
    Finished `release-wasm` profile [optimized] target(s) in 0.26s
  4620646 bytes
==> wasm-bindgen --target web
  app_bg.wasm 1433946 bytes, app.js 137195 bytes
==> wasm-opt -Oz
  app_bg.wasm 1291202 bytes
==> write the files
  /private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent/assets/wasm
  version ceb98b2e588b

file                raw        gzip      brotli
boot.js            1698         906         701
app.js           137195       20183       16606
app_bg.wasm     1291202      505840      402458
total           1430095      526929      419765
budget 430 KB = 430000 bytes brotli: ok
run `cargo xtask size-gate` to enforce the budget
build-ui exit 0
install start 03:12:34
  Installing ai-intervention-agent v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent)
    Updating `ustc` index
   Compiling aws-lc-sys v0.47.0
   Compiling mac-notification-sys v0.6.15
   Compiling ai-intervention-agent v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent)
   Compiling notify-rust v4.19.0
   Compiling aws-lc-rs v1.19.0
   Compiling rustls v0.23.46
   Compiling rustls-webpki v0.103.17
   Compiling tokio-rustls v0.26.6
   Compiling rustls-platform-verifier v0.7.1
   Compiling hyper-rustls v0.27.10
   Compiling reqwest v0.13.5
    Finished `release` profile [optimized] target(s) in 2m 56s
  Installing /private/tmp/readme-replay2/root-fix/bin/ai-intervention-agent
   Installed package `ai-intervention-agent v1.9.2 (/private/tmp/readme-replay2/ai-intervention-agent/crates/ai-intervention-agent)` (executable `ai-intervention-agent`)
warning: be sure to add `/private/tmp/readme-replay2/root-fix/bin` to your PATH to be able to run the installed binaries
install exit 0
install end 03:15:31
-rwxr-xr-x  1 xiadengma  wheel  20378816 Dec  7 03:15 /private/tmp/readme-replay2/root-fix/bin/ai-intervention-agent
ai-intervention-agent 1.9.2
script exit 0
