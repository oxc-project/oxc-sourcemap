use json_escape_simd::escape;
use oxc_sourcemap::{SourceMap, Token, TokenChunk};

/// Strings longer than this are escaped in chunks. Mirrors `ESCAPE_CHUNK_LEN` in `src/encode.rs`.
const ESCAPE_CHUNK_LEN: usize = 16 * 1024;

#[test]
fn encode_empty_ignore_list() {
    let mut sm = SourceMap::default();
    sm.set_ignore_list(vec![]);
    assert_eq!(
        sm.to_json_string(),
        r#"{"version":3,"names":[],"sources":[],"ignoreList":[],"mappings":""}"#
    );
}

#[test]
fn encode_ignore_list() {
    for fields in [
        "",
        r#", "ignoreList": []"#,
        r#", "ignoreList": [0]"#,
        r#", "x_google_ignoreList": []"#,
        r#", "x_google_ignoreList": [0]"#,
        r#", "ignoreList": [], "x_google_ignoreList": [0]"#,
    ] {
        let input = format!(r#"{{"version":3,"sources":["a.js"],"mappings":""{fields}}}"#);
        let sm = SourceMap::from_json_string(&input).unwrap();
        assert_eq!(sm.to_json().ignore_list.as_deref(), sm.get_ignore_list());

        let encoded = sm.to_json_string();
        let json: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        assert!(json.get("x_google_ignoreList").is_none());
        assert_eq!(
            json.get("ignoreList"),
            sm.get_ignore_list().map(|list| serde_json::json!(list)).as_ref()
        );
        let decoded = SourceMap::from_json_string(&encoded).unwrap();
        assert_eq!(decoded.get_ignore_list(), sm.get_ignore_list());
    }
}

#[test]
fn encode_roundtrip() {
    let input = r#"{
    "version": 3,
    "sources": ["coolstuff.js"],
    "sourceRoot": "x",
    "names": ["x","alert"],
    "mappings": "AAAA,GAAIA,GAAI,EACR,IAAIA,GAAK,EAAG,CACVC,MAAM",
    "ignoreList": [0]
}"#;
    let sm = SourceMap::from_json_string(input).unwrap();
    let encoded = sm.to_json_string();
    let sm2 = SourceMap::from_json_string(&encoded).unwrap();

    for (tok1, tok2) in sm.get_tokens().zip(sm2.get_tokens()) {
        assert_eq!(tok1, tok2);
    }

    // spellchecker:off
    let input = r#"{
    "version": 3,
    "file": "index.js",
    "names": [
        "text",
        "text"
    ],
    "sources": [
        "../../hmr.js",
        "../../main.js",
        "../../index.html"
    ],
    "sourcesContent": [
        "export const foo = 'hello'\n\ntext('.hmr', foo)\n\nfunction text(el, text) {\n  document.querySelector(el).textContent = text\n}\n\nimport.meta.hot?.accept((mod) =\u003E {\n  if (mod) {\n    text('.hmr', mod.foo)\n  }\n})\n",
        "import './hmr.js'\n\ntext('.app', 'hello')\n\nfunction text(el, text) {\n  document.querySelector(el).textContent = text\n}\n",
        "\u003Ch1\u003EHMR Full Bundle Mode\u003C/h1\u003E\n\n\u003Cdiv class=\"app\"\u003E\u003C/div\u003E\n\u003Cdiv class=\"hmr\"\u003E\u003C/div\u003E\n\n\u003Cscript type=\"module\" src=\"./main.js\"\u003E\u003C/script\u003E\n"
    ],
    "mappings": ";;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;AAAA,MAAa,MAAM;AAEnBA,OAAK,QAAQ,IAAI;AAEjB,SAASA,OAAK,IAAI,QAAM;AACtB,UAAS,cAAc,GAAG,CAAC,cAAcA;;SAG1B,QAAQ,QAAQ;AAC/B,KAAI,KAAK;AACP,SAAK,QAAQ,IAAI,IAAI;;EAEvB;;;;;;;ACVF,KAAK,QAAQ,QAAQ;AAErB,SAAS,KAAK,IAAI,QAAM;AACtB,UAAS,cAAc,GAAG,CAAC,cAAcC"
}"#;
    // spellchecker:on
    let sm = SourceMap::from_json_string(input).unwrap();
    let encoded = sm.to_json_string();
    let sm2 = SourceMap::from_json_string(&encoded).unwrap();

    for (tok1, tok2) in sm.get_tokens().zip(sm2.get_tokens()) {
        assert_eq!(tok1, tok2);
    }
}

#[test]
fn encode_escape_string() {
    // '\0' should be escaped.
    let mut sm = SourceMap::new(
        None,
        vec!["name_length_greater_than_16_\0".into()],
        None,
        vec![Some("\0".into())],
        vec![Some("emoji-👀-\0".into())],
        vec![].into_boxed_slice(),
        None,
    );
    sm.set_ignore_list(vec![0]);
    sm.set_debug_id("56431d54-c0a6-451d-8ea2-ba5de5d8ca2e");
    assert_eq!(
        sm.to_json_string(),
        r#"{"version":3,"names":["name_length_greater_than_16_\u0000"],"sources":["\u0000"],"sourcesContent":["emoji-👀-\u0000"],"ignoreList":[0],"mappings":"","debugId":"56431d54-c0a6-451d-8ea2-ba5de5d8ca2e"}"#
    );
}

#[test]
fn vlq_encode_diff() {
    // Most important tests here are that with maximum values, a VLQ is at most 7 bytes.
    // The encoder reserves that much per value and then writes without bounds checks.
    #[rustfmt::skip]
    const FIXTURES: &[(u32, u32, &str)] = &[
        (0,           0, "A"),
        (1,           0, "C"),
        (2,           0, "E"),
        (15,          0, "e"),
        (16,          0, "gB"),
        (511,         0, "+f"),
        (512,         0, "ggB"),
        (16_383,      0, "+/f"),
        (16_384,      0, "gggB"),
        (524_287,     0, "+//f"),
        (524_288,     0, "ggggB"),
        (16_777_215,  0, "+///f"),
        (16_777_216,  0, "gggggB"),
        (536_870_911, 0, "+////f"),
        (536_870_912, 0, "ggggggB"),
        (u32::MAX,    0, "+/////H"), // 7 bytes

        (0, 1,           "D"),
        (0, 2,           "F"),
        (0, 15,          "f"),
        (0, 16,          "hB"),
        (0, 511,         "/f"),
        (0, 512,         "hgB"),
        (0, 16_383,      "//f"),
        (0, 16_384,      "hggB"),
        (0, 524_287,     "///f"),
        (0, 524_288,     "hgggB"),
        (0, 16_777_215,  "////f"),
        (0, 16_777_216,  "hggggB"),
        (0, 536_870_911, "/////f"),
        (0, 536_870_912, "hgggggB"),
        (0, u32::MAX,    "//////H"), // 7 bytes
    ];

    for (a, b, res) in FIXTURES.iter().copied() {
        // Two unmapped tokens on one line: the second segment is the VLQ of the generated
        // column diff `a - b`.
        let sm = SourceMap::new(
            None,
            vec![],
            None,
            vec![],
            vec![],
            vec![Token::unmapped(0, b), Token::unmapped(0, a)].into_boxed_slice(),
            None,
        );
        let mappings = sm.to_json().mappings;
        assert_eq!(mappings.rsplit(',').next(), Some(res), "{a} - {b}");
    }
}

#[test]
fn encode_fast_4_or_5_segment() {
    // Exercises the packed single-store fast path and its boundary with the
    // per-digit slow path: deltas of ±15 are single-digit (fast), ±16 are
    // not (slow), and negative deltas must keep the sign in the VLQ LSB.
    let tokens = vec![
        Token::new(0, 15, 15, 15, Some(0), Some(0)), // all-small, fast (5 fields)
        Token::new(0, 30, 0, 0, Some(0), None),      // negative deltas, fast (4 fields)
        Token::new(0, 46, 16, 16, Some(0), Some(0)), // +16 src deltas, slow
        Token::new(0, 47, 0, 0, Some(0), Some(0)),   // -16 src deltas, slow
        Token::new(1, 1, 1, 1, Some(0), Some(0)),    // after line break, fast
        Token::new(1, 2, 1, 1, None, None),          // no source, dst_col only
    ];
    let sm = SourceMap::new(
        None,
        vec!["a".into()],
        None,
        vec![Some("a.js".into())],
        vec![],
        tokens.into_boxed_slice(),
        None,
    );
    assert_eq!(sm.to_json().mappings, "eAeeA,eAff,gBAgBgBA,CAhBhBA;CACCA,C"); // spellchecker:disable-line
    let encoded = sm.to_json_string();
    let reparsed = SourceMap::from_json_string(&encoded).unwrap();
    assert!(sm.get_tokens().eq(reparsed.get_tokens()));
}

#[test]
fn encode_all_sources_content_null() {
    let sm = SourceMap::new(
        None,
        vec![],
        None,
        vec![Some("a.js".into()), Some("b.js".into())],
        vec![None, None],
        vec![].into_boxed_slice(),
        None,
    );
    let json = sm.to_json_string();
    assert!(
        !json.contains("sourcesContent"),
        "sourcesContent should be omitted when all items are None"
    );

    let json_map = sm.to_json();
    assert!(json_map.sources_content.is_none());

    let sm = SourceMap::new(
        None,
        vec![],
        None,
        vec![Some("a.js".into()), Some("b.js".into())],
        vec![Some("content".into()), None],
        vec![].into_boxed_slice(),
        None,
    );
    let json = sm.to_json_string();
    assert!(
        json.contains("sourcesContent"),
        "sourcesContent should be present when at least one item is Some"
    );
    assert!(
        json.contains(r#""sourcesContent":["content",null]"#),
        "None source_contents should be encoded as raw null, not quoted \"null\""
    );

    let json_map = sm.to_json();
    assert!(json_map.sources_content.is_some());
}

#[test]
fn encode_escape_file_and_source_root() {
    let sm = SourceMap::new(
        Some("file\0name.js".into()),
        vec![],
        Some("root\0path".into()),
        vec![],
        vec![],
        vec![].into_boxed_slice(),
        None,
    );
    let json = sm.to_json_string();
    assert!(
        json.contains(r#""file":"file\u0000name.js""#),
        "file field should have \\0 escaped: {json}"
    );
    assert!(
        json.contains(r#""sourceRoot":"root\u0000path""#),
        "sourceRoot field should have \\0 escaped: {json}"
    );
    // Verify the output is valid JSON by round-tripping
    SourceMap::from_json_string(&json).unwrap();
}

#[test]
fn encode_escape_debug_id() {
    let mut sm = SourceMap::default();
    // A debug_id containing JSON-special characters must be escaped, otherwise
    // the output is malformed JSON.
    sm.set_debug_id("id-with-\"quote\"-and-\\backslash");
    let json = sm.to_json_string();
    // Round-trip must succeed (would fail if the quote isn't escaped).
    let roundtripped = SourceMap::from_json_string(&json).unwrap();
    assert_eq!(roundtripped.get_debug_id(), Some("id-with-\"quote\"-and-\\backslash"));
}

#[test]
fn encode_reserves_when_estimate_is_tight() {
    // `to_json` pre-sizes the mappings buffer at ~12 bytes/token. Several
    // tokens on the *same* generated line with large deltas each need more
    // than that, forcing the in-loop `reserve` (comma branch) to run.
    // Odd-indexed tokens carry no name id so the source-without-name
    // serialization branch is exercised too.
    let tokens: Vec<Token> = (0..32u32)
        .map(|i| {
            let name = if i % 2 == 0 { Some(0) } else { None };
            let source_position = (i % 2) * 536_870_912;
            Token::new(0, i * 100_000_000, source_position, source_position, Some(0), name)
        })
        .collect();
    let sm = SourceMap::new(
        None,
        vec!["n".into()],
        None,
        vec![Some("a.js".into())],
        vec![],
        tokens.into_boxed_slice(),
        None,
    );

    // Both encoders must round-trip the same tokens despite the realloc.
    let encoded = sm.to_json_string();
    let reparsed = SourceMap::from_json_string(&encoded).unwrap();
    assert!(sm.get_tokens().eq(reparsed.get_tokens()));
    let reparsed = SourceMap::from_json(sm.to_json()).unwrap();
    assert!(sm.get_tokens().eq(reparsed.get_tokens()));
}

#[test]
fn encode_first_token_with_max_deltas() {
    // The first token of the first chunk emits no `;`/`,` delimiter, so it
    // must still trigger the per-token capacity check: its fields alone
    // can need up to 35 bytes while `to_json`'s estimate reserves ~12 per
    // token. src_line/src_col are unbounded by any array length.
    let sm = SourceMap::new(
        None,
        vec![],
        None,
        vec![Some("a.js".into())],
        vec![],
        vec![Token::new(0, 536_870_912, 536_870_912, 536_870_912, Some(0), None)]
            .into_boxed_slice(),
        None,
    );
    let json = sm.to_json();
    assert_eq!(json.mappings, "ggggggBAggggggBggggggB");
    let json_string = sm.to_json_string();
    let reparsed = SourceMap::from_json_string(&json_string).unwrap();
    assert!(sm.get_tokens().eq(reparsed.get_tokens()));
}

#[test]
fn encode_multiline_reserves_on_line_breaks() {
    // Tokens spread across many generated lines drive the semicolon
    // (line-break) reserve branch with a tight `to_json` estimate.
    let tokens: Vec<Token> =
        (0..8u32).map(|i| Token::new(i * 3, 50_000, 50_000, 50_000, Some(0), Some(0))).collect();
    let sm = SourceMap::new(
        None,
        vec!["name".into()],
        None,
        vec![Some("a.js".into())],
        vec![],
        tokens.into_boxed_slice(),
        None,
    );
    let reparsed = SourceMap::from_json(sm.to_json()).unwrap();
    assert!(sm.get_tokens().eq(reparsed.get_tokens()));
}

#[test]
fn encode_tokens_without_source() {
    // Generated-column-only mappings (no source id) skip the source/name
    // VLQ fields entirely — the `source_id == None` serialization branch.
    let sm = SourceMap::new(
        None,
        vec![],
        None,
        vec![],
        vec![],
        vec![Token::new(0, 0, 0, 0, None, None), Token::new(0, 4, 0, 0, None, None)]
            .into_boxed_slice(),
        None,
    );
    let encoded = sm.to_json_string();
    let reparsed = SourceMap::from_json_string(&encoded).unwrap();
    assert!(sm.get_tokens().eq(reparsed.get_tokens()));
    assert!(reparsed.get_tokens().all(|token| token.get_source_id().is_none()));
}

fn source_content_map(content: &str) -> SourceMap<'_> {
    SourceMap::new(
        None,
        vec![],
        None,
        vec![Some("a.js".into())],
        vec![Some(content.into())],
        vec![].into_boxed_slice(),
        None,
    )
}

/// Long strings are escaped in chunks; the result must be byte-identical to
/// escaping the whole string at once.
fn assert_escapes_like_unchunked(content: &str) {
    let json = source_content_map(content).to_json_string();
    let expected = format!("\"sourcesContent\":[{}]", escape(content));
    assert!(json.contains(&expected), "content of {} bytes escaped differently", content.len());
    let reparsed = SourceMap::from_json_string(&json).unwrap();
    assert_eq!(reparsed.get_source_content(0), Some(content));
}

#[test]
fn encode_long_source_content_at_chunk_boundaries() {
    // Either side of the chunking threshold.
    assert_escapes_like_unchunked(&"x".repeat(ESCAPE_CHUNK_LEN));
    assert_escapes_like_unchunked(&"x".repeat(ESCAPE_CHUNK_LEN + 1));

    // A multi-byte char or an escape straddling or touching the first chunk boundary.
    for (pad, ch) in [
        (1, "é"),
        (1, "中"),
        (2, "中"),
        (1, "👀"),
        (2, "👀"),
        (3, "👀"),
        (0, "\""),
        (1, "\""),
        (1, "\\"),
        (1, "\n"),
        (1, "\u{1}"),
        (1, "\u{2028}"),
    ] {
        let mut content = "x".repeat(ESCAPE_CHUNK_LEN - pad);
        content.push_str(ch);
        content.push_str(&"y".repeat(ESCAPE_CHUNK_LEN));
        assert_escapes_like_unchunked(&content);
    }

    // Mixed 1- to 4-byte chars and escapes across several chunks; each prefix
    // shifts where the boundaries land.
    for prefix in ["", "x", "xx", "xxx"] {
        let mut content = String::from(prefix);
        while content.len() < 3 * ESCAPE_CHUNK_LEN + 7 {
            content.push_str("ab\"c\\d\n\té中👀\u{1}\u{7f}\u{2028}");
        }
        assert_escapes_like_unchunked(&content);
    }

    // Escape-dense content outgrows the typical-case estimate and must still
    // serialize correctly once the buffer grows.
    assert_escapes_like_unchunked(&"\u{1}\"".repeat(2 * ESCAPE_CHUNK_LEN + 3));
}

#[test]
fn encode_long_source_content_capacity_stays_near_length() {
    // ~1 MiB of ordinary source text (~6% of its bytes escaped).
    let content = "  if (value) {\n    return compute(value, 'key');\n  }\n".repeat(20_000);
    let mut names = vec![];
    let mut sources = vec![];
    let mut source_contents = vec![];
    for i in 0..4 {
        names.push(format!("name{i}").into());
        sources.push(Some(format!("src/file{i}.js").into()));
        source_contents.push(Some(content.as_str().into()));
    }
    let sm = SourceMap::new(
        None,
        names,
        None,
        sources,
        source_contents,
        vec![].into_boxed_slice(),
        None,
    );
    let json = sm.to_json_string();
    // Reserving the worst case (6x the string bytes) would leave ~5x the length unused.
    assert!(
        json.capacity() < json.len() + json.len() / 4,
        "capacity {} for length {}",
        json.capacity(),
        json.len()
    );
    let reparsed = SourceMap::from_json_string(&json).unwrap();
    assert!(reparsed.get_source_contents().all(|c| c == Some(content.as_str())));
}

// ---------- range mappings ----------

/// Encoders may leave out the `;` of lines after the last range mapping, which
/// `@jridgewell/sourcemap-codec` and magic-string write.
fn trim_trailing_lines(range_mappings: &str) -> &str {
    range_mappings.trim_end_matches(';')
}

/// `mappings` and `rangeMappings` encoded by `@jridgewell/sourcemap-codec`
/// (`tests/fixtures/range_mappings/codec.json`) decode to the expected range mappings and encode
/// back to the same data.
#[test]
fn range_mappings_sourcemap_codec_interop() {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        name: String,
        mappings: String,
        range_mappings: String,
        ranges: Vec<(u32, u32)>,
    }
    let cases: Vec<Case> =
        serde_json::from_str(include_str!("fixtures/range_mappings/codec.json")).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let json = serde_json::json!({
            "version": 3,
            "sources": ["a.js"],
            "names": [],
            "mappings": case.mappings,
            "rangeMappings": case.range_mappings,
        })
        .to_string();
        let map = SourceMap::from_json_string(&json).unwrap();

        // The [line, index in line] of each range mapping.
        let mut ranges = Vec::new();
        let mut line = (u32::MAX, 0);
        for token in map.get_tokens() {
            if token.get_dst_line() != line.0 {
                line = (token.get_dst_line(), 0);
            }
            if token.is_range() {
                ranges.push((line.0, line.1));
            }
            line.1 += 1;
        }
        assert_eq!(ranges, case.ranges, "{}", case.name);

        let encoded = map.to_json();
        assert_eq!(encoded.mappings, case.mappings, "{}", case.name);
        assert_eq!(
            encoded.range_mappings.as_deref(),
            Some(trim_trailing_lines(&case.range_mappings)),
            "{}",
            case.name
        );
        let string: serde_json::Value = serde_json::from_str(&map.to_json_string()).unwrap();
        assert_eq!(string["rangeMappings"], encoded.range_mappings.unwrap(), "{}", case.name);
    }
}

/// Decoding and encoding magic-string's `hires: "experimental-range"` map keeps its data.
#[test]
fn range_mappings_magic_string_round_trip() {
    let json = include_str!("fixtures/range_mappings/magic_string/output.range.map");
    let original: serde_json::Value = serde_json::from_str(json).unwrap();
    let encoded = SourceMap::from_json_string(json).unwrap().to_json();
    // Like `rangeMappings`, `mappings` leaves out the `;` of trailing lines without mappings.
    assert_eq!(encoded.mappings, trim_trailing_lines(original["mappings"].as_str().unwrap()));
    assert_eq!(
        encoded.range_mappings.as_deref(),
        Some(trim_trailing_lines(original["rangeMappings"].as_str().unwrap()))
    );
}

#[test]
fn range_mappings_omitted_without_range_mappings() {
    let map = SourceMap::from_json_string(
        r#"{"version":3,"sources":["a.js"],"names":[],"mappings":"AAAA,CAAC"}"#,
    )
    .unwrap();
    assert_eq!(map.to_json().range_mappings, None);
    assert!(!map.to_json_string().contains("rangeMappings"));
}

/// `rangeMappings` lists the lines and indices of `mappings`, which leaves out the tokens that are
/// in no token chunk.
#[test]
fn range_mappings_follow_token_chunks() {
    let token = |line, col| Token::new(line, col, line, col, Some(0), None);
    let tokens = [
        token(0, 0),
        token(0, 2).with_range(true), // in no chunk
        token(0, 4),
        token(0, 6).with_range(true),
        token(1, 0).with_range(true), // in no chunk
        token(3, 0),
        token(3, 2).with_range(true),
    ];
    let encode = |token_chunks| {
        let map = SourceMap::new(
            None,
            vec![],
            None,
            vec![Some("a.js".into())],
            vec![],
            tokens.into(),
            token_chunks,
        );
        let json = map.to_json();
        let string = map.to_json_string();
        let value: serde_json::Value = serde_json::from_str(&string).unwrap();
        assert_eq!(value["rangeMappings"].as_str(), json.range_mappings.as_deref());
        // The map decodes to the tokens of the chunks.
        let decoded = SourceMap::from_json_string(&string).unwrap();
        (json.range_mappings, decoded.get_tokens().collect::<Vec<_>>())
    };

    assert_eq!(encode(None), (Some("BC;A;;B".to_owned()), tokens.to_vec()));

    let chunks = vec![
        TokenChunk::new(0, 1, 0, 0, 0, 0, 0, 0),
        TokenChunk::new(2, 4, 0, 0, 0, 0, 0, 0),
        TokenChunk::new(5, 7, 0, 6, 0, 6, 0, 0),
    ];
    let expected = [tokens[0], tokens[2], tokens[3], tokens[5], tokens[6]];
    assert_eq!(encode(Some(chunks)), (Some("C;;;B".to_owned()), expected.to_vec()));

    // No range mapping is in a chunk.
    let chunks = vec![TokenChunk::new(0, 1, 0, 0, 0, 0, 0, 0)];
    assert_eq!(encode(Some(chunks)), (None, vec![tokens[0]]));
}
