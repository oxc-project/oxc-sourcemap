use std::borrow::Cow;

use crate::{
    LookupCursor, ScopeDecodeMode, ScopeInfo, SourceViewToken,
    decode::{JSONSourceMap, decode, decode_from_string},
    encode::{encode, encode_to_string},
    error::{Error, Result},
    scopes::{Offsets, decode_scope_info, encode_scope_info},
    token::{Token, TokenChunk},
};

/// A parsed source map.
///
/// String fields borrow their input for `'a` when possible. Maps parsed via
/// [`SourceMap::from_json_string`] borrow unescaped strings from the JSON buffer
/// and own strings that require unescaping. Maps created by
/// [`SourceMapBuilder`](crate::SourceMapBuilder) also borrow the builder's inputs.
/// Use [`into_owned`](Self::into_owned) to detach a map from those inputs.
#[derive(Debug, Clone, Default)]
pub struct SourceMap<'a> {
    pub(crate) file: Option<Cow<'a, str>>,
    pub(crate) names: Vec<Cow<'a, str>>,
    pub(crate) source_root: Option<Cow<'a, str>>,
    pub(crate) sources: Vec<Option<Cow<'a, str>>>,
    pub(crate) source_contents: Vec<Option<Cow<'a, str>>>,
    pub(crate) tokens: Box<[Token]>,
    pub(crate) token_chunks: Option<Vec<TokenChunk>>,
    /// Identifies third-party sources (such as framework code or bundler-generated code), allowing developers to avoid code that they don't want to see or step through, without having to configure this beforehand.
    /// The `ignoreList` field refers to the `sources` array, and lists the indices of all the known third-party sources in that source map.
    /// When parsing the source map, developer tools can use this to determine sections of the code that the browser loads and runs that could be automatically ignore-listed.
    pub(crate) ignore_list: Option<Vec<u32>>,
    pub(crate) debug_id: Option<Cow<'a, str>>,
    /// The encoded `scopes` field: one entry per source, `None` for sources without scope
    /// information. Kept encoded so parsing and serializing stay cheap; see
    /// [`decode_scope_info`](Self::decode_scope_info).
    pub(crate) scopes: Option<Vec<Option<Cow<'a, str>>>>,
    /// The encoded `ranges` field: a list of independently decodable segments. A boxed slice rather
    /// than a `Vec` keeps `SourceMap` at 256 bytes, which copies measurably faster than any more.
    pub(crate) ranges: Option<Box<[Cow<'a, str>]>>,
    /// Whether any token is a [range mapping](Token::is_range). Kept up to date wherever tokens
    /// are set, so that maps without range mappings, by far the most common, skip all range
    /// mapping work, including reading the flag of each token while encoding.
    pub(crate) has_range_mappings: bool,
}

impl<'a> SourceMap<'a> {
    pub fn new(
        file: Option<Cow<'a, str>>,
        names: Vec<Cow<'a, str>>,
        source_root: Option<Cow<'a, str>>,
        sources: Vec<Option<Cow<'a, str>>>,
        source_contents: Vec<Option<Cow<'a, str>>>,
        tokens: Box<[Token]>,
        token_chunks: Option<Vec<TokenChunk>>,
    ) -> Self {
        let has_range_mappings = tokens.iter().any(Token::is_range);
        Self::with_range_flag(
            file,
            names,
            source_root,
            sources,
            source_contents,
            tokens,
            token_chunks,
            has_range_mappings,
        )
    }

    /// Like [`new`](Self::new), for callers that know whether any token is a range mapping.
    #[expect(clippy::too_many_arguments)]
    pub(crate) fn with_range_flag(
        file: Option<Cow<'a, str>>,
        names: Vec<Cow<'a, str>>,
        source_root: Option<Cow<'a, str>>,
        sources: Vec<Option<Cow<'a, str>>>,
        source_contents: Vec<Option<Cow<'a, str>>>,
        tokens: Box<[Token]>,
        token_chunks: Option<Vec<TokenChunk>>,
        has_range_mappings: bool,
    ) -> Self {
        debug_assert_eq!(has_range_mappings, tokens.iter().any(Token::is_range));
        Self {
            file,
            names,
            source_root,
            sources,
            source_contents,
            tokens,
            token_chunks,
            ignore_list: None,
            debug_id: None,
            scopes: None,
            ranges: None,
            has_range_mappings,
        }
    }

    /// Decode a deserialized source map.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported version, malformed mappings, or invalid
    /// source or name references.
    pub fn from_json(value: JSONSourceMap) -> Result<SourceMap<'static>> {
        decode(value)
    }

    /// Parse and decode a source map JSON string.
    ///
    /// The returned `SourceMap` borrows string data from `value` for any
    /// fields that have no JSON escape sequences; everything else is owned.
    ///
    /// An [index map](https://tc39.es/ecma426/#sec-index-source-map), with `sections` instead of
    /// `mappings`, is flattened into a regular source map: the sections' sources, names,
    /// `ignoreList`s and scopes are concatenated, each section's `sourceRoot` is applied to its
    /// sources, and its mappings are moved to its offset. The sections' ranges are dropped.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid JSON, an unsupported version, malformed mappings,
    /// invalid source or name references, or sections that are unsorted or overlap.
    pub fn from_json_string(value: &'a str) -> Result<SourceMap<'a>> {
        decode_from_string(value)
    }

    /// Convert `SourceMap` to vlq sourcemap.
    pub fn to_json(&self) -> JSONSourceMap {
        encode(self)
    }

    /// Convert `SourceMap` to vlq sourcemap string.
    pub fn to_json_string(&self) -> String {
        encode_to_string(self)
    }

    /// Convert `SourceMap` to vlq sourcemap data url.
    pub fn to_data_url(&self) -> String {
        let base_64_str = base64_simd::STANDARD.encode_to_string(self.to_json_string().as_bytes());
        format!("data:application/json;charset=utf-8;base64,{base_64_str}")
    }

    /// Detach this `SourceMap` from its input buffer by allocating owned
    /// copies of any borrowed strings. Use this when the resulting map
    /// needs to outlive the JSON input it was parsed from, or when the
    /// borrow lifetime from a concat builder is shorter than where you
    /// want to use the result.
    ///
    /// `Cow::Owned` entries are moved without copying; `Cow::Borrowed`
    /// entries allocate.
    pub fn into_owned(self) -> SourceMap<'static> {
        SourceMap {
            file: self.file.map(|c| Cow::Owned(c.into_owned())),
            names: self.names.into_iter().map(|c| Cow::Owned(c.into_owned())).collect(),
            source_root: self.source_root.map(|c| Cow::Owned(c.into_owned())),
            sources: self
                .sources
                .into_iter()
                .map(|opt| opt.map(|c| Cow::Owned(c.into_owned())))
                .collect(),
            source_contents: self
                .source_contents
                .into_iter()
                .map(|opt| opt.map(|c| Cow::Owned(c.into_owned())))
                .collect(),
            tokens: self.tokens,
            token_chunks: self.token_chunks,
            ignore_list: self.ignore_list,
            debug_id: self.debug_id.map(|c| Cow::Owned(c.into_owned())),
            scopes: self.scopes.map(|scopes| {
                scopes.into_iter().map(|opt| opt.map(|c| Cow::Owned(c.into_owned()))).collect()
            }),
            ranges: self
                .ranges
                .map(|ranges| ranges.into_iter().map(|c| Cow::Owned(c.into_owned())).collect()),
            has_range_mappings: self.has_range_mappings,
        }
    }

    /// Decompose this `SourceMap` into its parts, preserving borrowed string data.
    ///
    /// Useful for downstream code that wants to consume the map (e.g.
    /// transform tokens, swap in a different `file` field) without
    /// re-cloning every name/source string via accessors. Pair with
    /// [`SourceMap::from_parts`] (or `From`) to reassemble.
    pub fn into_parts(self) -> SourceMapParts<'a> {
        SourceMapParts {
            file: self.file,
            names: self.names,
            source_root: self.source_root,
            sources: self.sources,
            source_contents: self.source_contents,
            tokens: self.tokens,
            token_chunks: self.token_chunks,
            ignore_list: self.ignore_list,
            debug_id: self.debug_id,
            scopes: self.scopes,
            ranges: self.ranges.map(Vec::from),
        }
    }

    /// Reassemble a `SourceMap` from its parts. See [`SourceMap::into_parts`].
    pub fn from_parts(parts: SourceMapParts<'a>) -> Self {
        Self {
            has_range_mappings: parts.tokens.iter().any(Token::is_range),
            file: parts.file,
            names: parts.names,
            source_root: parts.source_root,
            sources: parts.sources,
            source_contents: parts.source_contents,
            tokens: parts.tokens,
            token_chunks: parts.token_chunks,
            ignore_list: parts.ignore_list,
            debug_id: parts.debug_id,
            scopes: parts.scopes,
            ranges: parts.ranges.map(Vec::into_boxed_slice),
        }
    }

    pub fn get_file(&self) -> Option<&str> {
        self.file.as_deref()
    }

    pub fn set_file(&mut self, file: &str) {
        self.file = Some(Cow::Owned(file.to_owned()));
    }

    pub fn get_source_root(&self) -> Option<&str> {
        self.source_root.as_deref()
    }

    pub fn get_ignore_list(&self) -> Option<&[u32]> {
        self.ignore_list.as_deref()
    }

    /// Set `ignoreList`.
    pub fn set_ignore_list(&mut self, ignore_list: Vec<u32>) {
        self.ignore_list = Some(ignore_list);
    }

    /// Set `debugId`. Per the Debug ID proposal it should be a UUID, such as
    /// `85314830-023f-4cf1-a267-535f4e37bb17`.
    pub fn set_debug_id(&mut self, debug_id: &str) {
        self.debug_id = Some(Cow::Owned(debug_id.to_owned()));
    }

    pub fn get_debug_id(&self) -> Option<&str> {
        self.debug_id.as_deref()
    }

    /// Decode the `scopes` and `ranges` fields
    /// ([ECMA-426 Scopes proposal](https://github.com/tc39/ecma426/blob/main/proposals/scopes.md)).
    ///
    /// Returns `Ok(None)` when the map has neither field. Parsing a source map does not validate
    /// these fields, so a malformed value only surfaces here. See [`ScopeDecodeMode`] for how
    /// malformed input is handled.
    ///
    /// # Errors
    ///
    /// Only in [`ScopeDecodeMode::Strict`]: returns an error for malformed or inconsistent scope
    /// information.
    pub fn decode_scope_info(&self, mode: ScopeDecodeMode) -> Result<Option<ScopeInfo>> {
        decode_scope_info(
            self.scopes.as_deref(),
            self.ranges.as_deref(),
            self.names.len(),
            self.sources.len(),
            mode,
        )
    }

    /// Encode `info` into the `scopes` and `ranges` fields, replacing any existing ones.
    ///
    /// Name indices in `info` refer to this map's `names`; add any missing names first.
    ///
    /// # Errors
    ///
    /// Returns an error, leaving the map unchanged, when `info.scopes` does not have one entry
    /// per source, an index refers to a missing name, source or scope, scopes or ranges are not
    /// sorted and properly nested, bindings do not match the variables of the range's
    /// definition, or an inlined range (one with a call site) is inconsistent.
    pub fn set_scope_info(&mut self, info: &ScopeInfo) -> Result<()> {
        if info.scopes.len() != self.sources.len() {
            return Err(Error::InvalidScopes("\"scopes\" must have one entry per source"));
        }
        let encoded = encode_scope_info(info, Some(self.names.len()), Offsets::default())?;
        self.scopes =
            Some(encoded.scopes.into_iter().map(|scopes| scopes.map(Cow::Owned)).collect());
        self.ranges = encoded.ranges.map(|ranges| Box::from([Cow::Owned(ranges)]));
        Ok(())
    }

    /// Remove the `scopes` and `ranges` fields.
    pub fn clear_scope_info(&mut self) {
        self.scopes = None;
        self.ranges = None;
    }

    /// The encoded `scopes` field, one entry per source with `None` for sources without scopes.
    pub fn get_encoded_scopes(&self) -> Option<impl ExactSizeIterator<Item = Option<&str>>> {
        self.scopes.as_ref().map(|scopes| scopes.iter().map(Option::as_deref))
    }

    /// The encoded `ranges` field, one entry per segment.
    pub fn get_encoded_ranges(&self) -> Option<impl ExactSizeIterator<Item = &str>> {
        self.ranges.as_ref().map(|ranges| ranges.iter().map(AsRef::as_ref))
    }

    pub fn get_names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.names.iter().map(AsRef::as_ref)
    }

    /// Adjust `sources`. Use `None` for unknown source names.
    ///
    /// Scope information refers to sources by index, so it is removed when the number of sources
    /// changes.
    pub fn set_sources<S: AsRef<str>, I: IntoIterator<Item = Option<S>>>(&mut self, sources: I) {
        let sources_len = self.sources.len();
        self.sources = sources
            .into_iter()
            .map(|source| source.map(|s| Cow::Owned(s.as_ref().to_owned())))
            .collect();
        if self.sources.len() != sources_len {
            self.clear_scope_info();
        }
    }

    /// Iterate over source names, preserving `None` entries for unknown names.
    pub fn get_sources(&self) -> impl ExactSizeIterator<Item = Option<&str>> {
        self.sources.iter().map(Option::as_deref)
    }

    /// Adjust `source_content`.
    pub fn set_source_contents(&mut self, source_contents: Vec<Option<&str>>) {
        self.source_contents =
            source_contents.into_iter().map(|v| v.map(|s| Cow::Owned(s.to_owned()))).collect();
    }

    pub fn get_source_contents(&self) -> impl ExactSizeIterator<Item = Option<&str>> {
        self.source_contents.iter().map(Option::as_deref)
    }

    pub fn get_token(&self, index: u32) -> Option<Token> {
        self.tokens.get(index as usize).copied()
    }

    pub fn get_source_view_token(&self, index: u32) -> Option<SourceViewToken<'_, 'a>> {
        self.get_token(index).map(|token| SourceViewToken::new(token, self))
    }

    /// Get raw tokens.
    pub fn get_tokens(&self) -> impl ExactSizeIterator<Item = Token> {
        self.tokens.iter().copied()
    }

    /// Get source view tokens. See [`SourceViewToken`] for more information.
    pub fn get_source_view_tokens(&self) -> impl ExactSizeIterator<Item = SourceViewToken<'_, 'a>> {
        self.tokens.iter().map(|&token| SourceViewToken::new(token, self))
    }

    pub fn get_name(&self, id: u32) -> Option<&str> {
        self.names.get(id as usize).map(AsRef::as_ref)
    }

    /// Get a source name, or `None` if the name is unknown or the id is out of range.
    pub fn get_source(&self, id: u32) -> Option<&str> {
        self.sources.get(id as usize).and_then(Option::as_deref)
    }

    pub fn get_source_content(&self, id: u32) -> Option<&str> {
        self.source_contents.get(id as usize).and_then(Option::as_deref)
    }

    pub fn get_source_and_content(&self, id: u32) -> Option<(&str, &str)> {
        Some((self.get_source(id)?, self.get_source_content(id)?))
    }

    /// Generate a lookup table, it will be used at `lookup_token` or `lookup_source_view_token`.
    pub fn generate_lookup_table(&self) -> Vec<LineLookupTable<'_>> {
        // The dst line/dst col always has increasing order.
        let Some(last_token) = self.tokens.last() else { return vec![] };
        let mut table = vec![&self.tokens[..0]; last_token.dst_line as usize + 1];
        let mut start = 0;
        let mut line = 0;
        // The range proves idx is in bounds for the slice below, saving a check per line.
        for idx in 0..self.tokens.len() {
            let next_line = self.tokens[idx].dst_line;
            if next_line != line {
                table[line as usize] = &self.tokens[start..idx];
                start = idx;
                line = next_line;
            }
        }
        table[line as usize] = &self.tokens[start..];
        table
    }

    /// Create a [`LookupCursor`] for many lookups in this map.
    ///
    /// The cursor builds its own lookup table and starts each search from its previous result
    /// when that cannot change the answer, so mostly-forward runs of lookups (such as tracing
    /// every token of another map through this one) are cheaper than calling
    /// [`lookup_token`](Self::lookup_token) or [`lookup_token_approx`](Self::lookup_token_approx)
    /// for each position. Results are identical to those methods when each line's tokens are
    /// sorted by generated column, which both assume.
    pub fn lookup_cursor(&self) -> LookupCursor<'_> {
        LookupCursor::new(self)
    }

    /// Lookup a token by line and column, it will used at remapping.
    #[inline]
    pub fn lookup_token(
        &self,
        lookup_table: &[LineLookupTable],
        line: u32,
        col: u32,
    ) -> Option<Token> {
        // Every token in `lookup_table[line]` has `dst_line == line` (see `generate_lookup_table`),
        // so the line component of the key is constant across the slice. Binary searching on
        // `dst_col` alone avoids building and lexicographically comparing a `(dst_line, dst_col)`
        // tuple on every probe — measurably faster on this remapping hot path.
        greatest_lower_bound(lookup_table.get(line as usize)?, &col, |token| token.dst_col).copied()
    }

    /// Lookup a token by line and column, it will used at remapping. See `SourceViewToken`.
    pub fn lookup_source_view_token(
        &self,
        lookup_table: &[LineLookupTable],
        line: u32,
        col: u32,
    ) -> Option<SourceViewToken<'_, 'a>> {
        self.lookup_token(lookup_table, line, col).map(|token| SourceViewToken::new(token, self))
    }

    /// Like [`lookup_token`](Self::lookup_token), but clamps to the line's first token when `col`
    /// falls *before* it, instead of returning `None`.
    ///
    /// `lookup_token` returns the greatest token with destination `<= (line, col)`, so a query
    /// before a line's first token yields `None`. That is correct for a plain position lookup, but
    /// it drops mappings when *composing* sourcemaps — e.g. remapping a token whose column lands
    /// before the previous map's first token on that line (a line indented past column 0). Clamping
    /// to the nearest token keeps the mapping, matching Rollup's `collapseSourcemaps` `traceSegment`.
    /// An empty line (or a line past the end of the table) still returns `None`.
    pub fn lookup_token_approx(
        &self,
        lookup_table: &[LineLookupTable],
        line: u32,
        col: u32,
    ) -> Option<Token> {
        let line_tokens = lookup_table.get(line as usize)?;
        // Search by `dst_col` alone for the same reason as `lookup_token`.
        greatest_lower_bound(line_tokens, &col, |token| token.dst_col)
            .or_else(|| line_tokens.first())
            .copied()
    }

    /// The [`SourceViewToken`] counterpart of [`lookup_token_approx`](Self::lookup_token_approx).
    pub fn lookup_source_view_token_approx(
        &self,
        lookup_table: &[LineLookupTable],
        line: u32,
        col: u32,
    ) -> Option<SourceViewToken<'_, 'a>> {
        self.lookup_token_approx(lookup_table, line, col)
            .map(|token| SourceViewToken::new(token, self))
    }
}

/// Destructured parts of a [`SourceMap`].
///
/// Returned by [`SourceMap::into_parts`] to move the map's storage without copying
/// strings. Borrowed strings retain their original lifetime `'a`; call
/// [`SourceMap::into_owned`] before decomposing to obtain parts with owned strings.
#[derive(Debug, Clone, Default)]
pub struct SourceMapParts<'a> {
    pub file: Option<Cow<'a, str>>,
    pub names: Vec<Cow<'a, str>>,
    pub source_root: Option<Cow<'a, str>>,
    /// Original source names, with `None` for unknown names.
    pub sources: Vec<Option<Cow<'a, str>>>,
    pub source_contents: Vec<Option<Cow<'a, str>>>,
    pub tokens: Box<[Token]>,
    pub token_chunks: Option<Vec<TokenChunk>>,
    pub ignore_list: Option<Vec<u32>>,
    pub debug_id: Option<Cow<'a, str>>,
    /// The encoded `scopes` field: one entry per source, `None` for sources without scopes.
    pub scopes: Option<Vec<Option<Cow<'a, str>>>>,
    /// The encoded `ranges` field: one entry per segment.
    pub ranges: Option<Vec<Cow<'a, str>>>,
}

impl<'a> From<SourceMapParts<'a>> for SourceMap<'a> {
    fn from(parts: SourceMapParts<'a>) -> Self {
        SourceMap::from_parts(parts)
    }
}

type LineLookupTable<'a> = &'a [Token];

fn greatest_lower_bound<'a, T, K: Ord, F: Fn(&'a T) -> K>(
    slice: &'a [T],
    key: &K,
    map: F,
) -> Option<&'a T> {
    let mut idx = match slice.binary_search_by_key(key, &map) {
        Ok(index) => index,
        Err(index) => {
            // If there is no match, then we know for certain that the index is where we should
            // insert a new token, and that the token directly before is the greatest lower bound.
            return slice.get(index.checked_sub(1)?);
        }
    };

    // If we get an exact match, then we need to continue looking at previous tokens to see if
    // they also match. We use a linear search because the number of exact matches is generally
    // very small, and almost certainly smaller than the number of tokens before the index.
    while idx > 0 && map(&slice[idx - 1]) == *key {
        idx -= 1;
    }
    slice.get(idx)
}
