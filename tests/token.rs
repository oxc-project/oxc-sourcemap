use std::borrow::Cow;

use oxc_sourcemap::{SourceMap, Token};

fn sample_map() -> SourceMap<'static> {
    SourceMap::new(
        None,
        vec![Cow::Borrowed("name0")],
        None,
        vec![Some(Cow::Borrowed("src0.js"))],
        vec![Some(Cow::Borrowed("the source content"))],
        vec![Token::new(2, 3, 4, 5, Some(0), Some(0))].into_boxed_slice(),
        None,
    )
}

#[test]
fn token_getters() {
    let token = Token::new(1, 2, 3, 4, Some(5), Some(6));
    assert_eq!(token.get_dst_line(), 1);
    assert_eq!(token.get_dst_col(), 2);
    assert_eq!(token.get_src_line(), 3);
    assert_eq!(token.get_src_col(), 4);
    assert_eq!(token.get_source_id(), Some(5));
    assert_eq!(token.get_name_id(), Some(6));

    let missing = Token::new(0, 0, 0, 0, None, None);
    assert_eq!(missing.get_source_id(), None);
    assert_eq!(missing.get_name_id(), None);
}

#[test]
fn unmapped_token() {
    let token = Token::unmapped(1, 2);
    assert_eq!(token.get_dst_line(), 1);
    assert_eq!(token.get_dst_col(), 2);
    assert_eq!(token.get_src_line(), 0);
    assert_eq!(token.get_src_col(), 0);
    assert_eq!(token.get_source_id(), None);
    assert_eq!(token.get_name_id(), None);
}

#[test]
fn source_view_token_accessors() {
    let sm = sample_map();
    let token = sm.get_source_view_token(0).unwrap();
    assert_eq!(token.get_dst_line(), 2);
    assert_eq!(token.get_dst_col(), 3);
    assert_eq!(token.get_src_line(), 4);
    assert_eq!(token.get_src_col(), 5);
    assert_eq!(token.get_source_id(), Some(0));
    assert_eq!(token.get_name_id(), Some(0));
    assert_eq!(token.get_name(), Some("name0"));
    assert_eq!(token.get_source(), Some("src0.js"));
    assert_eq!(token.get_source_content(), Some("the source content"));
    assert_eq!(token.get_source_and_content(), Some(("src0.js", "the source content")));
    assert_eq!(token.to_tuple(), (Some("src0.js"), 4, 5, Some("name0")));
}

#[test]
fn source_view_token_without_ids() {
    let sm = SourceMap::new(
        None,
        vec![],
        None,
        vec![],
        vec![],
        vec![Token::new(0, 0, 0, 0, None, None)].into_boxed_slice(),
        None,
    );
    let token = sm.get_source_view_token(0).unwrap();
    assert_eq!(token.get_name(), None);
    assert_eq!(token.get_source(), None);
    assert_eq!(token.get_source_content(), None);
    assert_eq!(token.get_source_and_content(), None);
}

#[test]
fn range_mapping_flag() {
    let token = Token::new(2, 4, 10, 6, Some(3), Some(1));
    let range = token.with_range(true);
    assert!(!token.is_range());
    assert!(range.is_range());
    // The flag does not change the other fields.
    assert_eq!(range.get_source_id(), Some(3));
    assert_eq!(range.get_name_id(), Some(1));
    assert_eq!((range.get_dst_line(), range.get_dst_col()), (2, 4));
    assert_ne!(range, token);
    assert_eq!(range.with_range(false), token);
    // Only a mapping with an original position can be a range mapping.
    assert!(!Token::unmapped(0, 0).with_range(true).is_range());
}

#[test]
fn range_mapping_src_position_at() {
    let range = Token::new(2, 4, 10, 6, Some(0), None).with_range(true);
    // On the range's line, the original column advances with the generated column.
    assert_eq!(range.src_position_at(2, 4), (10, 6));
    assert_eq!(range.src_position_at(2, 9), (10, 11));
    // On later lines, the original line advances and the column is the generated column.
    assert_eq!(range.src_position_at(3, 0), (11, 0));
    assert_eq!(range.src_position_at(4, 3), (12, 3));
    // A regular mapping maps every position it covers to its original position.
    assert_eq!(range.with_range(false).src_position_at(4, 3), (10, 6));
}

/// Source ids that do not fit next to the range flag are missing ids, not other sources or range
/// mappings.
#[test]
fn source_id_out_of_range() {
    const MAX: u32 = (1 << 31) - 2;
    let token = Token::new(0, 0, 0, 0, Some(MAX), None);
    assert_eq!((token.get_source_id(), token.is_range()), (Some(MAX), false));
    let range = token.with_range(true);
    assert_eq!((range.get_source_id(), range.is_range()), (Some(MAX), true));

    for id in [MAX + 1, 1 << 31, (1 << 31) + 1, u32::MAX] {
        let token = Token::new(0, 0, 0, 0, Some(id), None);
        assert_eq!((token.get_source_id(), token.is_range()), (None, false), "{id}");
        assert!(!token.with_range(true).is_range(), "{id}");
    }
}
