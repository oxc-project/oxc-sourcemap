use oxc_sourcemap::{
    ConcatSourceMapBuilder, Mappings, PackedConcatSourceMapBuilder, PackedSourceMap, SourceMap,
    Token,
};

const FIXTURES: [&str; 3] = [
    include_str!("fixtures/perf/real_large.map"),
    include_str!("fixtures/perf/real_medium.map"),
    include_str!("fixtures/perf/real_small.map"),
];

/// A token as [`Mappings`] holds it: an unmapped token keeps only its generated position.
fn normalized(token: Token) -> Token {
    if token.get_source_id().is_some() {
        token
    } else {
        Token::unmapped(token.get_dst_line(), token.get_dst_col())
    }
}

fn line_span(map: &SourceMap) -> u32 {
    map.get_tokens().last().map_or(1, |token| token.get_dst_line() + 1)
}

#[test]
fn fixtures_round_trip() {
    for json in FIXTURES {
        let map = SourceMap::from_json_string(json).unwrap();
        let packed = PackedSourceMap::from_json_string(json).unwrap();
        let tokens: Vec<Token> = map.get_tokens().map(normalized).collect();

        // Same tokens, in less than four bytes each.
        assert_eq!(packed.token_count(), tokens.len());
        assert_eq!(packed.tokens().len(), tokens.len());
        assert!(packed.tokens().eq(tokens.iter().copied()));
        assert_eq!(packed.mappings().last(), tokens.last().copied());
        assert!(packed.mappings().byte_len() < tokens.len() * 4);

        // Same JSON, written without decoding the tokens.
        let encoded = map.to_json_string();
        assert_eq!(packed.to_json_string(), encoded);

        // Packing the decoded map gives the same bytes as decoding the JSON.
        assert_eq!(map.clone().into_packed().mappings(), packed.mappings());
        assert_eq!(&Mappings::from_tokens(tokens.iter().copied()), packed.mappings());

        // The same from and to the owned JSON shape.
        assert_eq!(packed.to_json().mappings, map.to_json().mappings);
        let from_json = PackedSourceMap::from_json(map.to_json()).unwrap();
        assert_eq!(from_json.mappings(), packed.mappings());
        assert_eq!(from_json.to_json_string(), encoded);

        // Unpacking gives the map back.
        assert_eq!(packed.unpack().to_json_string(), encoded);
        assert_eq!(packed.clone().into_sourcemap().to_json_string(), encoded);
        assert_eq!(SourceMap::from(packed.clone().into_owned()).to_json_string(), encoded);
        assert_eq!(PackedSourceMap::from(map).to_json_string(), encoded);
    }
}

/// Joining packed maps as bytes must equal joining the decoded maps.
#[test]
fn concat_matches_concat_sourcemap_builder() {
    let maps: Vec<_> =
        FIXTURES.iter().map(|json| SourceMap::from_json_string(json).unwrap()).collect();
    let packed: Vec<_> =
        FIXTURES.iter().map(|json| PackedSourceMap::from_json_string(json).unwrap()).collect();

    // Add every map twice. The second round starts on the last line of the first.
    let mut inputs = vec![];
    let mut line = 0;
    for index in (0..maps.len()).chain(0..maps.len()) {
        inputs.push((index, line));
        line += line_span(&maps[index]) - u32::from(index == maps.len() - 1);
    }

    let mut expected = ConcatSourceMapBuilder::default();
    let mut borrowed = PackedConcatSourceMapBuilder::default();
    let mut owned = PackedConcatSourceMapBuilder::default();
    for &(index, line) in &inputs {
        expected.add_sourcemap(&maps[index], line);
        borrowed.add_sourcemap(&packed[index], line);
        owned.add_sourcemap_owned(packed[index].clone(), line);
    }
    let presized = PackedConcatSourceMapBuilder::from_sourcemaps(
        &inputs.iter().map(|&(index, line)| (&packed[index], line)).collect::<Vec<_>>(),
    );
    let presized_owned = PackedConcatSourceMapBuilder::from_owned_sourcemaps(
        inputs.iter().map(|&(index, line)| (packed[index].clone(), line)).collect(),
    );

    let expected = expected.into_sourcemap();
    let json = expected.to_json_string();
    for builder in [borrowed, owned, presized, presized_owned] {
        let joined = builder.into_sourcemap();
        assert_eq!(joined.token_count(), expected.get_tokens().len());
        assert!(joined.tokens().eq(expected.get_tokens().map(normalized)));
        assert_eq!(joined.to_json_string(), json);
    }
}

#[test]
fn concat_drops_duplicate_boundary_token() {
    let map = |tokens: Vec<Token>| {
        SourceMap::new(
            None,
            vec![],
            None,
            vec![Some("a.js".into())],
            vec![],
            tokens.into_boxed_slice(),
            None,
        )
    };
    let first = map(vec![Token::unmapped(0, 0), Token::unmapped(1, 0)]);
    let second = map(vec![Token::unmapped(0, 0), Token::new(0, 4, 2, 0, Some(0), None)]);

    let mut expected = ConcatSourceMapBuilder::default();
    expected.add_sourcemap(&first, 0);
    expected.add_sourcemap(&second, 1);
    let expected = expected.into_sourcemap();
    assert_eq!(expected.get_tokens().len(), 3);

    let mut builder = PackedConcatSourceMapBuilder::default();
    builder.add_sourcemap_owned(first.clone().into_packed(), 0);
    builder.add_sourcemap_owned(second.clone().into_packed(), 1);
    let joined = builder.into_sourcemap();
    assert!(joined.tokens().eq(expected.get_tokens()));
    assert_eq!(joined.to_json_string(), expected.to_json_string());
}

#[test]
fn strings_stay_editable() {
    let mut packed = PackedSourceMap::from_json_string(FIXTURES[2]).unwrap();
    let mut map = SourceMap::from_json_string(FIXTURES[2]).unwrap();
    let sources: Vec<String> = (0..map.get_sources().len()).map(|i| format!("{i}.js")).collect();

    assert_eq!(packed.get_name(0), map.get_name(0));
    assert_eq!(packed.get_source(0), map.get_source(0));
    assert_eq!(packed.get_source_content(0), map.get_source_content(0));
    assert_eq!(packed.get_source_and_content(0), map.get_source_and_content(0));
    assert_eq!(packed.get_source(u32::MAX), None);

    packed.set_file("out.js");
    packed.set_sources(sources.iter().map(Some));
    packed.set_source_contents(vec![None; sources.len()]);
    packed.set_ignore_list(vec![0]);
    packed.set_debug_id("56431d54-c0a6-451d-8ea2-ba5de5d8ca2e");
    map.set_file("out.js");
    map.set_sources(sources.iter().map(Some));
    map.set_source_contents(vec![None; sources.len()]);
    map.set_ignore_list(vec![0]);
    map.set_debug_id("56431d54-c0a6-451d-8ea2-ba5de5d8ca2e");

    assert_eq!(packed.get_file(), Some("out.js"));
    assert_eq!(packed.get_source_root(), map.get_source_root());
    assert!(packed.get_names().eq(map.get_names()));
    assert!(packed.get_sources().eq(map.get_sources()));
    assert!(packed.get_source_contents().eq(map.get_source_contents()));
    assert_eq!(packed.get_source(0), Some("0.js"));
    assert_eq!(packed.get_source_content(0), None);
    assert_eq!(packed.get_ignore_list(), Some(&[0][..]));
    assert_eq!(packed.get_debug_id(), map.get_debug_id());
    assert_eq!(packed.to_data_url(), map.to_data_url());

    let rebuilt = PackedSourceMap::new(
        Some("out.js".into()),
        packed.get_names().map(Into::into).collect(),
        None,
        packed.get_sources().map(|source| source.map(Into::into)).collect(),
        vec![],
        packed.mappings().clone(),
    );
    assert!(rebuilt.tokens().eq(packed.tokens()));
    assert_eq!(packed.to_json_string(), map.to_json_string());
}

#[test]
fn empty_and_invalid() {
    let empty = PackedSourceMap::default();
    assert_eq!(empty.token_count(), 0);
    assert_eq!(empty.to_json_string(), SourceMap::default().to_json_string());
    assert_eq!(empty.mappings().last(), None);

    for mappings in ["AAAA;;;", ";;;AAAA,C", ""] {
        let json =
            format!(r#"{{"version":3,"sources":["a.js"],"names":[],"mappings":"{mappings}"}}"#);
        let packed = PackedSourceMap::from_json_string(&json).unwrap();
        let map = SourceMap::from_json_string(&json).unwrap();
        assert_eq!(packed.to_json_string(), map.to_json_string());
        assert!(packed.tokens().eq(map.get_tokens().map(normalized)));
    }

    // A source, a name and a column that do not exist.
    for mappings in ["ACAA", "AAAAC", "D"] {
        let json =
            format!(r#"{{"version":3,"sources":["a.js"],"names":[],"mappings":"{mappings}"}}"#);
        assert!(SourceMap::from_json_string(&json).is_err());
        assert!(PackedSourceMap::from_json_string(&json).is_err());
    }
}

/// The `mappings` field cannot name an unmapped segment, so a name on an unmapped token is
/// dropped and does not move the name that the next named token is relative to.
#[test]
fn unmapped_token_names_are_dropped() {
    let map = SourceMap::new(
        None,
        vec!["a".into(), "b".into()],
        None,
        vec![Some("a.js".into())],
        vec![],
        vec![Token::new(0, 0, 0, 0, None, Some(1)), Token::new(0, 1, 0, 0, Some(0), Some(0))]
            .into_boxed_slice(),
        None,
    );
    let packed = map.clone().into_packed();
    assert_eq!(packed.to_json().mappings, "A,CAAAA");
    let json = packed.to_json_string();
    assert_eq!(json, map.to_json_string());
    let reparsed = PackedSourceMap::from_json_string(&json).unwrap();
    assert_eq!(reparsed.mappings(), packed.mappings());
}

/// Both builders take the name baseline of the next map from the last mapped token with a name.
#[test]
fn concat_ignores_unmapped_token_names() {
    let first = SourceMap::new(
        None,
        vec!["a".into(), "b".into()],
        None,
        vec![Some("first.js".into())],
        vec![],
        vec![Token::new(0, 0, 0, 0, Some(0), Some(0)), Token::new(0, 1, 0, 0, None, Some(1))]
            .into_boxed_slice(),
        None,
    );
    let second = SourceMap::new(
        None,
        vec!["c".into()],
        None,
        vec![Some("second.js".into())],
        vec![],
        vec![Token::new(0, 0, 0, 0, Some(0), Some(0))].into_boxed_slice(),
        None,
    );
    let expected =
        ConcatSourceMapBuilder::from_sourcemaps(&[(&first, 0), (&second, 1)]).into_sourcemap();
    let packed = [first.clone().into_packed(), second.clone().into_packed()];
    let joined = PackedConcatSourceMapBuilder::from_sourcemaps(&[(&packed[0], 0), (&packed[1], 1)])
        .into_sourcemap();
    assert_eq!(joined.to_json().mappings, "AAAAA,C;ACAAE");
    assert_eq!(joined.to_json_string(), expected.to_json_string());
}

/// Moving every token down, as a bundler does after removing a prefix from the generated code.
#[test]
fn mappings_can_be_replaced() {
    let mut packed = PackedSourceMap::from_json_string(FIXTURES[2]).unwrap();
    let map = SourceMap::from_json_string(FIXTURES[2]).unwrap();
    let shift = |token: Token| {
        Token::new(
            token.get_dst_line() + 2,
            token.get_dst_col(),
            token.get_src_line(),
            token.get_src_col(),
            token.get_source_id(),
            token.get_name_id(),
        )
    };
    let shifted: Mappings = packed.tokens().map(shift).collect();
    *packed.mappings_mut() = shifted;
    assert!(packed.tokens().eq(map.get_tokens().map(normalized).map(shift)));

    let json = packed.to_json_string();
    let reparsed = SourceMap::from_json_string(&json).unwrap();
    assert!(reparsed.get_tokens().eq(packed.tokens()));
    assert!(json.contains(r#""mappings":";;"#));
}
