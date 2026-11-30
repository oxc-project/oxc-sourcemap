/// Port from https://github.com/getsentry/rust-sourcemap/blob/9.1.0/src/decoder.rs
/// It is a helper for decoding VLQ sourcemap strings to `SourceMap`.
use std::borrow::Cow;

#[cfg(feature = "napi")]
use napi_derive::napi;

use crate::error::{Error, Result};
use crate::mappings::MAX_TOKEN_BYTES;
use crate::token::INVALID_ID;
use crate::{Mappings, PackedSourceMap, SourceMap, Token};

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
    /// An optional field containing the debugId for this sourcemap.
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

impl<'de> serde::Deserialize<'de> for JSONSourceMap {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let json: BorrowedJSONSourceMap<'de> = serde::Deserialize::deserialize(deserializer)?;
        Ok(Self {
            version: json.version,
            file: json.file.map(|s| s.0.into_owned()),
            mappings: json.mappings.into_owned(),
            source_root: json.source_root.map(|s| s.0.into_owned()),
            sources: json
                .sources
                .into_iter()
                .map(|source| source.map(|s| s.0.into_owned()))
                .collect(),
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
    let (mut map, tokens) = decode_with(json, decode_mapping)?;
    map.tokens = tokens.into_boxed_slice();
    Ok(map)
}

/// Like [`decode`], with the mappings written straight into [`Mappings`].
pub fn decode_packed(json: JSONSourceMap) -> Result<PackedSourceMap<'static>> {
    let (map, mappings) = decode_with(json, decode_mapping_packed)?;
    Ok(PackedSourceMap::from_raw(map, mappings))
}

/// Decode every field but the mappings into a [`SourceMap`] without tokens, and the mappings
/// with `decode_mappings`, which is given the `mappings` field and the number of names and
/// sources.
#[inline(always)]
fn decode_with<M, F: FnOnce(&str, usize, usize) -> Result<M>>(
    json: JSONSourceMap,
    decode_mappings: F,
) -> Result<(SourceMap<'static>, M)> {
    if json.version != 3 {
        return Err(Error::BadJson(<serde_json::Error as serde::de::Error>::custom(format!(
            "unsupported source map version: {}",
            json.version
        ))));
    }
    validate_ignore_list(json.ignore_list.as_deref(), json.sources.len())?;

    let mappings = decode_mappings(&json.mappings, json.names.len(), json.sources.len())?;
    let map = SourceMap {
        file: json.file.map(Cow::Owned),
        names: json.names.into_iter().map(Cow::Owned).collect(),
        source_root: json.source_root.map(Cow::Owned),
        sources: json.sources.into_iter().map(|source| source.map(Cow::Owned)).collect(),
        source_contents: json
            .sources_content
            .map(|content| content.into_iter().map(|c| c.map(Cow::Owned)).collect())
            .unwrap_or_default(),
        tokens: Box::default(),
        token_chunks: None,
        ignore_list: json.ignore_list,
        debug_id: json.debug_id.map(Cow::Owned),
        scopes: json.scopes.map(|scopes| scopes.into_iter().map(|s| s.map(Cow::Owned)).collect()),
        ranges: json.ranges.map(|ranges| ranges.into_iter().map(Cow::Owned).collect()),
    };
    Ok((map, mappings))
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
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct BorrowedJSONSourceMap<'a> {
    #[serde(deserialize_with = "deserialize_version")]
    version: u32,
    #[serde(borrow)]
    file: Option<BorrowedString<'a>>,
    #[serde(borrow)]
    mappings: Cow<'a, str>,
    #[serde(borrow)]
    source_root: Option<BorrowedString<'a>>,
    #[serde(borrow)]
    sources: Vec<Option<BorrowedString<'a>>>,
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

pub fn decode_from_string(value: &str) -> Result<SourceMap<'_>> {
    let (mut map, tokens) = decode_from_string_with(value, decode_mapping)?;
    map.tokens = tokens.into_boxed_slice();
    Ok(map)
}

/// Like [`decode_from_string`], with the mappings written straight into [`Mappings`]:
/// the tokens are never held as an array.
pub fn decode_packed_from_string(value: &str) -> Result<PackedSourceMap<'_>> {
    let (map, mappings) = decode_from_string_with(value, decode_mapping_packed)?;
    Ok(PackedSourceMap::from_raw(map, mappings))
}

/// Like [`decode_with`], for a JSON string.
#[inline(always)]
fn decode_from_string_with<M, F: FnOnce(&str, usize, usize) -> Result<M>>(
    value: &str,
    decode_mappings: F,
) -> Result<(SourceMap<'_>, M)> {
    let json: BorrowedJSONSourceMap<'_> = serde_json::from_str(value)?;

    let ignore_list = resolve_ignore_list(json.ignore_list, json.x_google_ignore_list)?;
    validate_ignore_list(ignore_list.as_deref(), json.sources.len())?;

    let mappings = decode_mappings(&json.mappings, json.names.len(), json.sources.len())?;

    let map = SourceMap {
        file: json.file.map(|s| s.0),
        names: json.names.into_iter().map(|s| s.0).collect(),
        source_root: json.source_root.map(|s| s.0),
        sources: json.sources.into_iter().map(|source| source.map(|s| s.0)).collect(),
        source_contents: json
            .sources_content
            .unwrap_or_default()
            .into_iter()
            .map(|item| item.map(|s| s.0))
            .collect(),
        tokens: Box::default(),
        token_chunks: None,
        ignore_list,
        debug_id: json.debug_id.map(|s| s.0),
        scopes: json.scopes.0,
        ranges: json.ranges.0,
    };
    Ok((map, mappings))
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

fn decode_mapping(mapping: &str, names_len: usize, sources_len: usize) -> Result<Vec<Token>> {
    let mapping = mapping.as_bytes();

    let mut tokens: Vec<Token> = Vec::with_capacity(estimate_token_capacity(mapping));

    let mut dst_line = 0u32;
    let mut dst_col = 0u32;
    let mut src_id = 0;
    let mut src_line = 0;
    let mut src_col = 0;
    let mut name_id = 0;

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
    while cursor < mapping.len() {
        match mapping[cursor] {
            b',' => {
                // Empty segment, skip.
                cursor += 1;
            }
            b';' => {
                // New destination line. Destination columns are line-relative.
                dst_line = dst_line.wrapping_add(1);
                dst_col = 0;
                cursor += 1;
            }
            _ => {
                let nums_len = parse_vlq_segment_into(mapping, &mut cursor, &mut nums)?;

                // `nums[0]` is always generated column delta.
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
                        return Err(Error::BadSourceReference(src_id));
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
            }
        }
    }

    Ok(tokens)
}

/// Decode the `mappings` field straight into [`Mappings`].
///
/// Both formats store a token as deltas under the same rules, so each segment's deltas are
/// written as they are. The absolute values are tracked only to validate them.
fn decode_mapping_packed(mapping: &str, names_len: usize, sources_len: usize) -> Result<Mappings> {
    let mapping = mapping.as_bytes();
    if mapping.is_empty() {
        return Ok(Mappings::default());
    }

    let mut mappings = Mappings::with_byte_capacity(estimate_byte_capacity(mapping.len()));

    let mut dst_col = 0u32;
    let mut src_id = 0;
    let mut src_line = 0;
    let mut src_col = 0;
    let mut name_id = 0;
    // The generated position of the last token, and the lines passed since it.
    let mut token_line = 0u32;
    let mut token_col = 0u32;
    let mut pending_lines = 0u32;

    // The segments are read as in `decode_mapping`.
    let mut cursor = 0usize;
    let mut nums = [0i64; 5];
    while cursor < mapping.len() {
        match mapping[cursor] {
            b',' => {
                // Empty segment, skip.
                cursor += 1;
            }
            b';' => {
                // New destination line. Destination columns are line-relative.
                pending_lines = pending_lines.wrapping_add(1);
                dst_col = 0;
                cursor += 1;
            }
            _ => {
                let nums_len = parse_vlq_segment_into(mapping, &mut cursor, &mut nums)?;

                // `nums[0]` is always generated column delta.
                let new_dst_col = i64::from(dst_col) + nums[0];
                dst_col = u32::try_from(new_dst_col).map_err(|_| Error::BadSegmentSize(0))?;

                let mut source = None;
                let mut name = None;

                if nums_len > 1 {
                    if nums_len != 4 && nums_len != 5 {
                        return Err(Error::BadSegmentSize(nums_len as u32));
                    }

                    // Source/name fields are also delta-encoded.
                    let new_src_id = i64::from(src_id) + nums[1];
                    if new_src_id < 0 || new_src_id >= sources_len as i64 {
                        return Err(Error::BadSourceReference(src_id));
                    }
                    src_id = new_src_id as u32;

                    let new_src_line = i64::from(src_line) + nums[2];
                    src_line = u32::try_from(new_src_line).map_err(|_| Error::BadSegmentSize(0))?;

                    let new_src_col = i64::from(src_col) + nums[3];
                    src_col = u32::try_from(new_src_col).map_err(|_| Error::BadSegmentSize(0))?;
                    source = Some((nums[1], nums[2], nums[3]));

                    if nums_len > 4 {
                        name_id = u32::try_from(i64::from(name_id) + nums[4])
                            .map_err(|_| Error::BadNameReference(INVALID_ID))?;
                        if name_id as usize >= names_len {
                            return Err(Error::BadNameReference(name_id));
                        }
                        name = Some(nums[4]);
                    }
                }

                if mappings.spare_bytes() < MAX_TOKEN_BYTES {
                    reserve_for_remaining(&mut mappings, mapping.len() - cursor);
                }
                mappings.write(i64::from(pending_lines), nums[0], source, name);
                token_line = token_line.wrapping_add(pending_lines);
                token_col = dst_col;
                pending_lines = 0;
            }
        }
    }

    mappings.set_end(token_line, token_col, src_id, src_line, src_col, name_id);
    mappings.release_spare();
    Ok(mappings)
}

/// Pick a byte capacity for the [`Mappings`] that `decode_mapping_packed` fills.
///
/// Real maps take a little more than half a byte of [`Mappings`] for each byte of VLQ (0.53 for
/// the perf fixtures), so this rarely needs to grow, and [`Mappings::write`] always finds room
/// for a token at the start. The room left over stays under the eighth of the length that
/// `decode_mapping_packed` would copy the bytes to release.
fn estimate_byte_capacity(vlq_len: usize) -> usize {
    vlq_len / 16 * 9 + MAX_TOKEN_BYTES
}

/// Make room for the tokens of the `remaining` bytes of VLQ, when the estimate was short.
///
/// [`Mappings::write`] would double the buffer to make room for one token.
#[cold]
#[inline(never)]
fn reserve_for_remaining(mappings: &mut Mappings, remaining: usize) {
    mappings.reserve_exact_bytes(estimate_byte_capacity(remaining));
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
    // A table entry with any of the top three bits set (`& 0xE0`) is either a
    // delimiter (`-1` → `0xFF`) or has the VLQ continuation bit (32..=63)
    if (v[0] | v[1] | v[2] | v[3]) & 0xE0 != 0 {
        return None;
    }

    for i in 0..4 {
        nums[i] = decode_sign(i64::from(v[i]));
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
    nums[4] = decode_sign(i64::from(v4));
    Some(5)
}

/// Whether a [`B64_DECODE`] entry marks a segment (`,`) or line (`;`)
/// delimiter.
#[inline(always)]
fn is_delimiter(entry: u8) -> bool {
    // delimiters are the table's only negative entries
    entry & 0x80 != 0
}

// Align B64 lookup table on 64-byte boundary for better cache performance
#[repr(align(64))]
struct Aligned64([i8; 256]);

/// VLQ decode table. Entry semantics:
/// * `-1` — segment (`,`) or line (`;`) delimiter, terminates a value scan.
/// * `0..=63` — base64 payload; bit 5 (value >= 32) is the VLQ continuation flag.
///
/// Bytes outside the base64 alphabet decode as `63`, i.e. exactly like `'/'`
/// (payload 31 with the continuation bit set). This preserves the historical
/// lenient behavior: invalid characters are consumed as continuation bytes and
/// surface as `VlqLeftover`/`VlqOverflow` or garbage values, never a panic.
static B64_DECODE: Aligned64 = build_b64_decode();

const fn build_b64_decode() -> Aligned64 {
    let mut table = [63i8; 256];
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
    table[b',' as usize] = -1;
    table[b';' as usize] = -1;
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
///
/// Always inlined: it runs once per segment, and with two callers (`decode_mapping` and
/// `decode_mapping_packed`) the compiler stops inlining it on its own, which costs a few percent.
#[inline(always)]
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
#[inline(always)]
fn next_vlq(mapping: &[u8], cursor: &mut usize) -> Result<Option<i64>> {
    let Some(&byte) = mapping.get(*cursor) else { return Ok(None) };
    let first = i64::from(B64_DECODE.0[byte as usize]);
    if first < 0 {
        return Ok(None);
    }
    *cursor += 1;
    if first < 32 {
        // No continuation bit: a single-byte value, the dominant case in real
        // mappings (small line/column deltas).
        return Ok(Some(decode_sign(first)));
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
            // Delimiter while a continuation was pending.
            return Err(Error::VlqLeftover);
        }
        *cursor += 1;
        let payload = enc & 0b11111;
        // Check the payload as well as the shift count before it can overflow i64.
        if shift > 62 || payload > i64::MAX >> shift {
            return Err(Error::VlqOverflow);
        }
        cur |= payload << shift;
        shift += 5;
        if enc < 32 {
            return Ok(Some(decode_sign(cur)));
        }
    }
}

/// VLQ stores the sign in the low bit; remaining bits are the magnitude.
/// Branchless sign-magnitude decode: `-0` collapses to `0`.
#[inline(always)]
fn decode_sign(cur: i64) -> i64 {
    let mag = cur >> 1;
    let sign = cur & 1;
    (mag ^ -sign) + sign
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
            "debugId": "d",
            "ignoreList": [0],
            "x_google_ignoreList": false
        }))
        .unwrap();
        let sm = SourceMap::from_json(json).unwrap();
        assert_eq!(sm.get_file(), Some("f.js"));
        assert_eq!(sm.get_source_root(), Some("r"));
        assert_eq!(sm.get_debug_id(), Some("d"));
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
            ("ggggggI", 0),
            ("AAggggggIA", 0),
            ("AAAggggggI", 0),
            ("+/////H,C", 0),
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
    fn decode_mapping_vlq_leftover() {
        let input = r#"{"version":3,"names":[],"sources":[],"sourcesContent":[],"mappings":"g"}"#;
        let err = SourceMap::from_json_string(input).unwrap_err();
        assert!(matches!(err, Error::VlqLeftover));
    }

    #[test]
    fn decode_mapping_vlq_overflow() {
        // Reject overflowing shifts and payloads that reach or exceed the i64 sign bit.
        for mappings in ["gggggggggggggg", "ggggggggggggI", "ggggggggggggQ"] {
            let input =
                format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#);
            assert!(
                matches!(SourceMap::from_json_string(&input), Err(Error::VlqOverflow)),
                "mappings {mappings:?}"
            );
        }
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
            ("AAAAggggggI", r#"["name"]"#, INVALID_ID),
            ("AAAAhgggggI", r#"["name"]"#, INVALID_ID),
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
    fn decode_invalid_char_behaves_like_slash() {
        // Bytes outside the base64 alphabet decode as payload 31 with the
        // continuation bit set — exactly like '/'. A map using '!' must
        // therefore produce the same tokens as the same map using '/'.
        let make = |mappings: &str| {
            format!(r#"{{"version":3,"names":[],"sources":[],"mappings":"{mappings}"}}"#)
        };
        let bang_json = make("gD,!C");
        let slash_json = make("gD,/C");
        let bang = SourceMap::from_json_string(&bang_json).unwrap();
        let slash = SourceMap::from_json_string(&slash_json).unwrap();
        let tokens: Vec<Token> = bang.get_tokens().collect();
        assert_eq!(tokens, slash.get_tokens().collect::<Vec<Token>>());
        assert_eq!(tokens[0].get_dst_col(), 48);
        assert_eq!(tokens[1].get_dst_col(), 1);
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
        // Directly exercise the defensive `VlqNoValues` branch: with the cursor
        // already at the end of the input, no values can be decoded. This state
        // is unreachable through `decode_mapping` (which only calls the parser
        // on a non-delimiter byte), so it is covered here.
        let mut cursor = 0;
        let mut out = [0i64; 5];
        let err = parse_vlq_segment_into(b"", &mut cursor, &mut out).unwrap_err();
        assert!(matches!(err, Error::VlqNoValues));
    }
}
