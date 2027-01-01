# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [11.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v11.0.0...v11.0.1) - 2027-01-01

### Other

- avoid a bounds check per line in generate_lookup_table ([#558](https://github.com/oxc-project/oxc-sourcemap/pull/558))
- *(deps)* update rust crate rustc-hash to v2.1.5 ([#556](https://github.com/oxc-project/oxc-sourcemap/pull/556))
- *(deps)* update napi ([#553](https://github.com/oxc-project/oxc-sourcemap/pull/553))
- *(benchmark)* replace CodSpeed with Seabed's Valgrind cycle estimates ([#550](https://github.com/oxc-project/oxc-sourcemap/pull/550))
- *(benchmark)* count instructions with Seabed ([#548](https://github.com/oxc-project/oxc-sourcemap/pull/548))

## [11.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v10.0.1...v11.0.0) - 2026-12-01

### Added

- _(decode)_ [**breaking**] support index maps ([#537](https://github.com/oxc-project/oxc-sourcemap/pull/537))
- make scope information in `ConcatSourceMapBuilder` opt-in ([#524](https://github.com/oxc-project/oxc-sourcemap/pull/524))
- [**breaking**] support ECMA-426 scopes and ranges ([#523](https://github.com/oxc-project/oxc-sourcemap/pull/523))

### Fixed

- _(scopes)_ [**breaking**] follow the scopes proposal grammar ([#538](https://github.com/oxc-project/oxc-sourcemap/pull/538))
- _(decode)_ ignore a debugId that is not a UUID ([#536](https://github.com/oxc-project/oxc-sourcemap/pull/536))
- _(decode)_ [**breaking**] follow the ECMA-426 mappings grammar ([#535](https://github.com/oxc-project/oxc-sourcemap/pull/535))
- ignore names on unmapped tokens in the concat name baseline ([#532](https://github.com/oxc-project/oxc-sourcemap/pull/532))

### Other

- Revert "fix(decode): ignore a debugId that is not a UUID ([#536](https://github.com/oxc-project/oxc-sourcemap/pull/536))" ([#542](https://github.com/oxc-project/oxc-sourcemap/pull/542))
- move unit tests to integration tests ([#541](https://github.com/oxc-project/oxc-sourcemap/pull/541))
- _(encode)_ escape long strings in chunks instead of reserving 6x their size ([#519](https://github.com/oxc-project/oxc-sourcemap/pull/519))

## [10.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v10.0.0...v10.0.1) - 2026-11-26

### Fixed

- _(napi)_ type `sources` as `Array<string | null>` ([#527](https://github.com/oxc-project/oxc-sourcemap/pull/527))

## [10.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v9.0.0...v10.0.0) - 2026-11-10

### Added

- add `LookupCursor` for sequential token lookups ([#501](https://github.com/oxc-project/oxc-sourcemap/pull/501))
- add `Token::unmapped` ([#487](https://github.com/oxc-project/oxc-sourcemap/pull/487))

### Fixed

- include benchmark fixtures in published crate ([#510](https://github.com/oxc-project/oxc-sourcemap/pull/510))
- _(decode)_ reject overflowing mapping values ([#512](https://github.com/oxc-project/oxc-sourcemap/pull/512))
- [**breaking**] support null source names ([#504](https://github.com/oxc-project/oxc-sourcemap/pull/504))
- _(concat)_ retain mapped coordinates across unmapped segments ([#498](https://github.com/oxc-project/oxc-sourcemap/pull/498))

### Other

- align owned iterators and clarify ownership ([#511](https://github.com/oxc-project/oxc-sourcemap/pull/511))
- _(deps)_ remove unmaintained pin-utils ([#508](https://github.com/oxc-project/oxc-sourcemap/pull/508))
- _(bench)_ stabilize CodSpeed measurements ([#507](https://github.com/oxc-project/oxc-sourcemap/pull/507))
- _(decode)_ borrow nested JSON strings ([#505](https://github.com/oxc-project/oxc-sourcemap/pull/505))
- _(encode)_ optimize single line breaks ([#506](https://github.com/oxc-project/oxc-sourcemap/pull/506))
- _(concat)_ search only for missing chunk baseline IDs ([#500](https://github.com/oxc-project/oxc-sourcemap/pull/500))

## [9.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v8.1.2...v9.0.0) - 2026-09-25

### Added

- [**breaking**] adopt ignoreList with legacy Google fallback ([#470](https://github.com/oxc-project/oxc-sourcemap/pull/470))
- add source map composition ([#468](https://github.com/oxc-project/oxc-sourcemap/pull/468))

### Fixed

- allow sourcemap serialization to exceed capacity estimates ([#473](https://github.com/oxc-project/oxc-sourcemap/pull/473))
- handle Unicode boundaries in sourcemap visualization ([#472](https://github.com/oxc-project/oxc-sourcemap/pull/472))

### Other

- _(deps)_ upgrade Cargo dependencies ([#476](https://github.com/oxc-project/oxc-sourcemap/pull/476))
- simplify Rust code across the codebase ([#475](https://github.com/oxc-project/oxc-sourcemap/pull/475))
- remove redundant sourcemap builder allocations ([#474](https://github.com/oxc-project/oxc-sourcemap/pull/474))
- _(deps)_ update napi ([#469](https://github.com/oxc-project/oxc-sourcemap/pull/469))
- _(deps)_ update napi ([#465](https://github.com/oxc-project/oxc-sourcemap/pull/465))
- _(deps)_ update napi ([#463](https://github.com/oxc-project/oxc-sourcemap/pull/463))
- _(deps)_ update napi to v3.12.5 ([#462](https://github.com/oxc-project/oxc-sourcemap/pull/462))
- _(deps)_ update rust crate json-escape-simd to v3.1.2 ([#458](https://github.com/oxc-project/oxc-sourcemap/pull/458))
- _(deps)_ update napi to v3.12.4 ([#457](https://github.com/oxc-project/oxc-sourcemap/pull/457))
- _(deps)_ update napi ([#456](https://github.com/oxc-project/oxc-sourcemap/pull/456))
- _(deps)_ update dependency dprint-markdown to v0.23.2 ([#447](https://github.com/oxc-project/oxc-sourcemap/pull/447))
- _(deps)_ update rust crate napi to v3.12.2 ([#444](https://github.com/oxc-project/oxc-sourcemap/pull/444))
- reduce Rust dev debug info ([#440](https://github.com/oxc-project/oxc-sourcemap/pull/440))

## [8.1.2](https://github.com/oxc-project/oxc-sourcemap/compare/v8.1.1...v8.1.2) - 2026-07-19

### Other

- add fast path for 4 / 5 segments ([#420](https://github.com/oxc-project/oxc-sourcemap/pull/420))
- add encode mappings fast path ([#421](https://github.com/oxc-project/oxc-sourcemap/pull/421))
- update sponsor section ([#417](https://github.com/oxc-project/oxc-sourcemap/pull/417))

## [8.1.1](https://github.com/oxc-project/oxc-sourcemap/compare/v8.1.0...v8.1.1) - 2026-07-12

### Fixed

- clippy 1.97 `byte_char_slices` error ([#408](https://github.com/oxc-project/oxc-sourcemap/pull/408))

### Other

- bump MSRV to 1.95.0 ([#409](https://github.com/oxc-project/oxc-sourcemap/pull/409))
- restore rust-sourcemap license attribution ([#406](https://github.com/oxc-project/oxc-sourcemap/pull/406))
- _(deps)_ update rust crates ([#405](https://github.com/oxc-project/oxc-sourcemap/pull/405))
- _(deps)_ update rust crate napi to v3.10.3 ([#402](https://github.com/oxc-project/oxc-sourcemap/pull/402))
- _(deps)_ update rust crate napi to v3.10.2 ([#401](https://github.com/oxc-project/oxc-sourcemap/pull/401))
- normalize README sponsor section ([#397](https://github.com/oxc-project/oxc-sourcemap/pull/397))

## [8.1.0](https://github.com/oxc-project/oxc-sourcemap/compare/v8.0.2...v8.1.0) - 2026-07-03

### Added

- add lookup_token_approx for lossless sourcemap composition ([#392](https://github.com/oxc-project/oxc-sourcemap/pull/392))

### Fixed

- reserve capacity for the first token's VLQ fields when serializing ([#394](https://github.com/oxc-project/oxc-sourcemap/pull/394))

### Other

- configure clippy exported api lint ([#395](https://github.com/oxc-project/oxc-sourcemap/pull/395))
- binary-search lookup_token by dst_col only ([#385](https://github.com/oxc-project/oxc-sourcemap/pull/385))
- speed up VLQ mappings decode ([#393](https://github.com/oxc-project/oxc-sourcemap/pull/393))
- _(deps)_ update napi to v3.10.0 ([#391](https://github.com/oxc-project/oxc-sourcemap/pull/391))
- _(deps)_ update napi to v3.9.4 ([#379](https://github.com/oxc-project/oxc-sourcemap/pull/379))
- return impl ExactSizeIterator from the slice-backed accessors ([#377](https://github.com/oxc-project/oxc-sourcemap/pull/377))

## [8.0.2](https://github.com/oxc-project/oxc-sourcemap/compare/v8.0.1...v8.0.2) - 2026-06-20

### Other

- clean up tests and reach full coverage ([#371](https://github.com/oxc-project/oxc-sourcemap/pull/371))
- _(concat)_ add owned-merge to ConcatSourceMapBuilder ([#368](https://github.com/oxc-project/oxc-sourcemap/pull/368))

## [8.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v8.0.0...v8.0.1) - 2026-06-15

### Other

- simplify SourceMapBuilder string storage ([#361](https://github.com/oxc-project/oxc-sourcemap/pull/361))

## [8.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v7.0.0...v8.0.0) - 2026-06-15

### Other

- clean up sourcemap internals ([#359](https://github.com/oxc-project/oxc-sourcemap/pull/359))
- _(deps)_ update rust crates to v1.48.0 ([#357](https://github.com/oxc-project/oxc-sourcemap/pull/357))
- _(deps)_ update napi to v3.9.2 ([#355](https://github.com/oxc-project/oxc-sourcemap/pull/355))
- _(builder)_ [**breaking**] borrow inputs instead of cloning for zero-copy build ([#353](https://github.com/oxc-project/oxc-sourcemap/pull/353))

## [7.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v6.1.1...v7.0.0) - 2026-05-26

### Added

- [**breaking**] add OwnedSourceMap wrapper for downstream owned-only use ([#334](https://github.com/oxc-project/oxc-sourcemap/pull/334))

### Other

- _(visualizer)_ fix O(n²) chars().nth scan and reduce allocations ([#344](https://github.com/oxc-project/oxc-sourcemap/pull/344))
- _(decode)_ skip `,`/`;` pre-scan for large mappings, keep exact scan for small ([#343](https://github.com/oxc-project/oxc-sourcemap/pull/343))
- _(concat)_ hoist per-token chunk state out of the per-iteration closure ([#331](https://github.com/oxc-project/oxc-sourcemap/pull/331))
- add synthesized real_xlarge fixture ([#328](https://github.com/oxc-project/oxc-sourcemap/pull/328))

## [6.1.1](https://github.com/oxc-project/oxc-sourcemap/compare/v6.1.0...v6.1.1) - 2026-03-24

### Fixed

- escape `file` and `sourceRoot` fields ([#294](https://github.com/oxc-project/oxc-sourcemap/pull/294))

## [6.1.0](https://github.com/oxc-project/oxc-sourcemap/compare/v6.0.2...v6.1.0) - 2026-03-20

### Added

- omit `sourcesContent` if all of the values are null ([#287](https://github.com/oxc-project/oxc-sourcemap/pull/287))

### Fixed

- encode `sourcesContent` null as raw `null` instead of quoted string ([#291](https://github.com/oxc-project/oxc-sourcemap/pull/291))

### Other

- avoid temporary `Vec` in `ConcatSourceMapBuilder::add_sourcemap` ([#290](https://github.com/oxc-project/oxc-sourcemap/pull/290))
- combine `source_contents` scans in `encode_to_string` ([#289](https://github.com/oxc-project/oxc-sourcemap/pull/289))
- avoid double Arc allocation in `add_source_and_content` ([#288](https://github.com/oxc-project/oxc-sourcemap/pull/288))
- apply cargo shear --fix ([#285](https://github.com/oxc-project/oxc-sourcemap/pull/285))

## [6.0.2](https://github.com/oxc-project/oxc-sourcemap/compare/v6.0.1...v6.0.2) - 2026-02-08

### Other

- _(decode)_ single-pass mapping parser ([#268](https://github.com/oxc-project/oxc-sourcemap/pull/268))
- improve simple benchmark representativeness ([#266](https://github.com/oxc-project/oxc-sourcemap/pull/266))

## [6.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v6.0.0...v6.0.1) - 2025-11-06

### Other

- _(deps)_ bump napi; bump msrv to 1.88.0 for napi ([#213](https://github.com/oxc-project/oxc-sourcemap/pull/213))

## [6.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v5.0.1...v6.0.0) - 2025-10-15

### Other

- loosen the type constraint on set_sources ([#199](https://github.com/oxc-project/oxc-sourcemap/pull/199))

## [5.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v5.0.0...v5.0.1) - 2025-10-15

### Fixed

- remove debug_assert in sourcemap encoding ([#197](https://github.com/oxc-project/oxc-sourcemap/pull/197))

## [5.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v4.2.1...v5.0.0) - 2025-10-14

### Added

- integrate tc39/source-map-tests for spec compliance testing ([#190](https://github.com/oxc-project/oxc-sourcemap/pull/190))

### Other

- bump json-escape-simd ([#195](https://github.com/oxc-project/oxc-sourcemap/pull/195))
- _(deps)_ lock file maintenance rust crates ([#194](https://github.com/oxc-project/oxc-sourcemap/pull/194))
- remove token equality check from encoding hot loop ([#189](https://github.com/oxc-project/oxc-sourcemap/pull/189))
- optimize VLQ decode and capacity estimation

## [4.2.1](https://github.com/oxc-project/oxc-sourcemap/compare/v4.2.0...v4.2.1) - 2025-09-27

### Other

- reduce memory usage by replacing Vec<Token> with Box<[Token]>
- replace !0 with INVALID_ID constant for better readability ([#175](https://github.com/oxc-project/oxc-sourcemap/pull/175))
- remove outdated comment for `TokenChunk`

## [4.2.0](https://github.com/oxc-project/oxc-sourcemap/compare/v4.1.6...v4.2.0) - 2025-09-26

### Added

- reduce peak memory usage with `.shrink_to_fit()` ([#172](https://github.com/oxc-project/oxc-sourcemap/pull/172))

## [4.1.6](https://github.com/oxc-project/oxc-sourcemap/compare/v4.1.5...v4.1.6) - 2025-09-25

### Fixed

- take `;` into account when estimating mappings length ([#167](https://github.com/oxc-project/oxc-sourcemap/pull/167))

### Other

- tweak `x_google_ignore_list` comment and add assertion ([#168](https://github.com/oxc-project/oxc-sourcemap/pull/168))

## [4.1.5](https://github.com/oxc-project/oxc-sourcemap/compare/v4.1.4...v4.1.5) - 2025-09-24

### Fixed

- x_google_ignoreList encode format ([#165](https://github.com/oxc-project/oxc-sourcemap/pull/165))

## [4.1.4](https://github.com/oxc-project/oxc-sourcemap/compare/v4.1.3...v4.1.4) - 2025-09-24

### Other

- reduce string allocation in sourcemap encoding ([#163](https://github.com/oxc-project/oxc-sourcemap/pull/163))

## [4.1.3](https://github.com/oxc-project/oxc-sourcemap/compare/v4.1.2...v4.1.3) - 2025-09-23

### Other

- use simd optimized json string escape impl ([#158](https://github.com/oxc-project/oxc-sourcemap/pull/158))
- enable fat lto in bench profile ([#161](https://github.com/oxc-project/oxc-sourcemap/pull/161))

## [4.1.2](https://github.com/oxc-project/oxc-sourcemap/compare/v4.1.1...v4.1.2) - 2025-09-18

### Other

- simplify LineLookupTable structure ([#151](https://github.com/oxc-project/oxc-sourcemap/pull/151))
- remove sort in generate_lookup_table ([#150](https://github.com/oxc-project/oxc-sourcemap/pull/150))

## [4.1.1](https://github.com/oxc-project/oxc-sourcemap/compare/v4.1.0...v4.1.1) - 2025-09-11

### Other

- _(sourcemap)_ optimize escape_json_string to avoid serde overhead ([#141](https://github.com/oxc-project/oxc-sourcemap/pull/141))

## [4.1.0](https://github.com/oxc-project/oxc-sourcemap/compare/v4.0.5...v4.1.0) - 2025-08-18

### Added

- add `SourcemapVisualizer::get_url` method ([#126](https://github.com/oxc-project/oxc-sourcemap/pull/126))

## [4.0.5](https://github.com/oxc-project/oxc-sourcemap/compare/v4.0.4...v4.0.5) - 2025-08-03

### Other

- make `Token` Copy ([#108](https://github.com/oxc-project/oxc-sourcemap/pull/108))
- change some APIs to return `&Arc<str>` ([#107](https://github.com/oxc-project/oxc-sourcemap/pull/107))

## [4.0.4](https://github.com/oxc-project/oxc-sourcemap/compare/v4.0.3...v4.0.4) - 2025-07-31

### Fixed

- fix

### Other

- change some APIs to return `&Arc<str>` ([#105](https://github.com/oxc-project/oxc-sourcemap/pull/105))
- avoid string allocation in `SourceMapBuilder::add_name` ([#103](https://github.com/oxc-project/oxc-sourcemap/pull/103))
- add [bench] to Cargo.toml
- add benchmark ([#100](https://github.com/oxc-project/oxc-sourcemap/pull/100))

## [4.0.3](https://github.com/oxc-project/oxc-sourcemap/compare/v4.0.2...v4.0.3) - 2025-07-28

### Other

- remove outdated text from README ([#95](https://github.com/oxc-project/oxc-sourcemap/pull/95))
- _(deps)_ lock file maintenance ([#97](https://github.com/oxc-project/oxc-sourcemap/pull/97))
- _(justfile)_ add `dprint` ([#94](https://github.com/oxc-project/oxc-sourcemap/pull/94))
- add auto format ([#92](https://github.com/oxc-project/oxc-sourcemap/pull/92))

# Changelog

All notable changes to this package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project does not adhere to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) until v1.0.0.

## [4.0.2](https://github.com/oxc-project/oxc-sourcemap/compare/v4.0.1...v4.0.2) - 2025-07-18

### Other

- return `&Arc<str>` instead `&str` for source content ([#88](https://github.com/oxc-project/oxc-sourcemap/pull/88))
- reduce size of token from 32 bytes to 24 ([#86](https://github.com/oxc-project/oxc-sourcemap/pull/86))

## [4.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v4.0.0...v4.0.1) - 2025-07-18

### Other

- _(deps)_ napi v3 ([#84](https://github.com/oxc-project/oxc-sourcemap/pull/84))

## [4.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v3.0.2...v4.0.0) - 2025-07-17

### Other

- _(deps)_ bump deps ([#83](https://github.com/oxc-project/oxc-sourcemap/pull/83))
- remove `rayon` feature ([#81](https://github.com/oxc-project/oxc-sourcemap/pull/81))

## [3.0.2](https://github.com/oxc-project/oxc-sourcemap/compare/v3.0.1...v3.0.2) - 2025-05-19

### Other

- napi beta

## [3.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v3.0.0...v3.0.1) - 2025-05-10

### Fixed

- sources_content should be Vec<Option<Arc<str>>> ([#50](https://github.com/oxc-project/oxc-sourcemap/pull/50))

## [3.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v2.0.2...v3.0.0) - 2025-03-03

### Added

- support `x_google_ignoreList` in more places ([#30](https://github.com/oxc-project/oxc-sourcemap/pull/30))

## [2.0.2](https://github.com/oxc-project/oxc-sourcemap/compare/v2.0.1...v2.0.2) - 2025-02-22

### Other

- Rust Edition 2024 ([#24](https://github.com/oxc-project/oxc-sourcemap/pull/24))

## [2.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v2.0.0...v2.0.1) - 2025-02-21

### Other

- include build.rs

## [2.0.0](https://github.com/oxc-project/oxc-sourcemap/compare/v1.0.7...v2.0.0) - 2025-02-21

### Fixed

- broken cargo features

## [1.0.7](https://github.com/oxc-project/oxc-sourcemap/compare/v1.0.6...v1.0.7) - 2025-02-11

### Fixed

- add napi build.rs (#19)

## [1.0.6](https://github.com/oxc-project/oxc-sourcemap/compare/v1.0.5...v1.0.6) - 2024-12-15

### Fixed

- handle non existing token position in visualizer (#14)

## [1.0.5](https://github.com/oxc-project/oxc-sourcemap/compare/v1.0.4...v1.0.5) - 2024-12-11

### Fixed

- _(lookup_token)_ should be None if original tokens hasn't the line (#9)

## [1.0.4](https://github.com/oxc-project/oxc-sourcemap/compare/v1.0.3...v1.0.4) - 2024-12-10

### Fixed

- fix wrong source id when concatenating empty source map (#7)

### Other

- update README

## [1.0.3](https://github.com/oxc-project/oxc-sourcemap/compare/v1.0.2...v1.0.3) - 2024-12-03

### Other

- rename feature `concurrent` to `rayon`

## [1.0.2](https://github.com/oxc-project/oxc-sourcemap/compare/v1.0.1...v1.0.2) - 2024-12-03

### Other

- `pub mod napi`

## [1.0.1](https://github.com/oxc-project/oxc-sourcemap/compare/v1.0.0...v1.0.1) - 2024-12-03

### Other

- remove unused lint
- add `napi` feature

## [0.37.0] - 2024-11-21

### Bug Fixes

- 3d66929 sourcemap: Improve source map visualizer (#7386) (Hiroshi Ogawa)

## [0.31.0] - 2024-10-08

### Features

- f6e42b6 sourcemap: Add support for sourcemap debug IDs (#6221) (Tim Fish)

## [0.30.4] - 2024-09-28

### Bug Fixes

- 6f98aad sourcemap: Align sourcemap type with Rollup (#6133) (Boshen)

## [0.29.0] - 2024-09-13

### Performance

- d18c896 rust: Use `cow_utils` instead (#5664) (dalaoshu)

## [0.28.0] - 2024-09-11

### Documentation

- fefbbc1 sourcemap: Add trailing newline to README (#5539) (overlookmotel)

## [0.24.3] - 2024-08-18

### Refactor

- 5fd1701 sourcemap: Lower the `msrv`. (#4873) (rzvxa)

## [0.24.0] - 2024-08-08

### Features

- e42ac3a sourcemap: Add `ConcatSourceMapBuilder::from_sourcemaps` (#4639) (overlookmotel)

### Performance

- ff43dff sourcemap: Speed up VLQ encoding (#4633) (overlookmotel)
- a330773 sourcemap: Reduce string copying in `ConcatSourceMapBuilder` (#4638) (overlookmotel)
- 372316b sourcemap: `ConcatSourceMapBuilder` extend `source_contents` in separate loop (#4634) (overlookmotel)
- c7f1d48 sourcemap: Keep local copy of previous token in VLQ encode (#4596) (overlookmotel)
- 590d795 sourcemap: Shorten main loop encoding VLQ (#4586) (overlookmotel)

## [0.23.1] - 2024-08-06

### Features

- e42ac3a sourcemap: Add `ConcatSourceMapBuilder::from_sourcemaps` (#4639) (overlookmotel)

### Performance

- ff43dff sourcemap: Speed up VLQ encoding (#4633) (overlookmotel)
- a330773 sourcemap: Reduce string copying in `ConcatSourceMapBuilder` (#4638) (overlookmotel)
- 372316b sourcemap: `ConcatSourceMapBuilder` extend `source_contents` in separate loop (#4634) (overlookmotel)
- c7f1d48 sourcemap: Keep local copy of previous token in VLQ encode (#4596) (overlookmotel)
- 590d795 sourcemap: Shorten main loop encoding VLQ (#4586) (overlookmotel)

## [0.23.0] - 2024-08-01

- 27fd062 sourcemap: [**BREAKING**] Avoid passing `Result`s (#4541) (overlookmotel)

### Performance

- d00014e sourcemap: Elide bounds checks in VLQ encoding (#4583) (overlookmotel)
- 1fd9dd0 sourcemap: Use simd to escape JSON string (#4487) (Brooooooklyn)

### Refactor

- 7c42ffc sourcemap: Align Base64 chars lookup table to cache line (#4535) (overlookmotel)

## [0.22.1] - 2024-07-27

### Bug Fixes

- 5db7bed sourcemap: Fix pre-calculation of required segments for building JSON (#4490) (overlookmotel)

### Performance

- 705e19f sourcemap: Reduce memory copies encoding JSON (#4489) (overlookmotel)
- 4d10c6c sourcemap: Pre allocate String buf while encoding (#4476) (Brooooooklyn)

### Refactor

- c958a55 sourcemap: `push_list` method for building JSON (#4486) (overlookmotel)

## [0.22.0] - 2024-07-23

### Bug Fixes

- 4cd5df0 sourcemap: Avoid negative line if token_chunks has same prev_dst_line (#4348) (underfin)

## [0.21.0] - 2024-07-18

### Features

- 205c259 sourcemap: Support SourceMapBuilder#token_chunks (#4220) (underfin)

## [0.16.0] - 2024-06-26

### Features

- 01572f0 sourcemap: Impl `std::fmt::Display` for `Error` (#3902) (DonIsaac)- d3cd3ea Oxc transform binding (#3896) (underfin)

## [0.13.1] - 2024-05-22

### Features

- 90d2d09 sourcemap: Add Sourcemap#from_json method (#3361) (underfin)

### Bug Fixes

- 899a52b Fix some nightly warnings (Boshen)

## [0.13.0] - 2024-05-14

### Features

- f6daf0b sourcemap: Add feature "sourcemap_concurrent" (Boshen)
- 7363e14 sourcemap: Add "rayon" feature (#3198) (Boshen)

## [0.12.3] - 2024-04-11

### Features

- 8662f4f sourcemap: Add x_google_ignoreList (#2928) (underfin)
- 5cb3991 sourcemap: Add sourceRoot (#2926) (underfin)

## [0.12.2] - 2024-04-08

### Features

- 96f02e6 sourcemap: Optional JSONSourceMap fields (#2910) (underfin)
- d87cf17 sourcemap: Add methods to mutate SourceMap (#2909) (underfin)
- 74aca1c sourcemap: Add SourceMapBuilder file (#2908) (underfin)

## [0.12.1] - 2024-04-03

### Bug Fixes

- 28fae2e sourcemap: Using serde_json::to_string to quote sourcemap string (#2889) (underfin)

## [0.11.0] - 2024-03-30

### Features

- b199cb8 Add oxc sourcemap crate (#2825) (underfin)

### Bug Fixes

- 6177c2f codegen: Sourcemap token name should be original name (#2843) (underfin)
