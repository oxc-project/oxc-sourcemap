//! Decoding of source map JSON into [`SourceMap`], following
//! [ECMA-426](https://tc39.es/ecma426/#sec-decoding-source-maps).
//!
//! Where the spec lets a decoder "optionally report an error", decoding fails, except for the
//! scope information (see [`ScopeDecodeMode`](crate::ScopeDecodeMode)) and an invalid `debugId`,
//! which is ignored.
//!
//! The mappings decoder started as a port of
//! <https://github.com/getsentry/rust-sourcemap/blob/9.1.0/src/decoder.rs>.

use std::borrow::Cow;

#[cfg(feature = "napi")]
use napi_derive::napi;

use crate::concat_sourcemap_builder::{ScopeInput, join_scope_inputs};
use crate::error::{Error, Result};
use crate::scopes::Offsets;
use crate::token::INVALID_ID;
use crate::{SourceMap, Token};

/// See <https://tc39.es/ecma426/#sec-source-map-format>.
// `FromNapiValue` is written by hand in `crate::napi`, to read `scopes` and `ranges` leniently.
#[cfg_attr(feature = "napi", napi(object, js_name = "JSONSourceMap", object_from_js = false))]
pub struct JSONSourceMap {
    /// The version field, must be 3.
    pub version: u32,
    /// An optional name of the generated code that this source map is associated with.
    pub file: Option<String>,
    /// A string with the encoded mapping data.
    pub mappings: String,
    /// An optional source root, useful for relocating source files on a server or removing repeated values in the "sources" entry.
    /// This value is prepended to the individual entries in the "source" field.
    pub source_root: Option<String>,
    /// A list of original sources used by the "mappings" entry, with `None` for unknown names.
    #[cfg_attr(feature = "napi", napi(ts_type = "Array<string | null>"))]
    pub sources: Vec<Option<String>>,
    /// An optional list of source content, useful when the "source" can't be hosted.
    /// The contents are listed in the same order as the sources in line 5. "null" may be used if some original sources should be retrieved by name.
    #[cfg_attr(feature = "napi", napi(ts_type = "Array<string | null>"))]
    pub sources_content: Option<Vec<Option<String>>>,
    /// A list of symbol names used by the "mappings" entry.
    pub names: Vec<String>,
    /// An optional field containing the debugId for this sourcemap
    /// ([Debug ID proposal](https://github.com/tc39/ecma426/blob/main/proposals/debug-id.md)).
    ///
    /// Decoding ignores a value that is not a UUID.
    pub debug_id: Option<String>,
    /// Identifies third-party sources (such as framework code or bundler-generated code), allowing developers to avoid code that they don't want to see or step through, without having to configure this beforehand.
    /// The `ignoreList` field refers to the `sources` array, and lists the indices of all the known third-party sources in that source map.
    /// When parsing the source map, developer tools can use this to determine sections of the code that the browser loads and runs that could be automatically ignore-listed.
    /// JSON input falls back to the deprecated `x_google_ignoreList` when `ignoreList` is missing or null.
    #[cfg_attr(feature = "napi", napi(js_name = "ignoreList"))]
    pub ignore_list: Option<Vec<u32>>,
    /// Encoded original scopes, one entry per source with `None` for sources without scope
    /// information. See [`SourceMap::decode_scope_info`].
    ///
    /// JSON input that is not a list (such as the single-string encoding of earlier drafts of
    /// the proposal) is ignored.
    #[cfg_attr(feature = "napi", napi(ts_type = "Array<string | null>"))]
    pub scopes: Option<Vec<Option<String>>>,
    /// Encoded generated ranges, as a list of segments. See [`SourceMap::decode_scope_info`].
    ///
    /// JSON input that is a single string is read as one segment, anything else that is not a
    /// list is ignored.
    pub ranges: Option<Vec<String>>,
}

/// Deserializes a regular source map. An index map (with a `sections` field) is an error, since
/// `JSONSourceMap` has no room for its sections: use [`SourceMap::from_json_string`] instead.
impl<'de> serde::Deserialize<'de> for JSONSourceMap {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::Error as _;
        let json: BorrowedJSONSourceMap<'de> = serde::Deserialize::deserialize(deserializer)?;
        if json.sections.is_some() {
            return Err(D::Error::custom(
                "`JSONSourceMap` does not support index maps, use `SourceMap::from_json_string`",
            ));
        }
        let mappings = json.mappings.ok_or_else(|| D::Error::missing_field("mappings"))?;
        let sources = json.sources.ok_or_else(|| D::Error::missing_field("sources"))?;
        Ok(Self {
            version: json.version,
            file: json.file.map(|s| s.0.into_owned()),
            mappings: mappings.0.into_owned(),
            source_root: json.source_root.map(|s| s.0.into_owned()),
            sources: sources.into_iter().map(|source| source.map(|s| s.0.into_owned())).collect(),
            sources_content: json.sources_content.map(|content| {
                content.into_iter().map(|item| item.map(|s| s.0.into_owned())).collect()
            }),
            names: json.names.into_iter().map(|s| s.0.into_owned()).collect(),
            debug_id: json.debug_id.map(|s| s.0.into_owned()),
            ignore_list: resolve_ignore_list(json.ignore_list, json.x_google_ignore_list)
                .map_err(serde::de::Error::custom)?,
            scopes: json
                .scopes
                .0
                .map(|scopes| scopes.into_iter().map(|scope| scope.map(Cow::into_owned)).collect()),
            ranges: json.ranges.0.map(|ranges| ranges.into_iter().map(Cow::into_owned).collect()),
        })
    }
}

fn deserialize_version<'de, D>(deserializer: D) -> std::result::Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    let version = u32::deserialize(deserializer)?;
    if version != 3 {
        return Err(serde::de::Error::custom(format!("unsupported source map version: {version}")));
    }
    Ok(version)
}

pub fn decode(json: JSONSourceMap) -> Result<SourceMap<'static>> {
    if json.version != 3 {
        return Err(Error::BadJson(<serde_json::Error as serde::de::Error>::custom(format!(
            "unsupported source map version: {}",
            json.version
        ))));
    }
    validate_ignore_list(json.ignore_list.as_deref(), json.sources.len())?;

    let tokens = decode_mapping(&json.mappings, json.names.len(), json.sources.len())?;
    Ok(SourceMap {
        file: json.file.map(Cow::Owned),
        names: json.names.into_iter().map(Cow::Owned).collect(),
        source_root: json.source_root.map(Cow::Owned),
        sources: json.sources.into_iter().map(|source| source.map(Cow::Owned)).collect(),
        source_contents: json
            .sources_content
            .map(|content| content.into_iter().map(|c| c.map(Cow::Owned)).collect())
            .unwrap_or_default(),
        tokens: tokens.into_boxed_slice(),
        token_chunks: None,
        ignore_list: json.ignore_list,
        debug_id: json.debug_id.filter(|id| is_debug_id(id)).map(Cow::Owned),
        scopes: json.scopes.map(|scopes| scopes.into_iter().map(|s| s.map(Cow::Owned)).collect()),
        ranges: json.ranges.map(|ranges| ranges.into_iter().map(Cow::Owned).collect()),
    })
}

/// Whether `id` is a Debug ID: a UUID in the `8-4-4-4-12` hexadecimal format.
fn is_debug_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

// Serde's `borrow` attribute only specializes deserialization for a direct
// `Cow<str>` field, not one nested inside `Option` or `Vec`. Wrap each string
// so unescaped array entries and optional fields also borrow from the input.
#[derive(serde::Deserialize)]
#[serde(transparent)]
struct BorrowedString<'a>(#[serde(borrow)] Cow<'a, str>);

/// Private deserialization shape that borrows directly from the JSON input
/// when no escapes are present. The lifetime `'a` is the input buffer's
/// lifetime: each `Cow::Borrowed` is a zero-copy slice into that buffer, and
/// only escaped strings (which serde_json must unescape into a fresh `String`)
/// land in `Cow::Owned`.
///
/// It covers both regular and index maps, so the fields that only one of them
/// requires are optional here.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct BorrowedJSONSourceMap<'a> {
    #[serde(deserialize_with = "deserialize_version")]
    version: u32,
    #[serde(borrow)]
    file: Option<BorrowedString<'a>>,
    #[serde(borrow)]
    mappings: Option<BorrowedString<'a>>,
    #[serde(borrow)]
    source_root: Option<BorrowedString<'a>>,
    #[serde(borrow)]
    sources: Option<Vec<Option<BorrowedString<'a>>>>,
    #[serde(borrow)]
    sources_content: Option<Vec<Option<BorrowedString<'a>>>>,
    #[serde(borrow, default)]
    names: Vec<BorrowedString<'a>>,
    #[serde(borrow)]
    debug_id: Option<BorrowedString<'a>>,
    ignore_list: Option<Vec<u32>>,
    // Defer legacy type validation until fallback is needed. The standard
    // `ignoreList` takes precedence, even if the legacy value is malformed.
    #[serde(rename = "x_google_ignoreList")]
    x_google_ignore_list: Option<serde_json::Value>,
    #[serde(borrow, default)]
    scopes: LenientScopes<'a>,
    #[serde(borrow, default)]
    ranges: LenientRanges<'a>,
    /// The sections of an index map.
    #[serde(borrow)]
    sections: Option<Vec<BorrowedSection<'a>>>,
}

/// An entry of an index map's `sections`.
#[derive(serde::Deserialize)]
struct BorrowedSection<'a> {
    offset: SectionOffset,
    #[serde(borrow)]
    map: BorrowedJSONSourceMap<'a>,
}

/// Where a section starts in the generated code.
#[derive(serde::Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct SectionOffset {
    line: u32,
    column: u32,
}

/// The `scopes` field: a list of strings or nulls. A value of any other shape is ignored rather
/// than failing the whole source map, as the spec asks of consumers. This also covers the
/// single-string encoding of earlier drafts, which the current encoding cannot read.
#[derive(Default)]
struct LenientScopes<'a>(Option<Vec<Option<Cow<'a, str>>>>);

/// The `ranges` field: a list of strings. A single string, as in earlier drafts, is one segment.
/// A value of any other shape is ignored.
#[derive(Default)]
struct LenientRanges<'a>(Option<Vec<Cow<'a, str>>>);

/// A string, or `None` for a value of any other type.
struct LenientString<'a>(Option<Cow<'a, str>>);

/// Defines a visitor that accepts any JSON value, with the given handlers for strings and arrays
/// and `$default` for everything else.
macro_rules! lenient_visitor {
    (
        $visitor:ident -> $value:ty, $expecting:literal,
        str($s:ident) => $str:expr,
        seq($seq:ident) => $seq_expr:expr,
        default => $default:expr $(,)?
    ) => {
        struct $visitor<'a>(std::marker::PhantomData<&'a ()>);

        impl<'de: 'a, 'a> serde::de::Visitor<'de> for $visitor<'a> {
            type Value = $value;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str($expecting)
            }

            fn visit_borrowed_str<E: serde::de::Error>(
                self,
                v: &'de str,
            ) -> std::result::Result<Self::Value, E> {
                let $s: Cow<'a, str> = Cow::Borrowed(v);
                Ok($str)
            }

            fn visit_str<E: serde::de::Error>(
                self,
                v: &str,
            ) -> std::result::Result<Self::Value, E> {
                let $s: Cow<'a, str> = Cow::Owned(v.to_owned());
                Ok($str)
            }

            fn visit_string<E: serde::de::Error>(
                self,
                v: String,
            ) -> std::result::Result<Self::Value, E> {
                let $s: Cow<'a, str> = Cow::Owned(v);
                Ok($str)
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut $seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                $seq_expr
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                while map.next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?.is_some() {}
                Ok($default)
            }

            fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok($default)
            }

            fn visit_none<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok($default)
            }

            fn visit_bool<E: serde::de::Error>(
                self,
                _: bool,
            ) -> std::result::Result<Self::Value, E> {
                Ok($default)
            }

            fn visit_i64<E: serde::de::Error>(self, _: i64) -> std::result::Result<Self::Value, E> {
                Ok($default)
            }

            fn visit_u64<E: serde::de::Error>(self, _: u64) -> std::result::Result<Self::Value, E> {
                Ok($default)
            }

            fn visit_f64<E: serde::de::Error>(self, _: f64) -> std::result::Result<Self::Value, E> {
                Ok($default)
            }
        }
    };
}

lenient_visitor! {
    LenientStringVisitor -> LenientString<'a>, "a string",
    str(s) => LenientString(Some(s)),
    seq(seq) => {
        while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
        Ok(LenientString(None))
    },
    default => LenientString(None),
}

lenient_visitor! {
    LenientScopesVisitor -> LenientScopes<'a>, "a list of strings",
    str(_s) => LenientScopes(None),
    seq(seq) => {
        let mut scopes = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(LenientString(scope)) = seq.next_element()? {
            scopes.push(scope);
        }
        Ok(LenientScopes(Some(scopes)))
    },
    default => LenientScopes(None),
}

lenient_visitor! {
    LenientRangesVisitor -> LenientRanges<'a>, "a list of strings",
    str(s) => LenientRanges(Some(vec![s])),
    seq(seq) => {
        let mut ranges = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(LenientString(segment)) = seq.next_element()? {
            // Per the spec, a non-string entry reads as an empty string.
            ranges.push(segment.unwrap_or_default());
        }
        Ok(LenientRanges(Some(ranges)))
    },
    default => LenientRanges(None),
}

impl<'de: 'a, 'a> serde::Deserialize<'de> for LenientString<'a> {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_any(LenientStringVisitor(std::marker::PhantomData))
    }
}

impl<'de: 'a, 'a> serde::Deserialize<'de> for LenientScopes<'a> {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_any(LenientScopesVisitor(std::marker::PhantomData))
    }
}

impl<'de: 'a, 'a> serde::Deserialize<'de> for LenientRanges<'a> {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_any(LenientRangesVisitor(std::marker::PhantomData))
    }
}

fn resolve_ignore_list(
    ignore_list: Option<Vec<u32>>,
    x_google_ignore_list: Option<serde_json::Value>,
) -> serde_json::Result<Option<Vec<u32>>> {
    match ignore_list {
        Some(list) => Ok(Some(list)),
        None => x_google_ignore_list.map(serde_json::from_value).transpose(),
    }
}

/// Parse and decode a source map or an index map
/// ([ParseSourceMap](https://tc39.es/ecma426/#sec-ParseSourceMap)).
pub fn decode_from_string(value: &str) -> Result<SourceMap<'_>> {
    decode_any(serde_json::from_str(value)?)
}

/// Decode a source map or an index map
/// ([DecodeSourceMap](https://tc39.es/ecma426/#sec-DecodeSourceMap)).
fn decode_any(json: BorrowedJSONSourceMap<'_>) -> Result<SourceMap<'_>> {
    if json.sections.is_some() { decode_index_map(json) } else { decode_borrowed(json) }
}

/// Decode a regular source map.
fn decode_borrowed(json: BorrowedJSONSourceMap<'_>) -> Result<SourceMap<'_>> {
    let missing = |field| Error::BadJson(serde::de::Error::missing_field(field));
    let mappings = json.mappings.ok_or_else(|| missing("mappings"))?;
    let sources = json.sources.ok_or_else(|| missing("sources"))?;

    let ignore_list = resolve_ignore_list(json.ignore_list, json.x_google_ignore_list)?;
    validate_ignore_list(ignore_list.as_deref(), sources.len())?;

    let tokens = decode_mapping(&mappings.0, json.names.len(), sources.len())?;

    Ok(SourceMap {
        file: json.file.map(|s| s.0),
        names: json.names.into_iter().map(|s| s.0).collect(),
        source_root: json.source_root.map(|s| s.0),
        sources: sources.into_iter().map(|source| source.map(|s| s.0)).collect(),
        source_contents: json
            .sources_content
            .unwrap_or_default()
            .into_iter()
            .map(|item| item.map(|s| s.0))
            .collect(),
        tokens: tokens.into_boxed_slice(),
        token_chunks: None,
        ignore_list,
        debug_id: json.debug_id.map(|s| s.0).filter(|id| is_debug_id(id)),
        scopes: json.scopes.0,
        ranges: json.ranges.0,
    })
}

/// Decode an index map
/// ([DecodeIndexSourceMap](https://tc39.es/ecma426/#sec-DecodeIndexSourceMap)) by joining its
/// sections into one regular map.
///
/// A section's map may be an index map itself. Each section's `sourceRoot` is prepended to its
/// sources, since the result has a single `sourceRoot`. The sections' original scopes are kept,
/// but generated ranges are dropped: the Scopes proposal does not define them for index maps.
fn decode_index_map(json: BorrowedJSONSourceMap<'_>) -> Result<SourceMap<'_>> {
    if json.mappings.is_some() {
        return Err(Error::InvalidIndexMap("an index map cannot have a `mappings` field"));
    }
    let mut map = SourceMap {
        file: json.file.map(|s| s.0),
        debug_id: json.debug_id.map(|s| s.0).filter(|id| is_debug_id(id)),
        ..SourceMap::default()
    };
    let mut tokens = Vec::new();
    let mut ignore_list: Option<Vec<u32>> = None;
    let mut scope_inputs = Vec::new();
    let mut previous_offset = None;
    let mut previous_last_mapping = None;

    for BorrowedSection { offset, map: section } in json.sections.unwrap_or_default() {
        // Sections must be sorted, and each must start after the previous section's last mapping.
        // The spec's algorithm only rejects a section starting *before* that mapping, but then the
        // sections would still overlap at it.
        if previous_offset.is_some_and(|previous| offset < previous)
            || previous_last_mapping.is_some_and(|last| (offset.line, offset.column) <= last)
        {
            return Err(Error::InvalidIndexMap("sections must be sorted and must not overlap"));
        }
        // Nesting is bounded by `serde_json`'s recursion limit.
        let section = decode_any(section)?.into_parts();
        let source_offset = map.sources.len() as u32;
        let name_offset = map.names.len() as u32;

        tokens.reserve(section.tokens.len());
        for token in &section.tokens {
            let token = token
                .offset_by_section(offset.line, offset.column, source_offset, name_offset)
                .ok_or(Error::InvalidIndexMap("a mapping is offset past the largest position"))?;
            tokens.push(token);
        }
        if let Some(last) = tokens.last().filter(|_| !section.tokens.is_empty()) {
            previous_last_mapping = Some((last.dst_line, last.dst_col));
        }
        previous_offset = Some(offset);

        if let Some(section_ignore_list) = section.ignore_list {
            let ignore_list = ignore_list.get_or_insert_with(Vec::new);
            ignore_list.extend(section_ignore_list.into_iter().map(|index| index + source_offset));
        }
        if section.scopes.is_some() {
            scope_inputs.push(ScopeInput::new(
                section.scopes,
                None,
                section.names.len(),
                section.sources.len(),
                Offsets { line: 0, source: source_offset, name: name_offset },
            ));
        }
        let prefix = source_root_prefix(section.source_root.as_deref());
        let mut source_contents = section.source_contents;
        source_contents.resize(section.sources.len(), None);
        map.sources.extend(section.sources.into_iter().map(|source| {
            source.map(|source| match &prefix {
                Some(prefix) => Cow::Owned(format!("{prefix}{source}")),
                None => source,
            })
        }));
        map.source_contents.extend(source_contents);
        map.names.extend(section.names);
    }

    map.tokens = tokens.into_boxed_slice();
    map.ignore_list = ignore_list;
    map.scopes = join_scope_inputs(scope_inputs, map.sources.len()).0;
    Ok(map)
}

/// The prefix that `sourceRoot` adds to each source
/// ([DecodeSourceMapSources](https://tc39.es/ecma426/#sec-DecodeSourceMapSources)): the root,
/// with a trailing `/` when it has none.
///
/// An empty `sourceRoot` adds nothing, as in browsers and the tc39 test suite, where the spec's
/// algorithm would add `/`.
fn source_root_prefix(source_root: Option<&str>) -> Option<String> {
    let root = source_root.filter(|root| !root.is_empty())?;
    Some(if root.ends_with('/') { root.to_owned() } else { format!("{root}/") })
}

fn validate_ignore_list(ignore_list: Option<&[u32]>, sources_len: usize) -> Result<()> {
    if let Some(ignore_list) = ignore_list {
        for &idx in ignore_list {
            if idx as usize >= sources_len {
                return Err(Error::BadSourceReference(idx));
            }
        }
    }
    Ok(())
}

/// Decode the `mappings` field
/// ([DecodeMappings](https://tc39.es/ecma426/#sec-DecodeMappings)), sorted by generated
/// position.
fn decode_mapping(mapping: &str, names_len: usize, sources_len: usize) -> Result<Vec<Token>> {
    let mapping = mapping.as_bytes();

    let mut tokens: Vec<Token> = Vec::with_capacity(estimate_token_capacity(mapping));

    let mut dst_line = 0u32;
    let mut dst_col = 0u32;
    let mut src_id = 0;
    let mut src_line = 0;
    let mut src_col = 0;
    let mut name_id = 0;
    // The bitwise OR of all generated column deltas, which is negative when a column moves
    // backwards and the segments of its line are out of order.
    let mut column_deltas = 0i64;

    // Source map segments are delta-encoded and interpreted relative to previous values.
    //
    // Segment arity:
    // * 1 field: generated column
    // * 4 fields: generated column, source id, source line, source column
    // * 5 fields: 4-field segment + name id
    //
    // Delimiters:
    // * `,` separates segments on the same generated line
    // * `;` advances generated line and resets generated column
    let mut cursor = 0usize;
    let mut nums = [0i64; 5];
    'lines: loop {
        // At the start of a line: an empty line, the end, or the line's first segment.
        match mapping.get(cursor) {
            None => break,
            Some(b';') => {
                // New destination line. Destination columns are line-relative.
                dst_line = dst_line.wrapping_add(1);
                dst_col = 0;
                cursor += 1;
                continue;
            }
            Some(_) => {}
        }
        loop {
            // A segment follows the start of a line and each `,`. Where a `,` is followed by a
            // delimiter or the end instead, this fails on a segment without values.
            let nums_len = parse_vlq_segment_into(mapping, &mut cursor, &mut nums)?;

            // `nums[0]` is always generated column delta.
            column_deltas |= nums[0];
            let new_dst_col = i64::from(dst_col) + nums[0];
            dst_col = u32::try_from(new_dst_col).map_err(|_| Error::BadSegmentSize(0))?;

            let mut src = INVALID_ID;
            let mut name = INVALID_ID;

            if nums_len > 1 {
                if nums_len != 4 && nums_len != 5 {
                    return Err(Error::BadSegmentSize(nums_len as u32));
                }

                // Source/name fields are also delta-encoded.
                let new_src_id = i64::from(src_id) + nums[1];
                if new_src_id < 0 || new_src_id >= sources_len as i64 {
                    return Err(Error::BadSourceReference(
                        u32::try_from(new_src_id).unwrap_or(INVALID_ID),
                    ));
                }
                src_id = new_src_id as u32;
                src = src_id;

                let new_src_line = i64::from(src_line) + nums[2];
                src_line = u32::try_from(new_src_line).map_err(|_| Error::BadSegmentSize(0))?;

                let new_src_col = i64::from(src_col) + nums[3];
                src_col = u32::try_from(new_src_col).map_err(|_| Error::BadSegmentSize(0))?;

                if nums_len > 4 {
                    name_id = u32::try_from(i64::from(name_id) + nums[4])
                        .map_err(|_| Error::BadNameReference(INVALID_ID))?;
                    if name_id as usize >= names_len {
                        return Err(Error::BadNameReference(name_id));
                    }
                    name = name_id;
                }
            }

            tokens.push(Token::new(
                dst_line,
                dst_col,
                src_line,
                src_col,
                if src == INVALID_ID { None } else { Some(src) },
                if name == INVALID_ID { None } else { Some(name) },
            ));

            // The segment ends at a delimiter or at the end.
            if mapping.get(cursor) != Some(&b',') {
                continue 'lines;
            }
            cursor += 1;
        }
    }

    // The spec sorts mappings by generated position. Lines are already in order, and the sort is
    // stable, so mappings at the same position keep their order.
    if column_deltas < 0 {
        tokens.sort_by_key(|token| (token.dst_line, token.dst_col));
    }
    Ok(tokens)
}

/// Fast path for the dominant sourcemap segment shapes: a 4- or 5-field
/// segment whose VLQ values are all single-byte (no continuation bit),
/// terminated by `,` / `;` / end-of-input. Both arities are handled because
/// real bundler output splits roughly 60% 4-field / 25% 5-field (named)
/// segments; covering only one shape would send the other through the
/// general parser.
///
/// Fills `nums` and returns the field count (the caller advances `cursor`
/// by the same amount). Returns `None` without consuming anything when the
/// shape doesn't match, so the general parser can handle multi-byte VLQs,
/// other arities, and diagnostics.
///
/// Byte 4 is probed lazily, after the 4-lane decode, because its meaning is
/// what distinguishes the two arities: in a 4-field segment it is the
/// terminator (or absent at end of input), in a 5-field segment it is the
/// name field. It cannot join the packed lane test for the same reason, and
/// decoding all 5 lanes eagerly and branching afterwards benchmarked slightly
/// slower — the branch predictor already speculates into the 5th-field
/// handling when needed, so eager decoding only adds wasted work per
/// 4-field segment.
#[inline(always)]
fn try_fast_4_or_5_segment(mapping: &[u8], cursor: usize, nums: &mut [i64; 5]) -> Option<usize> {
    let rest = &mapping[cursor..];
    if rest.len() < 4 {
        return None;
    }

    let v = [
        B64_DECODE.0[rest[0] as usize] as u8,
        B64_DECODE.0[rest[1] as usize] as u8,
        B64_DECODE.0[rest[2] as usize] as u8,
        B64_DECODE.0[rest[3] as usize] as u8,
    ];
    // A table entry with any of the top three bits set (`& 0xE0`) is a
    // delimiter, an invalid byte, or has the VLQ continuation bit (32..=63).
    if (v[0] | v[1] | v[2] | v[3]) & 0xE0 != 0 {
        return None;
    }

    for i in 0..4 {
        nums[i] = single_digit_value(v[i]);
    }

    let Some(&b4) = rest.get(4) else { return Some(4) };
    let v4 = B64_DECODE.0[b4 as usize] as u8;
    if is_delimiter(v4) {
        return Some(4);
    }

    // the byte must be a single-byte 5th field with the segment ending right
    // after it, else fall back (6+ fields, or a multi-byte VLQ anywhere in
    // the segment).
    if v4 & 0xE0 != 0
        || rest.get(5).is_some_and(|&b5| !is_delimiter(B64_DECODE.0[b5 as usize] as u8))
    {
        return None;
    }
    nums[4] = single_digit_value(v4);
    Some(5)
}

/// Whether a [`B64_DECODE`] entry marks a segment (`,`) or line (`;`)
/// delimiter.
#[inline(always)]
fn is_delimiter(entry: u8) -> bool {
    entry == DELIMITER as u8
}

/// [`B64_DECODE`] entry of `,` and `;`.
const DELIMITER: i8 = -1;
/// [`B64_DECODE`] entry of bytes that are neither base64 nor a delimiter.
const INVALID: i8 = i8::MIN;

// Align B64 lookup table on 64-byte boundary for better cache performance
#[repr(align(64))]
struct Aligned64([i8; 256]);

/// VLQ decode table. Entry semantics:
/// * `0..=63` — base64 payload; bit 5 (value >= 32) is the VLQ continuation flag.
/// * [`DELIMITER`] — segment (`,`) or line (`;`) delimiter, terminates a value scan.
/// * [`INVALID`] — any other byte, which fails decoding.
///
/// Both negative entries have the top three bits set, so a single `& 0xE0` test
/// tells a single-digit value apart from everything else.
static B64_DECODE: Aligned64 = build_b64_decode();

const fn build_b64_decode() -> Aligned64 {
    let mut table = [INVALID; 256];
    let mut i = 0;
    while i < 26 {
        table[(b'A' + i) as usize] = i as i8;
        table[(b'a' + i) as usize] = 26 + i as i8;
        i += 1;
    }
    let mut i = 0;
    while i < 10 {
        table[(b'0' + i) as usize] = 52 + i as i8;
        i += 1;
    }
    table[b'+' as usize] = 62;
    table[b'/' as usize] = 63;
    table[b',' as usize] = DELIMITER;
    table[b';' as usize] = DELIMITER;
    Aligned64(table)
}

/// Pick a `Vec<Token>` capacity for `decode_mapping`.
///
/// Two regimes:
/// * Small mappings (< 256 bytes) — exact `,`/`;` count. The scan itself is
///   cheap on a few hundred bytes, and getting capacity *exact* lets the
///   trailing `Vec::into_boxed_slice` in `decode_from_string` skip its
///   shrink-realloc. That realloc dominates the per-iteration cost on tiny
///   benchmarks (32-byte fixtures), so an over-estimate would regress them.
/// * Larger mappings — `len / 4 + 1`. The scan would itself become the
///   dominant cost (~15-20 µs on the xlarge perf fixture). The heuristic is
///   close to typical sourcemap density (~4-5 bytes per segment); `Vec::push`
///   handles under-estimates via geometric growth, and the trailing
///   `into_boxed_slice` shrinks any over-allocation back to exact size.
fn estimate_token_capacity(mapping: &[u8]) -> usize {
    const EXACT_SCAN_THRESHOLD: usize = 256;
    if mapping.len() < EXACT_SCAN_THRESHOLD {
        let mut n = 1usize;
        for &b in mapping {
            if b == b',' || b == b';' {
                n += 1;
            }
        }
        n
    } else {
        mapping.len() / 4 + 1
    }
}

/// Parse one VLQ segment at `cursor` and stop at `,` / `;` / end-of-input.
///
/// Returns the number of decoded values in the segment. Values are written into
/// `rv` for the first 5 fields (the maximum valid segment size). If the segment
/// contains more than 5 fields, we keep parsing and counting so the caller can
/// reject it with `BadSegmentSize` carrying the true field count.
fn parse_vlq_segment_into(mapping: &[u8], cursor: &mut usize, rv: &mut [i64; 5]) -> Result<usize> {
    // The dominant segment shape in real bundler output (~95%) is 4 or 5
    // single-byte VLQ values; decode it branch-light, leaving multi-byte
    // VLQs, other arities, and diagnostics to the general loop below.
    if let Some(seg_len) = try_fast_4_or_5_segment(mapping, *cursor, rv) {
        *cursor += seg_len;
        return Ok(seg_len);
    }

    let mut rv_len = 0usize;
    while let Some(value) = next_vlq(mapping, cursor)? {
        if rv_len < rv.len() {
            rv[rv_len] = value;
        }
        rv_len += 1;
    }
    if rv_len == 0 {
        return Err(Error::VlqNoValues);
    }
    Ok(rv_len)
}

/// Decode one VLQ value starting at `*cursor`.
///
/// Returns `Ok(None)` without consuming anything when positioned at a
/// delimiter (`,` / `;`) or end of input; otherwise consumes the value's bytes.
///
/// Values are limited to 32 bits, as in the spec: the digits, sign bit
/// included, must encode a number below 2^32. Leading zero digits do not
/// count, so a value may have any number of digits.
#[inline(always)]
fn next_vlq(mapping: &[u8], cursor: &mut usize) -> Result<Option<i64>> {
    let Some(&byte) = mapping.get(*cursor) else { return Ok(None) };
    let first = i64::from(B64_DECODE.0[byte as usize]);
    if first < 0 {
        return if first == i64::from(DELIMITER) {
            Ok(None)
        } else {
            Err(Error::VlqInvalidBase64(byte))
        };
    }
    *cursor += 1;
    if first < 32 {
        // No continuation bit: a single-byte value, the dominant case in real
        // mappings (small line/column deltas).
        return Ok(Some(single_digit_value(first as u8)));
    }

    let mut cur = first & 0b11111;
    let mut shift = 5u32;
    loop {
        let Some(&byte) = mapping.get(*cursor) else {
            // Input ended while a continuation was pending.
            return Err(Error::VlqLeftover);
        };
        let enc = i64::from(B64_DECODE.0[byte as usize]);
        if enc < 0 {
            return Err(if enc == i64::from(DELIMITER) {
                // Delimiter while a continuation was pending.
                Error::VlqLeftover
            } else {
                Error::VlqInvalidBase64(byte)
            });
        }
        *cursor += 1;
        let payload = enc & 0b11111;
        // Seven digits hold 35 bits, so any further digit must be zero.
        if shift <= 30 {
            cur |= payload << shift;
            shift += 5;
        } else if payload != 0 {
            return Err(Error::VlqOverflow);
        }
        if enc < 32 {
            break;
        }
    }
    if cur > i64::from(u32::MAX) {
        return Err(Error::VlqOverflow);
    }
    Ok(Some(decode_sign(cur)))
}

/// Interpret a VLQ value as signed
/// ([VLQSignedValue](https://tc39.es/ecma426/#sec-VLQSignedValue)): the low bit is the sign
/// and the remaining bits are the magnitude. `-0` is -2^31, the one value whose magnitude
/// does not fit in 31 bits.
#[inline(always)]
const fn decode_sign(cur: i64) -> i64 {
    if cur == 1 {
        return -(1 << 31);
    }
    let mag = cur >> 1;
    let sign = cur & 1;
    (mag ^ -sign) + sign
}

/// The signed value of a VLQ with a single digit, `0..32`.
#[inline(always)]
fn single_digit_value(digit: u8) -> i64 {
    /// [`decode_sign`] of each single digit, which is cheaper to look up than to compute.
    static VALUES: [i64; 32] = {
        let mut values = [0; 32];
        let mut digit = 0;
        while digit < 32 {
            values[digit] = decode_sign(digit as i64);
            digit += 1;
        }
        values
    };
    VALUES[usize::from(digit & 0b11111)]
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let input =
                format!(r#"{{"version":3,"sources":["a.js","b.js"],"mappings":""{fields}}}"#);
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
            assert!(
                matches!(SourceMap::from_json_string(&input), Err(Error::BadJson(_))),
                "{input}"
            );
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
        // A `,` must be between two segments of a line.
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
            let input =
                format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#);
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
            let input = format!(
                r#"{{"version":3,"names":["n"],"sources":["a.js"],"mappings":"{mappings}"}}"#
            );
            assert!(
                matches!(SourceMap::from_json_string(&input), Err(Error::VlqOverflow)),
                "mappings {mappings:?}"
            );
        }
    }

    #[test]
    fn decode_mapping_vlq_32_bit_values() {
        let decode = |mappings: &str| {
            let input = format!(
                r#"{{"version":3,"names":["n"],"sources":["a.js"],"mappings":"{mappings}"}}"#
            );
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
        let input = r#"{"version":3,"names":[],"sources":["a.js"],"mappings":"KAAA,AACA,LACA,AACA;EAAA,DAAA"}"#;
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
            ("AAAAD", r#"["name"]"#, INVALID_ID),
            ("AAAAB", r#"["name"]"#, INVALID_ID),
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
            assert!(
                matches!(SourceMap::from_json(json), Err(Error::BadSourceReference(3))),
                "{input}"
            );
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
            let input = format!(
                r#"{{"version":3,"names":["n"],"sources":["a.js"],"mappings":"{mappings}"}}"#
            );
            let err = SourceMap::from_json_string(&input).unwrap_err();
            assert!(
                matches!(err, Error::VlqInvalidBase64(b) if b == byte),
                "{mappings:?}: {err:?}"
            );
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
            let input =
                format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#);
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
            let input =
                format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#);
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
    fn parse_vlq_segment_empty_is_no_values() {
        // With the cursor already at the end of the input, no values can be decoded.
        let mut cursor = 0;
        let mut out = [0i64; 5];
        let err = parse_vlq_segment_into(b"", &mut cursor, &mut out).unwrap_err();
        assert!(matches!(err, Error::VlqNoValues));
    }

    #[test]
    fn decode_debug_id_must_be_a_uuid() {
        let decode = |debug_id: &str| {
            let input = format!(
                r#"{{"version":3,"names":[],"sources":[],"mappings":"","debugId":"{debug_id}"}}"#
            );
            SourceMap::from_json_string(&input).unwrap().get_debug_id().map(str::to_owned)
        };
        for valid in
            ["85314830-023f-4cf1-a267-535f4e37bb17", "85314830-023F-4CF1-A267-535F4E37BB17"]
        {
            assert_eq!(decode(valid).as_deref(), Some(valid));
        }
        for invalid in [
            "",
            "dbg",
            "85314830023f4cf1a267535f4e37bb17",
            "{85314830-023f-4cf1-a267-535f4e37bb17}",
            "85314830-023f-4cf1-a267-535f4e37bb1",
            "85314830-023f-4cf1-a267-535f4e37bb17-",
            "8531483-0023f-4cf1-a267-535f4e37bb17",
            "85314830-023f-4cf1-a267-535f4e37bb1g",
        ] {
            assert_eq!(decode(invalid), None, "{invalid:?}");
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
        assert_eq!(
            token_tuples(&SourceMap::from_json_string(&reencoded).unwrap()),
            token_tuples(&sm)
        );
        assert_eq!(
            token_tuples(&crate::OwnedSourceMap::from_json_string(input).unwrap().into_inner()),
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
        let info = sm.decode_scope_info(crate::ScopeDecodeMode::Strict).unwrap().unwrap();
        let scope = crate::OriginalScope {
            start: crate::Position::new(0, 0),
            end: crate::Position::new(0, 10),
            name: Some(1),
            ..crate::OriginalScope::default()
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
        let valid =
            index_map(&[section(0, 0, "AAAA,CAAA"), section(0, 2, ""), section(0, 2, "AAAA")]);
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
}
