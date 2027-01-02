use oxc_sourcemap::{
    Error, JSONSourceMap, OriginalScope, OwnedSourceMap, Position, ScopeDecodeMode, SourceMap,
    Token,
};

#[test]
fn decode_sourcemap() {
    let input = r#"{
        "version": 3,
        "sources": ["coolstuff.js"],
        "sourceRoot": "x",
        "names": ["x","alert"],
        "mappings": "AAAA,GAAIA,GAAI,EACR,IAAIA,GAAK,EAAG,CACVC,MAAM",
        "ignoreList": [0]
    }"#;
    let sm = SourceMap::from_json_string(input).unwrap();
    assert_eq!(sm.get_source_root(), Some("x"));
    assert_eq!(sm.get_ignore_list(), Some(&[0][..]));
    let mut iter = sm.get_source_view_tokens().filter(|token| token.get_name_id().is_some());
    assert_eq!(iter.next().unwrap().to_tuple(), (Some("coolstuff.js"), 0, 4, Some("x")));
    assert_eq!(iter.next().unwrap().to_tuple(), (Some("coolstuff.js"), 1, 4, Some("x")));
    assert_eq!(iter.next().unwrap().to_tuple(), (Some("coolstuff.js"), 2, 2, Some("alert")));
    assert!(iter.next().is_none());
}

#[test]
fn decode_from_json_value() {
    // `SourceMap::from_json` / `decode` consumes an owned `JSONSourceMap`,
    // a separate path from the borrowed `from_json_string` / `decode_from_string`.
    let json = serde_json::from_value(serde_json::json!({
        "version": 3,
        "file": "f.js",
        "sourceRoot": "r",
        "names": ["n"],
        "sources": ["a.js"],
        "sourcesContent": ["c"],
        "mappings": "AAAAA",
        "debugId": "85314830-023f-4cf1-a267-535f4e37bb17",
        "ignoreList": [0],
        "x_google_ignoreList": false
    }))
    .unwrap();
    let sm = SourceMap::from_json(json).unwrap();
    assert_eq!(sm.get_file(), Some("f.js"));
    assert_eq!(sm.get_source_root(), Some("r"));
    assert_eq!(sm.get_debug_id(), Some("85314830-023f-4cf1-a267-535f4e37bb17"));
    assert_eq!(sm.get_ignore_list(), Some(&[0][..]));
    assert_eq!(sm.get_source_content(0), Some("c"));
    assert_eq!(sm.get_name(0), Some("n"));
}

#[test]
fn decode_ignore_list_fallback() {
    let cases: &[(&str, Option<&[u32]>)] = &[
        ("", None),
        (r#", "ignoreList": [0]"#, Some(&[0])),
        (r#", "x_google_ignoreList": [1]"#, Some(&[1])),
        (r#", "ignoreList": [0], "x_google_ignoreList": [0]"#, Some(&[0])),
        (r#", "ignoreList": [0], "x_google_ignoreList": [1]"#, Some(&[0])),
        (r#", "x_google_ignoreList": [1], "ignoreList": [0]"#, Some(&[0])),
        (r#", "ignoreList": [], "x_google_ignoreList": [1]"#, Some(&[])),
        (r#", "ignoreList": [0], "x_google_ignoreList": [3]"#, Some(&[0])),
        (r#", "ignoreList": [], "x_google_ignoreList": [3]"#, Some(&[])),
        (r#", "ignoreList": [0], "x_google_ignoreList": false"#, Some(&[0])),
        (r#", "x_google_ignoreList": false, "ignoreList": [0]"#, Some(&[0])),
        (r#", "x_google_ignoreList": false, "ignoreList": []"#, Some(&[])),
        (r#", "ignoreList": [0], "x_google_ignoreList": [-1]"#, Some(&[0])),
        (r#", "ignoreList": null, "x_google_ignoreList": [1]"#, Some(&[1])),
        (r#", "ignoreList": [0], "x_google_ignoreList": null"#, Some(&[0])),
        (r#", "ignoreList": null, "x_google_ignoreList": null"#, None),
        (r#", "ignoreList": null"#, None),
        (r#", "x_google_ignoreList": null"#, None),
        (r#", "ignoreList": []"#, Some(&[])),
        (r#", "x_google_ignoreList": []"#, Some(&[])),
    ];
    for &(fields, expected) in cases {
        let input = format!(r#"{{"version":3,"sources":["a.js","b.js"],"mappings":""{fields}}}"#);
        let borrowed = SourceMap::from_json_string(&input).unwrap();
        assert_eq!(borrowed.get_ignore_list(), expected, "{input}");

        let json = serde_json::from_reader(input.as_bytes()).unwrap();
        let owned = SourceMap::from_json(json).unwrap();
        assert_eq!(owned.get_ignore_list(), expected, "{input}");
    }
}

#[test]
fn decode_ignore_list_invalid_types() {
    for fields in [
        r#""ignoreList": false"#,
        r#""ignoreList": [-1]"#,
        r#""ignoreList": [0.5]"#,
        r#""ignoreList": [4294967296]"#,
        r#""x_google_ignoreList": false"#,
        r#""x_google_ignoreList": [-1]"#,
        r#""ignoreList": false, "x_google_ignoreList": [0]"#,
        r#""ignoreList": null, "x_google_ignoreList": false"#,
        r#""ignoreList": null, "x_google_ignoreList": [-1]"#,
    ] {
        let input = format!(r#"{{"version":3,"sources":["a.js"],"mappings":"",{fields}}}"#);
        assert!(matches!(SourceMap::from_json_string(&input), Err(Error::BadJson(_))), "{input}");
        assert!(serde_json::from_str::<JSONSourceMap>(&input).is_err(), "{input}");
    }
}

#[test]
fn decode_sourcemap_optional_field() {
    let input = r#"{
        "version": 3,
        "names": [],
        "sources": [],
        "sourcesContent": [null],
        "mappings": ""
    }"#;
    SourceMap::from_json_string(input).expect("should success");
}

#[test]
fn decode_unsupported_version() {
    let input = r#"{"version": 2, "names": [], "sources": [], "mappings": ""}"#;
    let err = SourceMap::from_json_string(input).unwrap_err();
    assert!(matches!(err, Error::BadJson(_)));
}

#[test]
fn decode_mapping_bad_segment_size() {
    for (mappings, expected) in [
        ("AA", 2),
        ("D", 0),
        ("AADA", 0),
        ("AAAD", 0),
        // A segment that starts at -2^31 (`-0`).
        ("B", 0),
    ] {
        let input =
            format!(r#"{{"version":3,"names":[],"sources":["a.js"],"mappings":"{mappings}"}}"#);
        assert!(
            matches!(SourceMap::from_json_string(&input), Err(Error::BadSegmentSize(n)) if n == expected),
            "mappings {mappings:?}"
        );
    }
}

#[test]
fn decode_mapping_empty_segments() {
    // A `,` must be between two segments of a line. After a trailing `,`, the next segment
    // starts at the end of the input, where no values can be decoded.
    for mappings in [",", ",A", "A,", "A,;A", "A,,A", ";,A", "A;,", ",,,,"] {
        let input =
            format!(r#"{{"version":3,"names":[],"sources":["a.js"],"mappings":"{mappings}"}}"#);
        assert!(
            matches!(SourceMap::from_json_string(&input), Err(Error::VlqNoValues)),
            "mappings {mappings:?}"
        );
    }
}

#[test]
fn decode_mapping_empty_lines() {
    // Lines may be empty, including the last one.
    for mappings in ["", ";", ";;", "A;", ";A", "A;;A,A;"] {
        let input = format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#);
        assert!(SourceMap::from_json_string(&input).is_ok(), "mappings {mappings:?}");
    }
}

#[test]
fn decode_mapping_vlq_leftover() {
    let input = r#"{"version":3,"names":[],"sources":[],"sourcesContent":[],"mappings":"g"}"#;
    let err = SourceMap::from_json_string(input).unwrap_err();
    assert!(matches!(err, Error::VlqLeftover));
}

#[test]
fn decode_mapping_vlq_overflow() {
    // Values are limited to 32 bits, the sign bit included.
    for mappings in [
        "ggggggE",
        "ggggggI",
        "+/////H,C",
        "AAggggggEA",
        "AAAggggggE",
        "AAAAggggggE",
        "ggggggggggggI",
        // Digits past the first 32 bits must be zero.
        "ggggggggB",
    ] {
        let input =
            format!(r#"{{"version":3,"names":["n"],"sources":["a.js"],"mappings":"{mappings}"}}"#);
        assert!(
            matches!(SourceMap::from_json_string(&input), Err(Error::VlqOverflow)),
            "mappings {mappings:?}"
        );
    }
}

#[test]
fn decode_mapping_vlq_32_bit_values() {
    let decode = |mappings: &str| {
        let input =
            format!(r#"{{"version":3,"names":["n"],"sources":["a.js"],"mappings":"{mappings}"}}"#);
        SourceMap::from_json_string(&input).unwrap().get_tokens().collect::<Vec<_>>()
    };
    // 2^31 - 1, the largest value.
    assert_eq!(decode("+/////D")[0].get_dst_col(), i32::MAX as u32);
    // Leading zero digits do not count towards the limit.
    assert_eq!(decode(&format!("{}A", "g".repeat(100)))[0].get_dst_col(), 0);
    assert_eq!(decode("igggggggggA")[0].get_dst_col(), 1);
    // `-0` is -2^31, so it can bring a column back from 2^31 - 1 + 1.
    let columns: Vec<_> = decode("+/////D,C,B").iter().map(Token::get_dst_col).collect();
    assert_eq!(columns, [0, i32::MAX as u32, 1 << 31]);
}

#[test]
fn decode_mapping_sorts_segments() {
    // Segments of a line in any order, as the spec sorts mappings by generated position.
    // Mappings at the same position keep their order, and a lookup finds the last of them.
    let input =
        r#"{"version":3,"names":[],"sources":["a.js"],"mappings":"KAAA,AACA,LACA,AACA;EAAA,DAAA"}"#;
    let sm = SourceMap::from_json_string(input).unwrap();
    let tokens: Vec<_> = sm
        .get_tokens()
        .map(|token| (token.get_dst_line(), token.get_dst_col(), token.get_src_line()))
        .collect();
    assert_eq!(tokens, [(0, 0, 2), (0, 0, 3), (0, 5, 0), (0, 5, 1), (1, 1, 3), (1, 2, 3)]);
    let lookup_table = sm.generate_lookup_table();
    assert_eq!(sm.lookup_token(&lookup_table, 0, 3).unwrap().get_src_line(), 3);
    assert_eq!(sm.lookup_token(&lookup_table, 0, 9).unwrap().get_src_line(), 1);
    // Encoding writes the sorted mappings.
    assert_eq!(sm.to_json().mappings, "AAEA,AACA,KAHA,AACA;CAEA,CAAA");
}

#[test]
fn decode_mapping_bad_source_reference() {
    // 4-field segment references source id 0, but there are no sources.
    let input = r#"{"version":3,"names":[],"sources":[],"mappings":"AAAA"}"#;
    let err = SourceMap::from_json_string(input).unwrap_err();
    assert!(matches!(err, Error::BadSourceReference(_)));
}

#[test]
fn decode_mapping_bad_name_reference() {
    for (mappings, names, expected) in [
        ("AAAAA", "[]", 0),
        ("AAAAE", r#"["name"]"#, 2),
        // A name index below zero is reported as `u32::MAX`.
        ("AAAAD", r#"["name"]"#, u32::MAX),
        ("AAAAB", r#"["name"]"#, u32::MAX),
    ] {
        let input = format!(
            r#"{{"version":3,"names":{names},"sources":["a.js"],"mappings":"{mappings}"}}"#
        );
        assert!(
            matches!(SourceMap::from_json_string(&input), Err(Error::BadNameReference(n)) if n == expected),
            "mappings {mappings:?}"
        );
    }
}

#[test]
fn decode_ignore_list_bad_source_reference() {
    for fields in [
        r#""ignoreList": [3]"#,
        r#""x_google_ignoreList": [3]"#,
        r#""ignoreList": [3], "x_google_ignoreList": [0]"#,
        r#""ignoreList": null, "x_google_ignoreList": [3]"#,
    ] {
        let input = format!(r#"{{"version":3,"sources":["a.js"],"mappings":"",{fields}}}"#);
        assert!(
            matches!(SourceMap::from_json_string(&input), Err(Error::BadSourceReference(3))),
            "{input}"
        );
        let json = serde_json::from_str(&input).unwrap();
        assert!(matches!(SourceMap::from_json(json), Err(Error::BadSourceReference(3))), "{input}");
    }
}

#[test]
fn decode_owned_propagates_errors() {
    let empty = || SourceMap::default().to_json();
    // The owned `decode` path (`SourceMap::from_json`) must surface the same
    // validation errors as the borrowed path: an unsupported version...
    let bad_version = JSONSourceMap { version: 4, ..empty() };
    assert!(matches!(SourceMap::from_json(bad_version), Err(Error::BadJson(_))));

    // ...a bad ignore-list index...
    let bad_ignore_list = JSONSourceMap { ignore_list: Some(vec![3]), ..empty() };
    assert!(matches!(SourceMap::from_json(bad_ignore_list), Err(Error::BadSourceReference(3))));

    // ...and a mapping that references a source with no sources declared.
    let bad_mapping = JSONSourceMap { mappings: "AAAA".to_string(), ..empty() };
    assert!(matches!(SourceMap::from_json(bad_mapping), Err(Error::BadSourceReference(_))));
}

#[test]
fn decode_rejects_invalid_characters() {
    // Bytes outside the base64 alphabet, wherever they are in a segment.
    for (mappings, byte) in [
        ("!", b'!'),
        ("A=", b'='),
        ("AAAA.AAAA", b'.'),
        ("AAAA:", b':'),
        ("AAAAA ", b' '),
        ("AAAAAA\\n", b'\n'),
        ("g*", b'*'),
        ("AAAAgé", 0xc3),
    ] {
        let input =
            format!(r#"{{"version":3,"names":["n"],"sources":["a.js"],"mappings":"{mappings}"}}"#);
        let err = SourceMap::from_json_string(&input).unwrap_err();
        assert!(matches!(err, Error::VlqInvalidBase64(b) if b == byte), "{mappings:?}: {err:?}");
    }
}

#[test]
fn decode_dangling_continuation_before_delimiter_is_leftover() {
    // 13 continuation bytes stay under the shift-overflow bound, so ending
    // the segment there must surface VlqLeftover, not VlqOverflow.
    let mappings = format!("{},A", "g".repeat(13));
    let input = format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#);
    let err = SourceMap::from_json_string(&input).unwrap_err();
    assert!(matches!(err, Error::VlqLeftover));
}

#[test]
fn decode_oversized_segments_report_exact_field_count() {
    for (mappings, expected) in [("AAAAAA", 6u32), ("AAAAAAA", 7u32)] {
        let input = format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#);
        let err = SourceMap::from_json_string(&input).unwrap_err();
        assert!(matches!(err, Error::BadSegmentSize(n) if n == expected));
    }
}

#[test]
fn decode_parse_error_beats_segment_validation() {
    // The whole segment is VLQ-parsed before any field validation, so a
    // dangling continuation reports VlqLeftover even when the decoded
    // fields would also fail the column check ("Dg": delta -1) or the
    // segment-size check ("AAAAAg": 6 fields).
    for mappings in ["Dg", "AAAAAg"] {
        let input = format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#);
        let err = SourceMap::from_json_string(&input).unwrap_err();
        assert!(matches!(err, Error::VlqLeftover), "mappings {mappings:?}: {err:?}");
    }
}

#[test]
fn decode_negative_column_beats_size_check() {
    // "DA" decodes to two fields with a negative generated column; the
    // column check runs before the field-count check.
    let input = r#"{"version":3,"names":[],"sources":[],"mappings":"DA"}"#;
    let err = SourceMap::from_json_string(input).unwrap_err();
    assert!(matches!(err, Error::BadSegmentSize(0)));
}

#[test]
fn decode_keeps_any_debug_id() {
    // The Debug ID proposal requires a UUID, but decoding keeps any value, as Rollup does, so a
    // plugin's `debugId` survives a round trip.
    for debug_id in
        ["85314830-023f-4cf1-a267-535f4e37bb17", "", "dbg", "B4330B5F171A262E64756E2164756E21"]
    {
        let input = format!(
            r#"{{"version":3,"names":[],"sources":[],"mappings":"","debugId":"{debug_id}"}}"#
        );
        let sm = SourceMap::from_json_string(&input).unwrap();
        assert_eq!(sm.get_debug_id(), Some(debug_id), "from_json_string {debug_id:?}");
        let sm = SourceMap::from_json(serde_json::from_str(&input).unwrap()).unwrap();
        assert_eq!(sm.get_debug_id(), Some(debug_id), "from_json {debug_id:?}");

        let index_map = format!(r#"{{"version":3,"sections":[],"debugId":"{debug_id}"}}"#);
        let sm = SourceMap::from_json_string(&index_map).unwrap();
        assert_eq!(sm.get_debug_id(), Some(debug_id), "index map {debug_id:?}");
    }
}

/// Generated line and column, original line and column, source and name of a token.
type TokenTuple = (u32, u32, u32, u32, Option<u32>, Option<u32>);

fn token_tuples(sm: &SourceMap<'_>) -> Vec<TokenTuple> {
    sm.get_tokens()
        .map(|token| {
            (
                token.get_dst_line(),
                token.get_dst_col(),
                token.get_src_line(),
                token.get_src_col(),
                token.get_source_id(),
                token.get_name_id(),
            )
        })
        .collect()
}

#[test]
fn decode_index_map() {
    let input = r#"{
        "version": 3,
        "file": "out.js",
        "debugId": "85314830-023f-4cf1-a267-535f4e37bb17",
        "sections": [
            {
                "offset": {"line": 0, "column": 0},
                "map": {
                    "version": 3, "file": "a.min.js", "sourceRoot": "lib",
                    "names": ["x"], "sources": ["a.js"], "sourcesContent": ["A"],
                    "mappings": "AAAAA;AACA", "ignoreList": [0],
                    "debugId": "a938a92f-3074-41f7-bfdb-1038430a983c"
                }
            },
            {
                "offset": {"line": 2, "column": 5},
                "map": {
                    "version": 3, "names": ["y"], "sources": ["b.js", null],
                    "mappings": "CAAAA;ACAA", "x_google_ignoreList": [0]
                }
            }
        ]
    }"#;
    let sm = SourceMap::from_json_string(input).unwrap();
    assert_eq!(sm.get_file(), Some("out.js"));
    assert_eq!(sm.get_debug_id(), Some("85314830-023f-4cf1-a267-535f4e37bb17"));
    // Each section's `sourceRoot` is applied to its own sources.
    assert_eq!(sm.get_source_root(), None);
    assert_eq!(sm.get_sources().collect::<Vec<_>>(), [Some("lib/a.js"), Some("b.js"), None]);
    assert_eq!(sm.get_source_contents().collect::<Vec<_>>(), [Some("A"), None, None]);
    assert_eq!(sm.get_names().collect::<Vec<_>>(), ["x", "y"]);
    assert_eq!(sm.get_ignore_list(), Some(&[0, 1][..]));
    // The column offset only applies to the first line of a section.
    assert_eq!(
        token_tuples(&sm),
        [
            (0, 0, 0, 0, Some(0), Some(0)),
            (1, 0, 1, 0, Some(0), None),
            (2, 6, 0, 0, Some(1), Some(1)),
            (3, 0, 0, 0, Some(2), None),
        ]
    );
    // The flattened map encodes as a regular source map.
    let reencoded = sm.to_json_string();
    assert_eq!(token_tuples(&SourceMap::from_json_string(&reencoded).unwrap()), token_tuples(&sm));
    assert_eq!(
        token_tuples(&OwnedSourceMap::from_json_string(input).unwrap().into_inner()),
        token_tuples(&sm)
    );
}

#[test]
fn decode_nested_index_map() {
    let input = r#"{"version":3,"sections":[
        {"offset":{"line":0,"column":0},"map":{"version":3,"names":[],"sources":["a.js"],"mappings":"AAAA"}},
        {"offset":{"line":1,"column":2},"map":{"version":3,"sections":[
            {"offset":{"line":0,"column":3},"map":{"version":3,"names":[],"sources":["b.js"],"mappings":"AAAA;AAAA"}}
        ]}}
    ]}"#;
    let sm = SourceMap::from_json_string(input).unwrap();
    assert_eq!(sm.get_sources().collect::<Vec<_>>(), [Some("a.js"), Some("b.js")]);
    assert_eq!(
        token_tuples(&sm),
        [(0, 0, 0, 0, Some(0), None), (1, 5, 0, 0, Some(1), None), (2, 0, 0, 0, Some(1), None)]
    );
}

#[test]
fn decode_index_map_scopes() {
    // Original scopes are kept, with their names renumbered; generated ranges are dropped.
    let input = r#"{"version":3,"sections":[
        {"offset":{"line":0,"column":0},"map":{"version":3,"names":["m"],"sources":["a.js"],"mappings":""}},
        {"offset":{"line":1,"column":0},"map":{"version":3,"names":["n"],"sources":["b.js"],"mappings":"",
            "scopes":["BBAAA,CAK"],"ranges":["EAA,FK"]}}
    ]}"#;
    let sm = SourceMap::from_json_string(input).unwrap();
    let info = sm.decode_scope_info(ScopeDecodeMode::Strict).unwrap().unwrap();
    let scope = OriginalScope {
        start: Position::new(0, 0),
        end: Position::new(0, 10),
        name: Some(1),
        ..OriginalScope::default()
    };
    assert_eq!(info.scopes, [None, Some(vec![scope])]);
    assert!(info.ranges.is_empty());
    assert!(sm.get_encoded_ranges().is_none());
}

#[test]
fn decode_index_map_errors() {
    let section = |line: u32, column: u32, mappings: &str| {
        format!(
            r#"{{"offset":{{"line":{line},"column":{column}}},"map":{{"version":3,"names":[],"sources":["a.js"],"mappings":"{mappings}"}}}}"#
        )
    };
    let index_map =
        |sections: &[String]| format!(r#"{{"version":3,"sections":[{}]}}"#, sections.join(","));

    // Sections may start right after the previous section's last mapping.
    let valid = index_map(&[section(0, 0, "AAAA,CAAA"), section(0, 2, "AAAA")]);
    assert_eq!(SourceMap::from_json_string(&valid).unwrap().get_tokens().len(), 3);
    let valid = index_map(&[section(0, 0, "AAAA,CAAA"), section(0, 2, ""), section(0, 2, "AAAA")]);
    assert_eq!(SourceMap::from_json_string(&valid).unwrap().get_tokens().len(), 3);
    assert!(SourceMap::from_json_string(r#"{"version":3,"sections":[]}"#).is_ok());

    for (input, case) in [
        (index_map(&[section(1, 0, ""), section(0, 5, "")]), "unsorted offsets"),
        (index_map(&[section(0, 0, "AAAA,CAAA"), section(0, 1, "AAAA")]), "overlap"),
        (index_map(&[section(0, 0, "AAAA,CAAA"), section(0, 1, "")]), "empty overlap"),
        (index_map(&[section(u32::MAX, 0, ";AAAA")]), "position overflow"),
        (index_map(&[section(0, u32::MAX, "CAAA")]), "column overflow"),
        (r#"{"version":3,"mappings":"","sections":[]}"#.into(), "mappings field"),
    ] {
        assert!(
            matches!(SourceMap::from_json_string(&input), Err(Error::InvalidIndexMap(_))),
            "{case}"
        );
    }
    // Errors in a section's map fail the whole index map.
    let input = index_map(&[section(0, 0, "AAAA!")]);
    assert!(matches!(SourceMap::from_json_string(&input), Err(Error::VlqInvalidBase64(b'!'))));
    let input = r#"{"version":3,"sections":[{"offset":{"line":0,"column":0},"map":{"version":3,"sources":[]}}]}"#;
    assert!(matches!(SourceMap::from_json_string(input), Err(Error::BadJson(_))));

    // `JSONSourceMap` cannot represent an index map.
    assert!(serde_json::from_str::<JSONSourceMap>(r#"{"version":3,"sections":[]}"#).is_err());
}

// ---------- range mappings ----------

fn map_with_range_mappings(mappings: &str, range_mappings: &str) -> String {
    format!(
        r#"{{"version":3,"sources":["a.js"],"names":[],"mappings":"{mappings}","rangeMappings":"{range_mappings}"}}"#
    )
}

#[test]
fn decode_range_mappings_errors() {
    for (mappings, range_mappings) in [
        ("AAAA", "B"),       // past the mappings of the line
        ("AAAA", ";A"),      // a line without mappings
        ("A,CAAA", "A"),     // a mapping without an original position
        ("AAAA,CAAC", "AA"), // a relative index of 0
    ] {
        let json = map_with_range_mappings(mappings, range_mappings);
        let result = SourceMap::from_json_string(&json);
        assert!(matches!(result, Err(Error::InvalidRangeMappings(_))), "{json}");
    }
    for range_mappings in ["%", "g", "//////B"] {
        let json = map_with_range_mappings("AAAA", range_mappings);
        assert!(SourceMap::from_json_string(&json).is_err(), "{json}");
    }
}

/// Range mapping indices count a line's mappings in encoded order, before decoding sorts them.
#[test]
fn decode_range_mappings_before_sorting() {
    // Generated columns 4 then 0; the first mapping (column 4) is the range mapping.
    let json = map_with_range_mappings("IAAI,JAAJ", "A");
    let map = SourceMap::from_json_string(&json).unwrap();
    let tokens: Vec<_> = map.get_tokens().map(|t| (t.get_dst_col(), t.is_range())).collect();
    assert_eq!(tokens, [(0, false), (4, true)]);
}

#[test]
fn decode_range_mappings_json_source_map() {
    let json: JSONSourceMap =
        serde_json::from_str(&map_with_range_mappings("AAAA,EAAE", "B")).unwrap();
    assert_eq!(json.range_mappings.as_deref(), Some("B"));
    let map = SourceMap::from_json(json).unwrap();
    assert_eq!(map.get_tokens().map(|t| t.is_range()).collect::<Vec<_>>(), [false, true]);
}

/// The sections of an index map keep their range mappings, re-indexed when a section starts on
/// the same line as another section's mappings.
#[test]
fn decode_index_map_range_mappings() {
    let json = format!(
        r#"{{"version":3,"sections":[
            {{"offset":{{"line":0,"column":0}},"map":{}}},
            {{"offset":{{"line":0,"column":10}},"map":{}}}
        ]}}"#,
        map_with_range_mappings("AAAA,EAAE", "B"),
        map_with_range_mappings("AAAA", "A"),
    );
    let map = SourceMap::from_json_string(&json).unwrap();
    let tokens: Vec<_> = map.get_tokens().map(|t| (t.get_dst_col(), t.is_range())).collect();
    assert_eq!(tokens, [(0, false), (2, true), (10, true)]);
    assert_eq!(map.to_json().range_mappings.as_deref(), Some("BB"));

    let top_level = r#"{"version":3,"rangeMappings":"A","sections":[]}"#;
    assert!(matches!(SourceMap::from_json_string(top_level), Err(Error::InvalidIndexMap(_))));
}

/// The index VLQs may be padded with any number of zero digits, like those of `mappings`.
#[test]
fn decode_range_mappings_zero_padded() {
    for (range_mappings, expected) in
        [("gggggggA", [true, false]), ("hggggggggA", [false, true]), ("gAhgggggggA", [true, true])]
    {
        let json = map_with_range_mappings("AAAA,EAAE", range_mappings);
        let map = SourceMap::from_json_string(&json).unwrap();
        assert_eq!(map.get_tokens().map(|t| t.is_range()).collect::<Vec<_>>(), expected, "{json}");
    }
    for range_mappings in ["ggggggE", "gggggggB", "ggggggggggB"] {
        let json = map_with_range_mappings("AAAA,EAAE", range_mappings);
        assert!(matches!(SourceMap::from_json_string(&json), Err(Error::VlqOverflow)), "{json}");
    }
    let unterminated = map_with_range_mappings("AAAA,EAAE", "gggggggg");
    assert!(matches!(SourceMap::from_json_string(&unterminated), Err(Error::VlqLeftover)));
}

/// `null` is the same as a missing field. Any other value that is not a string is an error.
#[test]
fn decode_range_mappings_null() {
    let json = |value| {
        format!(
            r#"{{"version":3,"sources":["a.js"],"names":[],"mappings":"AAAA","rangeMappings":{value}}}"#
        )
    };
    let null = json("null");
    let map = SourceMap::from_json_string(&null).unwrap();
    assert_eq!(map.get_tokens().map(|t| t.is_range()).collect::<Vec<_>>(), [false]);
    assert_eq!(map.to_json().range_mappings, None);
    assert_eq!(serde_json::from_str::<JSONSourceMap>(&null).unwrap().range_mappings, None);
    for value in ["1", "[]", "false"] {
        assert!(SourceMap::from_json_string(&json(value)).is_err(), "{value}");
    }
}
