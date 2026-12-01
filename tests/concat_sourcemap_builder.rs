use std::{borrow::Cow, fs};

use oxc_sourcemap::{
    ConcatSourceMapBuilder, SourceMap, SourceMapParts, SourcemapVisualizer, Token, TokenChunk,
};

#[test]
fn concat_sourcemap_builder_with_empty() {
    let dir = std::path::Path::new(file!())
        .parent()
        .unwrap()
        .join("fixtures_concat_sourcemap_builder/empty");

    // SourceMap borrows from its JSON input, so collect all js + js.map
    // strings into Vecs first to keep them alive for the whole builder
    // lifetime.
    let filenames = ["dep1.js", "dep2.js", "dep3.js"];
    let js_inputs: Vec<String> =
        filenames.iter().map(|f| fs::read_to_string(dir.join(f)).unwrap()).collect();
    let map_inputs: Vec<String> = filenames
        .iter()
        .map(|f| fs::read_to_string(dir.join(f).with_added_extension("map")).unwrap())
        .collect();
    let sourcemaps: Vec<SourceMap<'_>> =
        map_inputs.iter().map(|m| SourceMap::from_json_string(m).unwrap()).collect();

    let mut builder = ConcatSourceMapBuilder::default();
    let mut source = String::new();

    // dep2.js.map has { mappings: "" }
    for (sourcemap, js) in sourcemaps.iter().zip(&js_inputs) {
        builder.add_sourcemap(sourcemap, source.lines().count() as u32);
        source.push_str(js);
    }

    let sourcemap = builder.into_sourcemap();
    // encode and decode back to test token chunk serialization
    let encoded = sourcemap.to_json_string();
    let sourcemap = SourceMap::from_json_string(&encoded).unwrap();

    let visualizer_text = SourcemapVisualizer::new(&source, &sourcemap).get_text();
    insta::assert_snapshot!("empty", visualizer_text);
}

#[test]
fn chunk_baselines_find_ids_independently_and_keep_them_across_unmapped_maps() {
    let mapped = SourceMap::new(
        None,
        vec![Cow::Borrowed("name"); 4],
        None,
        vec![Some(Cow::Borrowed("input.js")); 3],
        vec![],
        vec![
            Token::new(0, 0, 0, 0, Some(0), Some(0)),
            Token::new(1, 0, 0, 0, Some(0), Some(3)),
            Token::new(2, 0, 0, 0, Some(2), None),
            Token::new(3, 0, 0, 0, None, None),
        ]
        .into_boxed_slice(),
        None,
    );
    let unmapped = SourceMap::new(
        None,
        vec![],
        None,
        vec![],
        vec![],
        vec![Token::new(0, 0, 0, 0, None, None)].into_boxed_slice(),
        None,
    );
    let last = SourceMap::new(
        None,
        vec![Cow::Borrowed("last")],
        None,
        vec![Some(Cow::Borrowed("last.js"))],
        vec![],
        vec![Token::new(0, 0, 0, 0, Some(0), Some(0))].into_boxed_slice(),
        None,
    );
    let mut builder = ConcatSourceMapBuilder::default();
    builder.add_sourcemap_owned(mapped, 0);
    builder.add_sourcemap_owned(unmapped, 10);
    builder.add_sourcemap_owned(SourceMap::default(), 20);
    builder.add_sourcemap_owned(last, 30);
    // An empty map adds no tokens; its chunk records the baseline that `last` leaves behind.
    builder.add_sourcemap_owned(SourceMap::default(), 40);
    let map = builder.into_sourcemap();
    let json = map.to_json_string();
    let decoded = SourceMap::from_json_string(&json).unwrap();
    assert_eq!(decoded.get_tokens().collect::<Vec<_>>(), map.get_tokens().collect::<Vec<_>>());

    let chunks = map.into_parts().token_chunks.unwrap();
    for chunk in &chunks[1..4] {
        assert_eq!(chunk.prev_source_id, 2);
        assert_eq!(chunk.prev_name_id, 3);
    }
    let after_last = &chunks[4];
    assert_eq!(
        (after_last.prev_source_id, after_last.prev_src_line, after_last.prev_src_col),
        (3, 0, 0)
    );
    assert_eq!(after_last.prev_name_id, 4);
}

/// The name of an unmapped token is not written, so the next map's names must not be
/// encoded relative to it.
#[test]
fn unmapped_token_names_do_not_move_the_name_baseline() {
    let first = SourceMap::new(
        None,
        vec![Cow::Borrowed("a"), Cow::Borrowed("b")],
        None,
        vec![Some(Cow::Borrowed("first.js"))],
        vec![],
        vec![Token::new(0, 0, 0, 0, Some(0), Some(0)), Token::new(0, 1, 0, 0, None, Some(1))]
            .into_boxed_slice(),
        None,
    );
    let second = SourceMap::new(
        None,
        vec![Cow::Borrowed("c")],
        None,
        vec![Some(Cow::Borrowed("second.js"))],
        vec![],
        vec![Token::new(0, 0, 0, 0, Some(0), Some(0))].into_boxed_slice(),
        None,
    );
    let map =
        ConcatSourceMapBuilder::from_sourcemaps(&[(&first, 0), (&second, 1)]).into_sourcemap();
    assert_eq!(map.to_json().mappings, "AAAAA,C;ACAAE");
    let json = map.to_json_string();
    let decoded = SourceMap::from_json_string(&json).unwrap();
    let last = decoded.get_tokens().last().unwrap();
    assert_eq!(decoded.get_name(last.get_name_id().unwrap()), Some("c"));
}

fn build_test_inputs() -> [SourceMap<'static>; 3] {
    [
        (vec!["foo", "foo2"], "foo.js", Token::new(1, 1, 1, 1, Some(0), Some(0))),
        (vec!["bar"], "bar.js", Token::new(1, 1, 1, 1, Some(0), Some(0))),
        (vec!["abc"], "abc.js", Token::new(1, 2, 2, 2, Some(0), Some(0))),
    ]
    .map(|(names, source, token)| {
        SourceMap::from_parts(SourceMapParts {
            names: names.into_iter().map(Cow::Borrowed).collect(),
            sources: vec![Some(source.into())],
            tokens: Box::new([token]),
            ..SourceMapParts::default()
        })
    })
}

fn assert_test_result(concat_sm: SourceMap<'_>) {
    let expected = SourceMap::new(
        None,
        vec![
            Cow::Borrowed("foo"),
            Cow::Borrowed("foo2"),
            Cow::Borrowed("bar"),
            Cow::Borrowed("abc"),
        ],
        None,
        vec![
            Some(Cow::Borrowed("foo.js")),
            Some(Cow::Borrowed("bar.js")),
            Some(Cow::Borrowed("abc.js")),
        ],
        vec![],
        vec![
            Token::new(1, 1, 1, 1, Some(0), Some(0)),
            Token::new(3, 1, 1, 1, Some(1), Some(2)),
            Token::new(3, 2, 2, 2, Some(2), Some(3)),
        ]
        .into_boxed_slice(),
        None,
    );

    assert_eq!(expected.to_json().mappings, concat_sm.to_json().mappings);

    let (concat_sm, expected) = (concat_sm.into_parts(), expected.into_parts());
    assert_eq!(concat_sm.tokens, expected.tokens);
    assert_eq!(concat_sm.sources, expected.sources);
    assert_eq!(concat_sm.names, expected.names);
    assert_eq!(
        concat_sm.token_chunks,
        Some(vec![
            TokenChunk::new(0, 1, 0, 0, 0, 0, 0, 0,),
            TokenChunk::new(1, 2, 1, 1, 1, 1, 0, 0,),
            TokenChunk::new(2, 3, 3, 1, 1, 1, 2, 1,)
        ])
    );
}

#[test]
fn add_sourcemap_in_loop() {
    let [sm1, sm2, sm3] = build_test_inputs();
    let inputs = [(&sm1, 0u32), (&sm2, 2), (&sm3, 2)];
    let mut builder = ConcatSourceMapBuilder::default();
    for (sourcemap, line_offset) in inputs {
        builder.add_sourcemap(sourcemap, line_offset);
    }
    assert_test_result(builder.into_sourcemap());
}

#[test]
fn from_sourcemaps() {
    let [sm1, sm2, sm3] = build_test_inputs();
    let builder = ConcatSourceMapBuilder::from_sourcemaps(&[(&sm1, 0), (&sm2, 2), (&sm3, 2)]);
    assert_test_result(builder.into_sourcemap());
}

#[test]
fn add_sourcemap_owned() {
    // Moving owned maps in must produce the same result as borrowing them.
    let [sm1, sm2, sm3] = build_test_inputs();
    let mut builder = ConcatSourceMapBuilder::default();
    builder.add_sourcemap_owned(sm1, 0);
    builder.add_sourcemap_owned(sm2, 2);
    builder.add_sourcemap_owned(sm3, 2);
    assert_test_result(builder.into_sourcemap());
}

#[test]
fn from_owned_sourcemaps() {
    let [sm1, sm2, sm3] = build_test_inputs();
    let builder = ConcatSourceMapBuilder::from_owned_sourcemaps(vec![(sm1, 0), (sm2, 2), (sm3, 2)]);
    assert_test_result(builder.into_sourcemap());
}

#[test]
fn serialization_after_unmapped_segments() {
    let mapped = |tokens: Vec<Token>| {
        SourceMap::from_parts(SourceMapParts {
            sources: vec![Some("input.js".into())],
            tokens: tokens.into_boxed_slice(),
            ..SourceMapParts::default()
        })
    };
    let first =
        mapped(vec![Token::new(0, 0, 3, 5, Some(0), None), Token::new(0, 8, 0, 0, None, None)]);
    let unmapped = SourceMap::from_parts(SourceMapParts {
        tokens: Box::new([Token::new(0, 0, 0, 0, None, None)]),
        ..SourceMapParts::default()
    });
    let next = mapped(vec![Token::new(0, 0, 2, 3, Some(0), None)]);

    for unmapped_count in [0, 2] {
        let mut builder = ConcatSourceMapBuilder::default();
        builder.add_sourcemap(&first, 0);
        for line in 1..=unmapped_count {
            builder.add_sourcemap(&unmapped, line);
        }
        builder.add_sourcemap(&next, unmapped_count + 1);
        let map = builder.into_sourcemap();
        let expected = Token::new(unmapped_count + 1, 0, 2, 3, Some(1), None);
        assert_eq!(map.get_tokens().last(), Some(expected));

        let json = map.to_json_string();
        for decoded in [
            SourceMap::from_json_string(&json).unwrap(),
            SourceMap::from_json(map.to_json()).unwrap(),
        ] {
            assert_eq!(decoded.get_tokens().last(), Some(expected));
        }
    }
}

#[test]
fn owned_moves_strings_into_owned_sourcemap() {
    // Two owned maps with owned content; the move-in path must preserve every string and
    // renumber `other`'s ids/lines, ending up as a `'static` map with no data lost.
    let a = SourceMap::new(
        None,
        vec![Cow::Owned("name_a".to_string())],
        None,
        vec![Some(Cow::Owned("a.js".to_string()))],
        vec![Some(Cow::Owned("a content".to_string()))],
        vec![Token::new(0, 0, 0, 0, Some(0), Some(0))].into_boxed_slice(),
        None,
    );
    let b = SourceMap::new(
        None,
        vec![Cow::Owned("name_b".to_string())],
        None,
        vec![Some(Cow::Owned("b.js".to_string()))],
        vec![Some(Cow::Owned("b content".to_string()))],
        vec![Token::new(0, 0, 0, 0, Some(0), Some(0))].into_boxed_slice(),
        None,
    );

    let owned =
        ConcatSourceMapBuilder::from_owned_sourcemaps(vec![(a, 0), (b, 5)]).into_owned_sourcemap();

    assert_eq!(owned.get_sources().collect::<Vec<_>>(), vec![Some("a.js"), Some("b.js")]);
    assert_eq!(owned.get_names().collect::<Vec<_>>(), vec!["name_a", "name_b"]);
    assert_eq!(owned.get_source_content(0), Some("a content"));
    assert_eq!(owned.get_source_content(1), Some("b content"));
    // `b`'s token is shifted by the line offset and renumbered onto the combined ids.
    assert_eq!(owned.get_token(1), Some(Token::new(5, 0, 0, 0, Some(1), Some(1))));
}

#[test]
fn owned_translates_after_tokenless_map() {
    // A first map that contributes a source but no tokens leaves `self.tokens` empty while the
    // source offset advances; the next map must still renumber its ids (not take the memcpy path).
    let tokenless = SourceMap::new(
        None,
        vec![],
        None,
        vec![Some(Cow::Owned("a.js".to_string()))],
        vec![Some(Cow::Owned("a content".to_string()))],
        vec![].into_boxed_slice(),
        None,
    );
    let with_token = SourceMap::new(
        None,
        vec![],
        None,
        vec![Some(Cow::Owned("b.js".to_string()))],
        vec![Some(Cow::Owned("b content".to_string()))],
        // Source id 0 within its own map; after concat it must point at "b.js" (combined index 1).
        vec![Token::new(0, 0, 0, 0, Some(0), None)].into_boxed_slice(),
        None,
    );

    let map = ConcatSourceMapBuilder::from_owned_sourcemaps(vec![(tokenless, 0), (with_token, 0)])
        .into_sourcemap();

    assert_eq!(map.get_sources().collect::<Vec<_>>(), vec![Some("a.js"), Some("b.js")]);
    assert_eq!(map.get_token(0).unwrap().get_source_id(), Some(1));
    assert_eq!(map.get_source_content(1), Some("b content"));
}

#[test]
fn owned_pads_missing_source_contents() {
    // First map has a source but no `sourcesContent`; the second map's content must stay attached
    // to its own source rather than shifting onto the first map's source id.
    let no_content = SourceMap::new(
        None,
        vec![],
        None,
        vec![Some(Cow::Owned("a.js".to_string()))],
        vec![],
        vec![Token::new(0, 0, 0, 0, Some(0), None)].into_boxed_slice(),
        None,
    );
    let with_content = SourceMap::new(
        None,
        vec![],
        None,
        vec![Some(Cow::Owned("b.js".to_string()))],
        vec![Some(Cow::Owned("b content".to_string()))],
        vec![Token::new(0, 0, 0, 0, Some(0), None)].into_boxed_slice(),
        None,
    );

    let map =
        ConcatSourceMapBuilder::from_owned_sourcemaps(vec![(no_content, 0), (with_content, 1)])
            .into_sourcemap();

    assert_eq!(map.get_sources().collect::<Vec<_>>(), vec![Some("a.js"), Some("b.js")]);
    assert_eq!(map.get_source_content(0), None);
    assert_eq!(map.get_source_content(1), Some("b content"));
}

#[test]
fn keeps_distinct_boundary_tokens() {
    // Boundary dedup only drops a token when it is *identical* to the
    // previous map's last token (same dst/src position and source/name id
    // after offsetting). Here the seam tokens differ, so nothing is
    // dropped — the counterpart to `dedups_identical_boundary_token`.
    let sm1 = SourceMap::new(
        None,
        vec![Cow::Borrowed("name1")],
        None,
        vec![Some(Cow::Borrowed("file1.js"))],
        vec![],
        vec![Token::new(1, 1, 1, 1, Some(0), Some(0)), Token::new(2, 5, 2, 5, Some(0), Some(0))]
            .into_boxed_slice(),
        None,
    );

    // sm2 has different source_id/name_id after offset, so won't deduplicate
    let sm2 = SourceMap::new(
        None,
        vec![Cow::Borrowed("name2")],
        None,
        vec![Some(Cow::Borrowed("file2.js"))],
        vec![],
        vec![
            Token::new(2, 5, 2, 5, Some(0), Some(0)), // Different source/name after offset
            Token::new(3, 10, 3, 10, Some(0), Some(0)),
        ]
        .into_boxed_slice(),
        None,
    );

    let mut builder = ConcatSourceMapBuilder::default();
    builder.add_sourcemap(&sm1, 0);
    builder.add_sourcemap(&sm2, 0);

    let concat_sm = builder.into_sourcemap();

    // Should have 4 tokens (no deduplication because source_id/name_id differ)
    assert_eq!(concat_sm.get_tokens().len(), 4);
}

#[test]
fn dedups_identical_boundary_token() {
    // When the second map contributes no sources/names, its first token can
    // translate to exactly the first map's last token. The boundary dedup
    // must then drop the duplicate rather than emit it twice.
    let map1 = SourceMap::new(
        None,
        vec![],
        None,
        vec![],
        vec![],
        vec![Token::new(0, 0, 0, 0, None, None), Token::new(2, 3, 0, 0, None, None)]
            .into_boxed_slice(),
        None,
    );
    let map2 = SourceMap::new(
        None,
        vec![],
        None,
        vec![],
        vec![],
        vec![Token::new(0, 3, 0, 0, None, None), Token::new(1, 9, 0, 0, None, None)]
            .into_boxed_slice(),
        None,
    );

    let mut builder = ConcatSourceMapBuilder::default();
    builder.add_sourcemap(&map1, 0);
    // `map2`'s first token shifted by `line_offset` 2 equals `map1`'s last token.
    builder.add_sourcemap(&map2, 2);
    let concat_sm = builder.into_sourcemap();

    // 2 from map1 + 1 from map2 (its first token was deduplicated at the seam).
    assert_eq!(concat_sm.get_tokens().len(), 3);
    assert_eq!(concat_sm.get_token(1), Some(Token::new(2, 3, 0, 0, None, None)));
    assert_eq!(concat_sm.get_token(2), Some(Token::new(3, 9, 0, 0, None, None)));
}

#[test]
fn translates_tokens_and_keeps_missing_ids() {
    // 100 sources and 1000 names ahead of the map under test.
    let prefix = SourceMap::new(
        None,
        vec![Cow::Borrowed("name"); 1000],
        None,
        vec![Some(Cow::Borrowed("prefix.js")); 100],
        vec![],
        vec![].into_boxed_slice(),
        None,
    );
    let map = SourceMap::new(
        None,
        vec![Cow::Borrowed("name"); 7],
        None,
        vec![Some(Cow::Borrowed("input.js")); 6],
        vec![],
        vec![Token::new(1, 2, 3, 4, Some(5), Some(6)), Token::new(2, 0, 0, 0, None, None)]
            .into_boxed_slice(),
        None,
    );
    let concat =
        ConcatSourceMapBuilder::from_sourcemaps(&[(&prefix, 0), (&map, 10)]).into_sourcemap();
    assert_eq!(
        concat.get_tokens().collect::<Vec<_>>(),
        [
            Token::new(11, 2, 3, 4, Some(105), Some(1006)),
            // A missing id stays missing rather than being shifted.
            Token::new(12, 0, 0, 0, None, None),
        ]
    );
}
