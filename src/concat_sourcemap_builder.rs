use std::borrow::Cow;

use crate::{
    ScopeDecodeMode, SourceMap, Token,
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
    pub(crate) names: Vec<Cow<'a, str>>,
    pub(crate) sources: Vec<Option<Cow<'a, str>>>,
    pub(crate) source_contents: Vec<Option<Cow<'a, str>>>,
    pub(crate) tokens: Vec<Token>,
    /// Token ranges and their initial VLQ state for encoding each concatenated map.
    pub(crate) token_chunks: Vec<TokenChunk>,
    pub(crate) token_chunk_prev_source: (u32, u32, u32),
    pub(crate) token_chunk_prev_name_id: u32,
    /// Whether the result includes the input maps' scope information.
    pub(crate) scopes_enabled: bool,
    /// Scope information of the input maps that have any, joined by `into_sourcemap` when
    /// enabled. Kept encoded so that nothing is decoded when disabled.
    pub(crate) scope_inputs: Vec<ScopeInput<'a>>,
    /// Whether any input map has range mappings.
    pub(crate) has_range_mappings: bool,
}

/// One input map's encoded scope information, with the offsets it was added at.
#[derive(Debug)]
pub(crate) struct ScopeInput<'a> {
    scopes: Option<Vec<Option<Cow<'a, str>>>>,
    ranges: Option<Vec<Cow<'a, str>>>,
    names_len: usize,
    sources_len: usize,
    offsets: Offsets,
}

impl<'a> ScopeInput<'a> {
    pub(crate) fn new(
        scopes: Option<Vec<Option<Cow<'a, str>>>>,
        ranges: Option<Vec<Cow<'a, str>>>,
        names_len: usize,
        sources_len: usize,
        offsets: Offsets,
    ) -> Self {
        Self { scopes, ranges, names_len, sources_len, offsets }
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
            names: Vec::with_capacity(names_len),
            sources: Vec::with_capacity(sources_len),
            source_contents: Vec::with_capacity(sources_len),
            tokens: Vec::with_capacity(tokens_len),
            token_chunks: Vec::with_capacity(token_chunks_len),
            token_chunk_prev_source: (0, 0, 0),
            token_chunk_prev_name_id: 0,
            has_range_mappings: false,
            scopes_enabled: false,
            scope_inputs: Vec::new(),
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
        self.scopes_enabled = enabled;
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

    /// Pad `source_contents` with `None` so it stays index-aligned with `sources`. An input map's
    /// `sourcesContent` may be absent or shorter than its `sources` (it is not normalized on
    /// decode), and contents are indexed by source id — without this, a later map's content would
    /// shift onto an earlier map's source. A no-op when the map's contents already cover its
    /// sources (the common case), so it costs nothing there.
    fn pad_source_contents(&mut self) {
        self.source_contents.resize(self.sources.len(), None);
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
        let source_offset = self.sources.len() as u32;
        let name_offset = self.names.len() as u32;

        // Borrow strings directly from the input map — no allocations. The output `SourceMap`'s
        // lifetime is tied to `'a`, so the borrow checker enforces that input maps outlive it.
        self.sources.extend(sourcemap.get_sources().map(|source| source.map(Cow::Borrowed)));
        self.source_contents
            .extend(sourcemap.get_source_contents().map(|content| content.map(Cow::Borrowed)));
        self.pad_source_contents();
        self.names.extend(sourcemap.get_names().map(Cow::Borrowed));

        self.add_scope_info(
            sourcemap.scopes.as_ref().map(|scopes| {
                scopes.iter().map(|scope| scope.as_deref().map(Cow::Borrowed)).collect()
            }),
            sourcemap
                .ranges
                .as_ref()
                .map(|ranges| ranges.iter().map(|segment| Cow::Borrowed(&**segment)).collect()),
            sourcemap.names.len(),
            sourcemap.sources.len(),
            Offsets { line: line_offset, source: source_offset, name: name_offset },
        );
        self.has_range_mappings |= sourcemap.has_range_mappings;
        self.add_tokens(&sourcemap.tokens, line_offset, source_offset, name_offset);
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
        let source_offset = self.sources.len() as u32;
        let name_offset = self.names.len() as u32;

        self.has_range_mappings |= sourcemap.has_range_mappings;
        let parts = sourcemap.into_parts();
        let (names_len, sources_len) = (parts.names.len(), parts.sources.len());

        // Move the owned entries in — no string bytes are copied.
        self.sources.extend(parts.sources);
        self.source_contents.extend(parts.source_contents);
        self.pad_source_contents();
        self.names.extend(parts.names);

        self.add_scope_info(
            parts.scopes,
            parts.ranges,
            names_len,
            sources_len,
            Offsets { line: line_offset, source: source_offset, name: name_offset },
        );
        self.add_tokens(&parts.tokens, line_offset, source_offset, name_offset);
    }

    /// Record one input map's `scopes` and `ranges` with the offsets it is added at.
    fn add_scope_info(
        &mut self,
        scopes: Option<Vec<Option<Cow<'a, str>>>>,
        ranges: Option<Vec<Cow<'a, str>>>,
        names_len: usize,
        sources_len: usize,
        offsets: Offsets,
    ) {
        if scopes.is_some() || ranges.is_some() {
            self.scope_inputs.push(ScopeInput::new(
                scopes,
                ranges,
                names_len,
                sources_len,
                offsets,
            ));
        }
    }

    /// Append `tokens` to `self.tokens`, translated by `line_offset` / `source_offset` /
    /// `name_offset` so they resolve against the combined `sources` / `names` arrays, and record
    /// the matching [`TokenChunk`]. Shared by `add_sourcemap` (borrowed) and `add_sourcemap_owned`
    /// (owned) — only how the strings get in differs.
    fn add_tokens(
        &mut self,
        tokens: &[Token],
        line_offset: u32,
        source_offset: u32,
        name_offset: u32,
    ) {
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
        let (scopes, ranges) = if self.scopes_enabled {
            join_scope_inputs(self.scope_inputs, self.sources.len())
        } else {
            (None, None)
        };
        let mut sourcemap = SourceMap::with_range_flag(
            None,
            self.names,
            None,
            self.sources,
            self.source_contents,
            self.tokens.into_boxed_slice(),
            Some(self.token_chunks),
            self.has_range_mappings,
        );
        sourcemap.scopes = scopes;
        sourcemap.ranges = ranges.map(Vec::into_boxed_slice);
        sourcemap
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
pub(crate) fn join_scope_inputs(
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
