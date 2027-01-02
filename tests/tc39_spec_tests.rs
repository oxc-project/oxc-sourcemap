//! Runs the tc39 source map test suites (<https://github.com/tc39/source-map-tests>), which
//! `just init` and CI clone into `tests/source-map-tests`:
//!
//! * The interpreting suites (`source-map-spec-tests.json` and the Range Mappings proposal's
//!   `range-mappings-proposal-tests.json`) parse each source map, check that it is rejected exactly
//!   when it is invalid, and run the test's lookups on valid ones.
//! * The decoding suites (`decoding/<proposal>/*.map`) decode each source map, including its scope
//!   information, into a Decoded Source Map Record and compare it with the `.golden` file.

use std::{
    fs,
    path::{Path, PathBuf},
};

use oxc_sourcemap::{
    GeneratedRange, OriginalScope, ScopeDecodeMode, ScopeInfo, SourceMap, StackFrameType,
};
use serde::Deserialize;
use serde_json::{Value, json};

/// The cloned test suite, or `None` to skip the tests when it is missing outside of CI.
fn suite_dir() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/source-map-tests");
    if dir.exists() {
        return Some(dir);
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "clone https://github.com/tc39/source-map-tests into tests/source-map-tests"
    );
    #[expect(clippy::print_stderr)]
    {
        eprintln!("skipped: run `just init` to clone the tc39 source map tests");
    }
    None
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Fail with every failure at once, after checking that `count` tests ran.
fn assert_passed(suite: &str, count: usize, failures: &[String]) {
    assert!(count > 0, "{suite}: no tests found");
    assert!(
        failures.is_empty(),
        "{suite}: {} of {count} tests failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The URL of a source, as the spec's DecodeSourceMapSources resolves it with `sourceRoot`
/// (without a base URL).
fn source_url(map: &SourceMap<'_>, source_index: u32) -> Option<String> {
    let source = map.get_source(source_index)?;
    Some(match map.get_source_root().filter(|root| !root.is_empty()) {
        Some(root) if root.ends_with('/') => format!("{root}{source}"),
        Some(root) => format!("{root}/{source}"),
        None => source.to_owned(),
    })
}

// ---------- interpreting suite ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InterpretingTest {
    name: String,
    source_map_file: String,
    source_map_is_valid: bool,
    #[serde(default)]
    test_actions: Vec<TestAction>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "actionType", rename_all_fields = "camelCase")]
enum TestAction {
    #[serde(rename = "checkMapping")]
    Mapping {
        generated_line: u32,
        generated_column: u32,
        #[serde(flatten)]
        expected: ExpectedMapping,
    },
    #[serde(rename = "checkMappingTransitive")]
    MappingTransitive {
        generated_line: u32,
        generated_column: u32,
        intermediate_maps: Vec<String>,
        #[serde(flatten)]
        expected: ExpectedMapping,
    },
    #[serde(rename = "checkIgnoreList")]
    IgnoreList { present: Vec<String> },
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ExpectedMapping {
    original_source: Option<String>,
    original_line: Option<u32>,
    original_column: Option<u32>,
    mapped_name: Option<String>,
}

/// What a lookup at a generated position finds, in the shape of the test's expectations.
fn mapping_at(map: &SourceMap<'_>, line: u32, column: u32) -> ExpectedMapping {
    let token = map.lookup_cursor().lookup_mapping(line, column);
    let source_index = token.and_then(|token| token.get_source_id());
    ExpectedMapping {
        original_source: source_index.and_then(|index| source_url(map, index)),
        original_line: source_index.and(token.map(|token| token.get_src_line())),
        original_column: source_index.and(token.map(|token| token.get_src_col())),
        mapped_name: token
            .and_then(|token| token.get_name_id())
            .and_then(|index| map.get_name(index))
            .map(str::to_owned),
    }
}

/// Returns why `action` fails on `map`, if it does.
fn check_action(map: &SourceMap<'_>, action: &TestAction, resources: &Path) -> Option<String> {
    match action {
        TestAction::Mapping { generated_line, generated_column, expected } => {
            let actual = mapping_at(map, *generated_line, *generated_column);
            (actual != *expected).then(|| {
                format!("at {generated_line}:{generated_column}: {actual:?}, expected {expected:?}")
            })
        }
        TestAction::MappingTransitive {
            generated_line,
            generated_column,
            intermediate_maps,
            expected,
        } => {
            let jsons: Vec<String> =
                intermediate_maps.iter().map(|file| read(&resources.join(file))).collect();
            let intermediate: Vec<SourceMap<'_>> =
                jsons.iter().map(|json| SourceMap::from_json_string(json).unwrap()).collect();

            // Trace the position through each map in turn.
            let mut actual = mapping_at(map, *generated_line, *generated_column);
            for map in &intermediate {
                let (Some(line), Some(column)) = (actual.original_line, actual.original_column)
                else {
                    break;
                };
                actual = mapping_at(map, line, column);
            }
            if actual != *expected {
                return Some(format!(
                    "at {generated_line}:{generated_column}: {actual:?}, expected {expected:?}"
                ));
            }

            // Composing the maps finds the same original position. Names can differ: `compose`
            // falls back to a name from an earlier map.
            let composed = intermediate.into_iter().fold(map.clone(), SourceMap::compose);
            let composed = mapping_at(&composed, *generated_line, *generated_column);
            let position = |m: &ExpectedMapping| {
                (m.original_source.clone(), m.original_line, m.original_column)
            };
            (position(&composed) != position(expected)).then(|| {
                format!(
                    "composed at {generated_line}:{generated_column}: {composed:?}, expected {expected:?}"
                )
            })
        }
        TestAction::IgnoreList { present } => {
            let ignored: Vec<String> = map
                .get_ignore_list()
                .unwrap_or_default()
                .iter()
                .filter_map(|&index| source_url(map, index))
                .collect();
            let missing: Vec<&String> =
                present.iter().filter(|source| !ignored.contains(source)).collect();
            (!missing.is_empty()).then(|| format!("not ignored: {missing:?}"))
        }
    }
}

#[test]
fn interpreting_suite() {
    run_interpreting_suite("source-map-spec-tests.json");
}

#[test]
fn range_mappings_proposal_suite() {
    run_interpreting_suite("range-mappings-proposal-tests.json");
}

/// Runs an interpreting suite: each map must be rejected exactly when it is invalid, and the
/// lookups of valid maps must find the expected original positions.
fn run_interpreting_suite(file: &str) {
    let Some(dir) = suite_dir() else { return };

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Suite {
        #[serde(default)]
        resource_base_path: Option<String>,
        tests: Vec<InterpretingTest>,
    }
    let suite: Suite = serde_json::from_str(&read(&dir.join(file))).unwrap();
    let mut resources = dir.join("resources");
    if let Some(base) = &suite.resource_base_path {
        resources.push(base);
    }

    let mut failures = Vec::new();
    for test in &suite.tests {
        let json = read(&resources.join(&test.source_map_file));
        match (SourceMap::from_json_string(&json), test.source_map_is_valid) {
            (Ok(map), true) => {
                failures.extend(
                    test.test_actions
                        .iter()
                        .filter_map(|action| check_action(&map, action, &resources))
                        .map(|failure| format!("{}: {failure}", test.name)),
                );
                // Encoding keeps the decoded mappings.
                let encoded = map.to_json_string();
                let reparsed = SourceMap::from_json_string(&encoded).unwrap();
                if !map.get_tokens().eq(reparsed.get_tokens()) {
                    failures.push(format!("{}: changed by encoding: {encoded}", test.name));
                }
            }
            (Ok(_), false) => failures.push(format!("{}: invalid map was accepted", test.name)),
            (Err(error), true) => failures.push(format!("{}: rejected: {error}", test.name)),
            (Err(_), false) => {}
        }
    }
    assert_passed(file, suite.tests.len(), &failures);
}

// ---------- decoding suites ----------

/// The Decoded Source Map Record of `map` in the format of the `.golden` files
/// (`decoding/source-map-record.d.ts`), with the fields of `proposal`.
fn decoded_record(map: &SourceMap<'_>, proposal: &str, mode: ScopeDecodeMode) -> Value {
    let name = |index: Option<u32>| index.and_then(|index| map.get_name(index));
    let position = |line: u32, column: u32| json!({ "line": line, "column": column });

    let mut sources: Vec<Value> = (0..map.get_sources().len() as u32)
        .map(|index| {
            json!({
                "url": source_url(map, index),
                "content": map.get_source_content(index),
                "ignored": map.get_ignore_list().is_some_and(|list| list.contains(&index)),
            })
        })
        .collect();
    let mappings: Vec<Value> = map
        .get_tokens()
        .map(|token| {
            json!({
                "generatedPosition": position(token.get_dst_line(), token.get_dst_col()),
                "originalPosition": token.get_source_id().map(|index| json!({
                    "sourceIndex": index,
                    "line": token.get_src_line(),
                    "column": token.get_src_col(),
                })),
                "name": name(token.get_name_id()),
            })
        })
        .collect();
    let mut record = json!({ "file": map.get_file(), "mappings": mappings });

    match proposal {
        "debug-id" => {
            if let Some(debug_id) = map.get_debug_id() {
                record["debugId"] = json!(debug_id);
            }
        }
        "scopes" => {
            let info = match map.decode_scope_info(mode) {
                Ok(info) => info.unwrap_or_default(),
                Err(error) => return json!({ "error": error.to_string() }),
            };
            // A source after the end of `scopes` has no scope information, while a `null` entry
            // or a string that fails to parse has no scopes.
            let entries = map.get_encoded_scopes().map_or(0, |scopes| scopes.len());
            for (index, source) in sources.iter_mut().enumerate() {
                source["rootScopes"] = (index < entries)
                    .then(|| {
                        let scopes = info.scopes.get(index).and_then(Option::as_deref);
                        let scopes = scopes.unwrap_or_default().iter();
                        scopes.map(|scope| scope_record(map, scope)).collect::<Vec<_>>()
                    })
                    .into();
            }
            record["ranges"] =
                info.ranges.iter().map(|range| range_record(map, &info, range)).collect();
        }
        _ => panic!("unknown proposal {proposal}"),
    }
    record["sources"] = sources.into();
    record
}

fn scope_record(map: &SourceMap<'_>, scope: &OriginalScope) -> Value {
    let name = |index: Option<u32>| index.and_then(|index| map.get_name(index));
    json!({
        "start": { "line": scope.start.line, "column": scope.start.column },
        "end": { "line": scope.end.line, "column": scope.end.column },
        "name": name(scope.name),
        "kind": name(scope.kind),
        "isStackFrame": scope.is_stack_frame,
        // The spec decodes a variable that is not in `names` as an empty string.
        "variables": scope.variables.iter().map(|&index| name(Some(index)).unwrap_or_default()).collect::<Vec<_>>(),
        "children": scope.children.iter().map(|child| scope_record(map, child)).collect::<Vec<_>>(),
    })
}

fn range_record(map: &SourceMap<'_>, info: &ScopeInfo, range: &GeneratedRange) -> Value {
    json!({
        "start": { "line": range.start.line, "column": range.start.column },
        "end": { "line": range.end.line, "column": range.end.column },
        "definition": range.definition.map(|definition| {
            assert!(info.original_scope(definition).is_some());
            json!({ "source": definition.source_index, "scope": definition.scope_index })
        }),
        "stackFrameType": match range.stack_frame_type {
            StackFrameType::None => "none",
            StackFrameType::Original => "original",
            StackFrameType::Hidden => "hidden",
        },
        "bindings": range.bindings.iter().map(|bindings| {
            bindings.iter().map(|binding| json!({
                "from": { "line": binding.from.line, "column": binding.from.column },
                "binding": binding.expression.and_then(|index| map.get_name(index)),
            })).collect::<Vec<_>>()
        }).collect::<Vec<_>>(),
        "callSite": range.call_site.map(|call_site| json!({
            "sourceIndex": call_site.source_index,
            "line": call_site.line,
            "column": call_site.column,
        })),
        "children": range.children.iter().map(|child| range_record(map, info, child)).collect::<Vec<_>>(),
    })
}

#[test]
fn decoding_suites() {
    let Some(dir) = suite_dir() else { return };

    let mut count = 0;
    let mut failures = Vec::new();
    let mut deviations_seen = Vec::new();
    let mut proposals: Vec<PathBuf> = fs::read_dir(dir.join("decoding"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    proposals.sort();
    for proposal_dir in proposals {
        let proposal = proposal_dir.file_name().unwrap().to_str().unwrap();
        let mut maps: Vec<PathBuf> = fs::read_dir(&proposal_dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "map"))
            .collect();
        maps.sort();
        for path in maps {
            count += 1;
            let test = format!("{proposal}/{}", path.file_name().unwrap().display());
            if KNOWN_DEVIATIONS.contains(&test.as_str()) {
                deviations_seen.push(test);
                continue;
            }
            let golden: Value =
                serde_json::from_str(&read(&path.with_added_extension("golden"))).unwrap();
            // The spec may optionally report an error for this map: failing is also correct.
            let optional_error = path.with_added_extension("error").exists()
                || path.with_extension("error").exists();

            let json = read(&path);
            let map = match SourceMap::from_json_string(&json) {
                Ok(map) => map,
                Err(_) if optional_error => continue,
                Err(error) => {
                    failures.push(format!("{test}: rejected: {error}"));
                    continue;
                }
            };
            // Lax decoding ignores the errors that the spec reports optionally, so it decodes
            // the record. Strict decoding reports them, so it may only fail when there are any.
            for mode in [ScopeDecodeMode::Lax, ScopeDecodeMode::Strict] {
                let record = decoded_record(&map, proposal, mode);
                let failed = mode == ScopeDecodeMode::Strict
                    && optional_error
                    && record.get("error").is_some();
                if record != golden && !failed {
                    failures.push(format!(
                        "{test} ({mode:?}):\n  decoded {record}\n  expected {golden}"
                    ));
                }
            }
        }
    }
    // A deviation whose test was renamed or removed would otherwise go unnoticed.
    assert_eq!(deviations_seen, KNOWN_DEVIATIONS, "known deviations not found in the suite");
    assert_passed("decoding", count, &failures);
}

/// Decoding tests whose expected record oxc-sourcemap deliberately does not produce.
///
/// * `debug-id/invalid-debug-id.map`: the Debug ID proposal drops a `debugId` that is not a
///   UUID, but oxc-sourcemap keeps any value, as Rollup does, so that plugins can round-trip it.
const KNOWN_DEVIATIONS: &[&str] = &["debug-id/invalid-debug-id.map"];
