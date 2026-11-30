use std::borrow::Cow;

use crate::{
    ScopeDecodeMode, SourceMap, SourceMapParts, Token,
    scopes::{Offsets, decode_scope_info, encode_scope_info},
    token::TokenChunk,
};

/// The `ConcatSourceMapBuilder` is a helper to concat sourcemaps.
///
/// Names/sources/sourcesContent are accumulated as [`Cow<'a, str>`], so the builder serves two
/// input shapes without ever copying string bytes during the join:
///
/// * [`add_sourcemap`](Self::add_sourcemap) / [`from_sourcemaps`](Self::from_sourcemaps) **borrow**
///   from input maps that outlive the builder (`Cow::Borrowed`).
/// * [`add_sourcemap_owned`](Self::add_sourcemap_owned) /
///   [`from_owned_sourcemaps`](Self::from_owned_sourcemaps) **consume** owned input maps and
///   **move** their strings in (`Cow::Owned`) — no copy, ideal when the inputs are discarded
///   afterwards (e.g. a bundler joining freshly-rendered modules).
///
/// The ownership decision is deferred to the end:
/// * [`into_sourcemap`](Self::into_sourcemap) moves the accumulated entries straight into a
///   [`SourceMap<'a>`] — zero copy either way.
/// * [`into_owned_sourcemap`](Self::into_owned_sourcemap) detaches to `'static`: entries moved in
///   via `add_sourcemap_owned` are kept as-is, only borrowed ones are copied.
///
/// Scope information (`scopes` and `ranges`) of the input maps is dropped unless enabled with
/// [`with_scopes`](Self::with_scopes).
#[derive(Debug, Default)]
pub struct ConcatSourceMapBuilder<'a> {
    pub(crate) strings: ConcatStrings<'a>,
    pub(crate) tokens: Vec<Token>,
    /// Token ranges and their initial VLQ state for encoding each concatenated map.
    pub(crate) token_chunks: Vec<TokenChunk>,
    pub(crate) token_chunk_prev_source: (u32, u32, u32),
    pub(crate) token_chunk_prev_name_id: u32,
}

/// What a concat builder joins besides the mappings: names, sources, contents and scope
/// information. Shared by [`ConcatSourceMapBuilder`] and
/// [`PackedConcatSourceMapBuilder`](crate::PackedConcatSourceMapBuilder), which differ only in
/// how they join the mappings.
#[derive(Debug, Default)]
pub(crate) struct ConcatStrings<'a> {
    names: Vec<Cow<'a, str>>,
    sources: Vec<Option<Cow<'a, str>>>,
    source_contents: Vec<Option<Cow<'a, str>>>,
    /// Whether the result includes the input maps' scope information.
    pub(crate) scopes_enabled: bool,
    /// Scope information of the input maps that have any, joined by `into_sourcemap` when
    /// enabled. Kept encoded so that nothing is decoded when disabled.
    scope_inputs: Vec<ScopeInput<'a>>,
}

impl<'a> ConcatStrings<'a> {
    pub(crate) fn with_capacity(names_len: usize, sources_len: usize) -> Self {
        Self {
            names: Vec::with_capacity(names_len),
            sources: Vec::with_capacity(sources_len),
            source_contents: Vec::with_capacity(sources_len),
            scopes_enabled: false,
            scope_inputs: Vec::new(),
        }
    }

    /// Add the strings of `sourcemap`, borrowed, for generated code that starts at line
    /// `line_offset`. Returns the offsets for the ids of its tokens.
    ///
    /// Inlined into `add_sourcemap`: as a call, `concat/from_sourcemaps` took 50% longer.
    #[inline(always)]
    pub(crate) fn add_borrowed(
        &mut self,
        sourcemap: &'a SourceMap<'_>,
        line_offset: u32,
    ) -> Offsets {
        let offsets = self.offsets(line_offset);
        // Borrow strings directly from the input map — no allocations. The output `SourceMap`'s
        // lifetime is tied to `'a`, so the borrow checker enforces that input maps outlive it.
        self.sources.extend(sourcemap.get_sources().map(|source| source.map(Cow::Borrowed)));
        self.source_contents
            .extend(sourcemap.get_source_contents().map(|content| content.map(Cow::Borrowed)));
        self.pad_source_contents();
        self.names.extend(sourcemap.get_names().map(Cow::Borrowed));

        if let Some(input) = ScopeInput::borrowed(sourcemap, offsets) {
            self.scope_inputs.push(input);
        }
        offsets
    }

    /// Like [`add_borrowed`](Self::add_borrowed), moving the strings of `parts` in. The tokens
    /// of `parts` are ignored.
    #[inline(always)]
    pub(crate) fn add_owned(&mut self, parts: SourceMapParts<'a>, line_offset: u32) -> Offsets {
        let offsets = self.offsets(line_offset);
        let (names_len, sources_len) = (parts.names.len(), parts.sources.len());

        // Move the owned entries in — no string bytes are copied.
        self.sources.extend(parts.sources);
        self.source_contents.extend(parts.source_contents);
        self.pad_source_contents();
        self.names.extend(parts.names);

        if let Some(input) =
            ScopeInput::new(parts.scopes, parts.ranges, names_len, sources_len, offsets)
        {
            self.scope_inputs.push(input);
        }
        offsets
    }

    /// The offsets for the ids of the next map, whose generated code starts at `line_offset`.
    fn offsets(&self, line_offset: u32) -> Offsets {
        Offsets {
            line: line_offset,
            source: self.sources.len() as u32,
            name: self.names.len() as u32,
        }
    }

    /// Pad `source_contents` with `None` so it stays index-aligned with `sources`. An input map's
    /// `sourcesContent` may be absent or shorter than its `sources` (it is not normalized on
    /// decode), and contents are indexed by source id — without this, a later map's content would
    /// shift onto an earlier map's source. A no-op when the map's contents already cover its
    /// sources (the common case), so it costs nothing there.
    fn pad_source_contents(&mut self) {
        self.source_contents.resize(self.sources.len(), None);
    }

    /// Finish, moving the accumulated names/sources/contents straight into a [`SourceMap<'a>`]
    /// with `tokens` (zero copy — the `Cow` vectors are moved, not rebuilt).
    pub(crate) fn into_sourcemap(
        self,
        tokens: Box<[Token]>,
        token_chunks: Option<Vec<TokenChunk>>,
    ) -> SourceMap<'a> {
        let (scopes, ranges) = if self.scopes_enabled {
            join_scope_inputs(self.scope_inputs, self.sources.len())
        } else {
            (None, None)
        };
        let mut sourcemap = SourceMap::new(
            None,
            self.names,
            None,
            self.sources,
            self.source_contents,
            tokens,
            token_chunks,
        );
        sourcemap.scopes = scopes;
        sourcemap.ranges = ranges;
        sourcemap
    }
}

/// One input map's encoded scope information, with the offsets it was added at.
#[derive(Debug)]
struct ScopeInput<'a> {
    scopes: Option<Vec<Option<Cow<'a, str>>>>,
    ranges: Option<Vec<Cow<'a, str>>>,
    names_len: usize,
    sources_len: usize,
    offsets: Offsets,
}

impl<'a> ScopeInput<'a> {
    /// The scope information of a map with `names_len` names and `sources_len` sources, added at
    /// `offsets`, or `None` when it has none.
    fn new(
        scopes: Option<Vec<Option<Cow<'a, str>>>>,
        ranges: Option<Vec<Cow<'a, str>>>,
        names_len: usize,
        sources_len: usize,
        offsets: Offsets,
    ) -> Option<Self> {
        (scopes.is_some() || ranges.is_some()).then_some(Self {
            scopes,
            ranges,
            names_len,
            sources_len,
            offsets,
        })
    }

    /// Like [`new`](Self::new), borrowing the scope information of `sourcemap`.
    fn borrowed(sourcemap: &'a SourceMap<'_>, offsets: Offsets) -> Option<Self> {
        Self::new(
            sourcemap.scopes.as_ref().map(|scopes| {
                scopes.iter().map(|scope| scope.as_deref().map(Cow::Borrowed)).collect()
            }),
            sourcemap
                .ranges
                .as_ref()
                .map(|ranges| ranges.iter().map(|segment| Cow::Borrowed(&**segment)).collect()),
            sourcemap.names.len(),
            sourcemap.sources.len(),
            offsets,
        )
    }

    /// The input's `scopes` entries and `ranges` segments, shifted by its offsets so they refer to
    /// the combined generated code, `sources` and `names`.
    ///
    /// Every input is decoded, shifted and re-encoded into a single `ranges` segment, the first one
    /// included, so all inputs get the same validation and the result does not depend on their
    /// order. Scope information that does not decode strictly, or cannot be encoded again, could
    /// not be shifted reliably: an input whose ranges fail keeps only its original scopes, and an
    /// input whose scopes fail yields `None`. Items that decoding does not keep, such as vendor
    /// extensions, are dropped.
    #[expect(clippy::type_complexity)]
    fn shift(self) -> Option<(Vec<Option<Cow<'a, str>>>, Vec<Cow<'a, str>>)> {
        let Self { scopes, ranges, names_len, sources_len, offsets } = self;
        let shift = |ranges: Option<&[Cow<'_, str>]>| {
            let info = decode_scope_info(
                scopes.as_deref(),
                ranges,
                names_len,
                sources_len,
                ScopeDecodeMode::Strict,
            )
            .ok()??;
            encode_scope_info(&info, None, offsets).ok()
        };
        // Ranges refer to the scopes, but not the other way around, so the scopes can be kept
        // without the ranges.
        let encoded = shift(ranges.as_deref())
            .or_else(|| if ranges.is_some() { shift(None) } else { None })?;
        Some((
            encoded.scopes.into_iter().map(|scope| scope.map(Cow::Owned)).collect(),
            encoded.ranges.map(Cow::Owned).into_iter().collect(),
        ))
    }
}

impl<'a> ConcatSourceMapBuilder<'a> {
    /// Create new `ConcatSourceMapBuilder` with pre-allocated capacity.
    ///
    /// Allocating capacity before adding sourcemaps with `add_sourcemap` avoids memory copies
    /// and increases performance.
    ///
    /// Alternatively, use `from_sourcemaps`.
    pub fn with_capacity(
        names_len: usize,
        sources_len: usize,
        tokens_len: usize,
        token_chunks_len: usize,
    ) -> Self {
        Self {
            strings: ConcatStrings::with_capacity(names_len, sources_len),
            tokens: Vec::with_capacity(tokens_len),
            token_chunks: Vec::with_capacity(token_chunks_len),
            token_chunk_prev_source: (0, 0, 0),
            token_chunk_prev_name_id: 0,
        }
    }

    /// Whether to include the input maps' scope information (`scopes` and `ranges`, from the
    /// [ECMA-426 Scopes proposal](https://github.com/tc39/ecma426/blob/main/proposals/scopes.md))
    /// in the result. Off by default.
    ///
    /// When enabled, each input map's scope information is decoded, shifted to the combined map
    /// and re-encoded. A map with malformed ranges keeps only its original scopes, and a map with
    /// malformed scopes contributes none. When disabled, the result has no `scopes` or `ranges`
    /// and nothing is decoded.
    ///
    /// It applies to all input maps, including those added before the call. For that, the builder
    /// keeps each input map's encoded scope information until
    /// [`into_sourcemap`](Self::into_sourcemap), also when disabled. Borrowed strings are not
    /// copied, but the scope strings of maps moved in with
    /// [`add_sourcemap_owned`](Self::add_sourcemap_owned) stay in memory until then.
    ///
    /// # Example
    /// ```
    /// # use oxc_sourcemap::{ConcatSourceMapBuilder, SourceMap};
    /// # let sourcemap1 = SourceMap::default();
    /// # let sourcemap2 = SourceMap::default();
    /// let combined_sourcemap =
    ///     ConcatSourceMapBuilder::from_sourcemaps(&[(&sourcemap1, 0), (&sourcemap2, 100)])
    ///         .with_scopes(true)
    ///         .into_sourcemap();
    /// ```
    #[must_use]
    pub fn with_scopes(mut self, enabled: bool) -> Self {
        self.strings.scopes_enabled = enabled;
        self
    }

    /// Sum the `names` / `sources` / `tokens` lengths across `maps`, to pre-size the builder.
    fn sum_lengths<'s, 'd: 's>(
        maps: impl Iterator<Item = &'s SourceMap<'d>>,
    ) -> (usize, usize, usize) {
        maps.fold((0, 0, 0), |(names, sources, tokens), map| {
            (names + map.names.len(), sources + map.sources.len(), tokens + map.tokens.len())
        })
    }

    /// Create new `ConcatSourceMapBuilder` from an array of `SourceMap`s and line offsets.
    ///
    /// This avoids memory copies versus creating builder with `ConcatSourceMapBuilder::default()`
    /// and then adding sourcemaps individually with `add_sourcemap`.
    ///
    /// # Example
    /// ```no_run
    /// # use oxc_sourcemap::ConcatSourceMapBuilder;
    /// # use oxc_sourcemap::SourceMap;
    /// # let sourcemap1 = SourceMap::default();
    /// # let sourcemap2 = SourceMap::default();
    /// let builder = ConcatSourceMapBuilder::from_sourcemaps(&[
    ///   (&sourcemap1, 0),
    ///   (&sourcemap2, 100),
    /// ]);
    /// let combined_sourcemap = builder.into_sourcemap();
    /// ```
    pub fn from_sourcemaps(sourcemap_and_line_offsets: &[(&'a SourceMap<'_>, u32)]) -> Self {
        let (names_len, sources_len, tokens_len) =
            Self::sum_lengths(sourcemap_and_line_offsets.iter().map(|(sourcemap, _)| *sourcemap));
        let mut builder = Self::with_capacity(
            names_len,
            sources_len,
            tokens_len,
            sourcemap_and_line_offsets.len(),
        );

        for &(sourcemap, line_offset) in sourcemap_and_line_offsets {
            builder.add_sourcemap(sourcemap, line_offset);
        }

        builder
    }

    /// Create a `ConcatSourceMapBuilder` from **owned** `SourceMap`s and line offsets, **moving**
    /// their strings in (no copy).
    ///
    /// The owned counterpart of [`from_sourcemaps`](Self::from_sourcemaps) — see
    /// [`add_sourcemap_owned`](Self::add_sourcemap_owned). This is the fastest way to join owned
    /// maps that are discarded afterwards (e.g. a bundler joining rendered modules): no
    /// name/source/sourcesContent string is copied.
    pub fn from_owned_sourcemaps(sourcemap_and_line_offsets: Vec<(SourceMap<'a>, u32)>) -> Self {
        let (names_len, sources_len, tokens_len) =
            Self::sum_lengths(sourcemap_and_line_offsets.iter().map(|(sourcemap, _)| sourcemap));
        let mut builder = Self::with_capacity(
            names_len,
            sources_len,
            tokens_len,
            sourcemap_and_line_offsets.len(),
        );

        for (sourcemap, line_offset) in sourcemap_and_line_offsets {
            builder.add_sourcemap_owned(sourcemap, line_offset);
        }

        builder
    }

    /// Add a **borrowed** `SourceMap`'s entries to the concatenation, offset by `line_offset`.
    ///
    /// Strings are borrowed from `sourcemap` for `'a` (no allocation), so the result cannot
    /// outlive it. Use [`add_sourcemap_owned`](Self::add_sourcemap_owned) when you own the map and
    /// want to move its strings in instead.
    pub fn add_sourcemap(&mut self, sourcemap: &'a SourceMap<'_>, line_offset: u32) {
        let offsets = self.strings.add_borrowed(sourcemap, line_offset);
        self.add_tokens(&sourcemap.tokens, offsets);
    }

    /// Add an **owned** `SourceMap` to the concatenation, **moving** its strings in (no copy),
    /// offset by `line_offset`.
    ///
    /// This is the fastest path when the inputs are owned and discarded after the join: the
    /// name/source/sourcesContent `Cow::Owned` heap buffers are moved across rather than copied,
    /// so the cost is independent of how much `sourcesContent` rides along. Pair with
    /// [`into_sourcemap`](Self::into_sourcemap), which then moves the entries straight into the
    /// result (and, for `'static` inputs, returns a `'static` map without any copy).
    pub fn add_sourcemap_owned(&mut self, sourcemap: SourceMap<'a>, line_offset: u32) {
        let mut parts = sourcemap.into_parts();
        let tokens = std::mem::take(&mut parts.tokens);
        let offsets = self.strings.add_owned(parts, line_offset);
        self.add_tokens(&tokens, offsets);
    }

    /// Append `tokens` to `self.tokens`, translated by `line_offset` / `source_offset` /
    /// `name_offset` so they resolve against the combined `sources` / `names` arrays, and record
    /// the matching [`TokenChunk`]. Shared by `add_sourcemap` (borrowed) and `add_sourcemap_owned`
    /// (owned) — only how the strings get in differs.
    fn add_tokens(&mut self, tokens: &[Token], offsets: Offsets) {
        let Offsets { line: line_offset, source: source_offset, name: name_offset } = offsets;
        let start = self.tokens.len();
        // The chunk header records the VLQ baseline as it stood *before* this chunk.
        let (chunk_prev_source_id, chunk_prev_src_line, chunk_prev_src_col) =
            self.token_chunk_prev_source;
        let chunk_prev_name_id = self.token_chunk_prev_name_id;

        if start == 0 && line_offset == 0 && source_offset == 0 && name_offset == 0 {
            // Genuinely the first contributing map: no line/source/name offset, and no previous
            // token to dedup against, so every token is unchanged — copy them in one `memcpy`.
            // (A prior map can add sources/names without tokens, leaving `start == 0` while the
            // offsets are non-zero, so all four conditions must hold to skip translation.)
            self.tokens.extend_from_slice(tokens);
        } else {
            self.tokens.reserve(tokens.len());
            let mut tokens = tokens.iter();
            // Boundary dedup: only the first token can equal the previous map's last token (every
            // later token has a distinct generated position), so check it once and drop if equal.
            if let Some(first) = tokens.next() {
                let first = first.translated(line_offset, source_offset, name_offset);
                if self.tokens.last() != Some(&first) {
                    self.tokens.push(first);
                }
            }
            self.tokens.extend(
                tokens.map(|token| token.translated(line_offset, source_offset, name_offset)),
            );
        }

        // Unmapped segments only encode the generated column, so the source id, original
        // coordinates and name carry over from the last mapped token. A name is only written for
        // a mapped token, so the name of an unmapped token is not part of the baseline. Scan the
        // appended tokens back to the last mapped token, then, if it has no name, on to the last
        // mapped token with one. Keep the previous chunk's baseline for an id that is absent.
        // A fully unmapped chunk is visited once.
        let mut appended = self.tokens[start..].iter().rev();
        let mut prev_name_id = None;
        let prev_source = appended.by_ref().find_map(|token| {
            let source_id = token.get_source_id()?;
            prev_name_id = token.get_name_id();
            Some((source_id, token.get_src_line(), token.get_src_col()))
        });
        if let Some(prev_source) = prev_source {
            self.token_chunk_prev_source = prev_source;
        }
        self.token_chunk_prev_name_id = prev_name_id
            .or_else(|| appended.find_map(|token| token.get_source_id().and(token.get_name_id())))
            .unwrap_or(chunk_prev_name_id);

        // Record the chunk once boundary dedup has settled the actual end index.
        let end = self.tokens.len() as u32;
        let chunk = if start > 0 {
            let prev = &self.tokens[start - 1];
            TokenChunk::new(
                start as u32,
                end,
                prev.get_dst_line(),
                prev.get_dst_col(),
                chunk_prev_src_line,
                chunk_prev_src_col,
                chunk_prev_name_id,
                chunk_prev_source_id,
            )
        } else {
            TokenChunk::new(0, end, 0, 0, 0, 0, 0, 0)
        };
        self.token_chunks.push(chunk);
    }

    /// Finish, moving the accumulated names/sources/contents straight into a [`SourceMap<'a>`]
    /// (zero copy — the `Cow` vectors are moved, not rebuilt).
    pub fn into_sourcemap(self) -> SourceMap<'a> {
        self.strings.into_sourcemap(self.tokens.into_boxed_slice(), Some(self.token_chunks))
    }

    /// Same as [`Self::into_sourcemap`], but detaches to a `'static` [`crate::OwnedSourceMap`].
    /// Entries moved in via [`add_sourcemap_owned`](Self::add_sourcemap_owned) are kept as-is
    /// (no copy); only borrowed entries (from [`add_sourcemap`](Self::add_sourcemap)) are copied.
    #[inline]
    pub fn into_owned_sourcemap(self) -> crate::OwnedSourceMap {
        self.into_sourcemap().into_owned_sourcemap()
    }
}

/// Join the scope information of the input maps, with `null` entries for the sources of maps
/// without any, so `scopes` stays index-aligned with the `sources_len` combined sources.
#[expect(clippy::type_complexity)]
fn join_scope_inputs(
    inputs: Vec<ScopeInput<'_>>,
    sources_len: usize,
) -> (Option<Vec<Option<Cow<'_, str>>>>, Option<Vec<Cow<'_, str>>>) {
    let mut scopes: Option<Vec<_>> = None;
    let mut ranges = Vec::new();
    for input in inputs {
        let source_offset = input.offsets.source as usize;
        let Some((input_scopes, input_ranges)) = input.shift() else { continue };
        let scopes = scopes.get_or_insert_with(Vec::new);
        scopes.resize(source_offset, None);
        scopes.extend(input_scopes);
        ranges.extend(input_ranges);
    }
    if let Some(scopes) = &mut scopes {
        scopes.resize(sources_len, None);
    }
    // Leave out fields without content, such as `scopes` when only `ranges` were given.
    let scopes = scopes.filter(|scopes| scopes.iter().any(Option::is_some));
    (scopes, (!ranges.is_empty()).then_some(ranges))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for chunk in &builder.token_chunks[1..] {
            assert_eq!(chunk.prev_source_id, 2);
            assert_eq!(chunk.prev_name_id, 3);
        }
        assert_eq!(builder.token_chunk_prev_source, (3, 0, 0));
        assert_eq!(builder.token_chunk_prev_name_id, 4);
        let map = builder.into_sourcemap();
        let json = map.to_json_string();
        let decoded = SourceMap::from_json_string(&json).unwrap();
        assert_eq!(decoded.tokens, map.tokens);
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
        .map(|(names, source, token)| SourceMap {
            names: names.into_iter().map(Cow::Borrowed).collect(),
            sources: vec![Some(source.into())],
            tokens: Box::new([token]),
            ..SourceMap::default()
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

        assert_eq!(expected.to_json().mappings, concat_sm.to_json().mappings);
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
        let builder =
            ConcatSourceMapBuilder::from_owned_sourcemaps(vec![(sm1, 0), (sm2, 2), (sm3, 2)]);
        assert_test_result(builder.into_sourcemap());
    }

    #[test]
    fn serialization_after_unmapped_segments() {
        let mapped = |tokens: Vec<Token>| SourceMap {
            sources: vec![Some("input.js".into())],
            tokens: tokens.into_boxed_slice(),
            ..SourceMap::default()
        };
        let first =
            mapped(vec![Token::new(0, 0, 3, 5, Some(0), None), Token::new(0, 8, 0, 0, None, None)]);
        let unmapped = SourceMap {
            tokens: Box::new([Token::new(0, 0, 0, 0, None, None)]),
            ..SourceMap::default()
        };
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

        let owned = ConcatSourceMapBuilder::from_owned_sourcemaps(vec![(a, 0), (b, 5)])
            .into_owned_sourcemap();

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

        let map =
            ConcatSourceMapBuilder::from_owned_sourcemaps(vec![(tokenless, 0), (with_token, 0)])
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
            vec![
                Token::new(1, 1, 1, 1, Some(0), Some(0)),
                Token::new(2, 5, 2, 5, Some(0), Some(0)),
            ]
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
        assert_eq!(concat_sm.tokens.len(), 4);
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
        assert_eq!(concat_sm.tokens.len(), 3);
        assert_eq!(concat_sm.tokens[1], Token::new(2, 3, 0, 0, None, None));
        assert_eq!(concat_sm.tokens[2], Token::new(3, 9, 0, 0, None, None));
    }
}
