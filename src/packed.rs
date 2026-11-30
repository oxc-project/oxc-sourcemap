//! A source map that holds its mappings in [`Mappings`]: see [`PackedSourceMap`].

use std::borrow::Cow;

use crate::{
    Mappings, MappingsIter, ScopeDecodeMode, ScopeInfo, SourceMap,
    concat_sourcemap_builder::{ScopeInput, join_scope_inputs},
    decode::{JSONSourceMap, decode_packed, decode_packed_from_string},
    encode::{encode_packed, encode_packed_to_string},
    error::Result,
    scopes::Offsets,
    token::Token,
};

/// A source map that holds its mappings in [`Mappings`], about 3 bytes for each token.
///
/// A [`SourceMap`] holds its mappings as decoded [`Token`]s, 24 bytes each. That is the right
/// shape for lookups, but most maps in a build are only held for most of their life: the map of
/// a module waits for its chunk, and the map of a chunk waits to be written. `PackedSourceMap`
/// is for those maps. It converts to and from JSON and joins with other maps (see
/// [`PackedConcatSourceMapBuilder`]) without decoding its tokens, and decodes them only when
/// asked.
///
/// Create one with [`SourceMap::into_packed`], from [`Mappings`] with [`new`](Self::new), or
/// parse JSON straight into it with [`from_json_string`](Self::from_json_string). Get a
/// [`SourceMap`] back for lookups with [`unpack`](Self::unpack) or
/// [`into_sourcemap`](Self::into_sourcemap), or write JSON straight from it with
/// [`to_json_string`](Self::to_json_string).
///
/// The names, the sources and the other fields are held as in [`SourceMap`]. An unmapped token
/// keeps only its generated position, see [`Mappings`].
///
/// # Example
///
/// ```
/// use oxc_sourcemap::{PackedConcatSourceMapBuilder, PackedSourceMap};
///
/// let json = r#"{"version":3,"sources":["a.js"],"names":[],"mappings":"AAAA;AACA"}"#;
/// let a = PackedSourceMap::from_json_string(json).unwrap();
/// let b = PackedSourceMap::from_json_string(json).unwrap();
///
/// // Join and serialize without decoding the tokens.
/// let joined =
///     PackedConcatSourceMapBuilder::from_sourcemaps(&[(&a, 0), (&b, 2)]).into_sourcemap();
/// assert_eq!(joined.token_count(), 4);
/// let _json = joined.to_json_string();
///
/// // Decode the tokens for lookups.
/// let map = joined.unpack();
/// let table = map.generate_lookup_table();
/// assert_eq!(map.lookup_token(&table, 2, 0).unwrap().get_source_id(), Some(1));
/// ```
#[derive(Debug, Clone, Default)]
pub struct PackedSourceMap<'a> {
    /// The map without its tokens.
    strings: SourceMap<'a>,
    mappings: Mappings,
}

impl<'a> PackedSourceMap<'a> {
    pub(crate) fn from_raw(strings: SourceMap<'a>, mappings: Mappings) -> Self {
        debug_assert!(strings.tokens.is_empty() && strings.token_chunks.is_none());
        Self { strings, mappings }
    }

    /// Create a map from its fields. `mappings` refers to `sources` and `names` by index.
    pub fn new(
        file: Option<Cow<'a, str>>,
        names: Vec<Cow<'a, str>>,
        source_root: Option<Cow<'a, str>>,
        sources: Vec<Option<Cow<'a, str>>>,
        source_contents: Vec<Option<Cow<'a, str>>>,
        mappings: Mappings,
    ) -> Self {
        let strings = SourceMap::new(
            file,
            names,
            source_root,
            sources,
            source_contents,
            Box::default(),
            None,
        );
        Self { strings, mappings }
    }

    /// Convert from a [`JSONSourceMap`], like [`SourceMap::from_json`]. The mappings are
    /// written straight into [`Mappings`].
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported version, malformed mappings, or invalid source or
    /// name references.
    pub fn from_json(value: JSONSourceMap) -> Result<PackedSourceMap<'static>> {
        decode_packed(value)
    }

    /// Parse a source map JSON string, like [`SourceMap::from_json_string`]. The mappings are
    /// written straight into [`Mappings`], without an array of tokens.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid JSON, an unsupported version, malformed mappings,
    /// or invalid source or name references.
    pub fn from_json_string(value: &'a str) -> Result<Self> {
        decode_packed_from_string(value)
    }

    /// Convert to a [`JSONSourceMap`], like [`SourceMap::to_json`], without decoding the tokens.
    pub fn to_json(&self) -> JSONSourceMap {
        encode_packed(&self.strings, &self.mappings)
    }

    /// Serialize to JSON, like [`SourceMap::to_json_string`], without decoding the tokens.
    pub fn to_json_string(&self) -> String {
        encode_packed_to_string(&self.strings, &self.mappings)
    }

    /// Serialize to a `data:` URL, like [`SourceMap::to_data_url`].
    pub fn to_data_url(&self) -> String {
        let base_64_str = base64_simd::STANDARD.encode_to_string(self.to_json_string().as_bytes());
        format!("data:application/json;charset=utf-8;base64,{base_64_str}")
    }

    /// Detach from borrowed input, like [`SourceMap::into_owned`].
    pub fn into_owned(self) -> PackedSourceMap<'static> {
        PackedSourceMap { strings: self.strings.into_owned(), mappings: self.mappings }
    }

    /// Decode into a [`SourceMap`] that borrows the strings of this map, for lookups.
    pub fn unpack(&self) -> SourceMap<'_> {
        let strings = &self.strings;
        fn borrow<'s>(s: &'s Option<Cow<'_, str>>) -> Option<Cow<'s, str>> {
            s.as_deref().map(Cow::Borrowed)
        }
        SourceMap {
            file: borrow(&strings.file),
            names: strings.names.iter().map(|name| Cow::Borrowed(&**name)).collect(),
            source_root: borrow(&strings.source_root),
            sources: strings.sources.iter().map(borrow).collect(),
            source_contents: strings.source_contents.iter().map(borrow).collect(),
            tokens: decode_tokens(&self.mappings),
            token_chunks: None,
            ignore_list: strings.ignore_list.clone(),
            debug_id: borrow(&strings.debug_id),
            scopes: strings.scopes.as_ref().map(|scopes| scopes.iter().map(borrow).collect()),
            ranges: strings
                .ranges
                .as_ref()
                .map(|ranges| ranges.iter().map(|segment| Cow::Borrowed(&**segment)).collect()),
        }
    }

    /// Decode into a [`SourceMap`], moving the strings.
    pub fn into_sourcemap(self) -> SourceMap<'a> {
        let tokens = decode_tokens(&self.mappings);
        SourceMap { tokens, ..self.strings }
    }

    /// The mappings.
    pub fn mappings(&self) -> &Mappings {
        &self.mappings
    }

    /// The mappings, to replace them or add tokens. Tokens refer to `sources` and `names` by
    /// index.
    pub fn mappings_mut(&mut self) -> &mut Mappings {
        &mut self.mappings
    }

    /// Decode the tokens, in the order of the `mappings` field.
    pub fn tokens(&self) -> MappingsIter<'_> {
        self.mappings.tokens()
    }

    /// The number of tokens.
    pub fn token_count(&self) -> usize {
        self.mappings.len()
    }

    pub fn get_file(&self) -> Option<&str> {
        self.strings.get_file()
    }

    /// Set the `file` field.
    pub fn set_file(&mut self, file: &str) {
        self.strings.set_file(file);
    }

    pub fn get_source_root(&self) -> Option<&str> {
        self.strings.get_source_root()
    }

    pub fn get_names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.strings.get_names()
    }

    pub fn get_name(&self, id: u32) -> Option<&str> {
        self.strings.get_name(id)
    }

    /// Iterate over source names, preserving `None` entries for unknown names.
    pub fn get_sources(&self) -> impl ExactSizeIterator<Item = Option<&str>> {
        self.strings.get_sources()
    }

    /// Get a source name, or `None` if the name is unknown or the id is out of range.
    pub fn get_source(&self, id: u32) -> Option<&str> {
        self.strings.get_source(id)
    }

    /// Set the `sources` field. See [`SourceMap::set_sources`].
    pub fn set_sources<S: AsRef<str>, I: IntoIterator<Item = Option<S>>>(&mut self, sources: I) {
        self.strings.set_sources(sources);
    }

    pub fn get_source_contents(&self) -> impl ExactSizeIterator<Item = Option<&str>> {
        self.strings.get_source_contents()
    }

    pub fn get_source_content(&self, id: u32) -> Option<&str> {
        self.strings.get_source_content(id)
    }

    pub fn get_source_and_content(&self, id: u32) -> Option<(&str, &str)> {
        self.strings.get_source_and_content(id)
    }

    /// Set the `sourcesContent` field. See [`SourceMap::set_source_contents`].
    pub fn set_source_contents(&mut self, source_contents: Vec<Option<&str>>) {
        self.strings.set_source_contents(source_contents);
    }

    pub fn get_ignore_list(&self) -> Option<&[u32]> {
        self.strings.get_ignore_list()
    }

    /// Set the `ignoreList` field.
    pub fn set_ignore_list(&mut self, ignore_list: Vec<u32>) {
        self.strings.set_ignore_list(ignore_list);
    }

    pub fn get_debug_id(&self) -> Option<&str> {
        self.strings.get_debug_id()
    }

    /// Set the `debugId` field.
    pub fn set_debug_id(&mut self, debug_id: &str) {
        self.strings.set_debug_id(debug_id);
    }

    /// Decode the `scopes` and `ranges` fields. See [`SourceMap::decode_scope_info`].
    ///
    /// # Errors
    ///
    /// Only in [`ScopeDecodeMode::Strict`]: returns an error for malformed or inconsistent scope
    /// information.
    pub fn decode_scope_info(&self, mode: ScopeDecodeMode) -> Result<Option<ScopeInfo>> {
        self.strings.decode_scope_info(mode)
    }

    /// Encode `info` into the `scopes` and `ranges` fields. See [`SourceMap::set_scope_info`].
    ///
    /// # Errors
    ///
    /// Returns an error, leaving the map unchanged, when `info` is not consistent with this map,
    /// as for [`SourceMap::set_scope_info`].
    pub fn set_scope_info(&mut self, info: &ScopeInfo) -> Result<()> {
        self.strings.set_scope_info(info)
    }

    /// Remove the `scopes` and `ranges` fields.
    pub fn clear_scope_info(&mut self) {
        self.strings.clear_scope_info();
    }

    /// The encoded `scopes` field, one entry per source with `None` for sources without scopes.
    pub fn get_encoded_scopes(&self) -> Option<impl ExactSizeIterator<Item = Option<&str>>> {
        self.strings.get_encoded_scopes()
    }

    /// The encoded `ranges` field, one entry per segment.
    pub fn get_encoded_ranges(&self) -> Option<impl ExactSizeIterator<Item = &str>> {
        self.strings.get_encoded_ranges()
    }
}

/// Decode the tokens of `mappings` into an array.
fn decode_tokens(mappings: &Mappings) -> Box<[Token]> {
    let mut tokens = Vec::with_capacity(mappings.len());
    // `for_each` decodes with the state in registers, see `MappingsIter::fold`.
    mappings.tokens().for_each(|token| tokens.push(token));
    tokens.into_boxed_slice()
}

impl<'a> SourceMap<'a> {
    /// Pack the mappings of this map. See [`PackedSourceMap`].
    ///
    /// The strings are moved. An unmapped token keeps only its generated position.
    pub fn into_packed(mut self) -> PackedSourceMap<'a> {
        let mappings = Mappings::from_tokens(self.tokens.iter().copied());
        self.tokens = Box::default();
        // Token chunks describe ranges of `tokens` for serializing them, and the tokens are gone.
        self.token_chunks = None;
        PackedSourceMap { strings: self, mappings }
    }
}

impl<'a> From<SourceMap<'a>> for PackedSourceMap<'a> {
    fn from(map: SourceMap<'a>) -> Self {
        map.into_packed()
    }
}

impl<'a> From<PackedSourceMap<'a>> for SourceMap<'a> {
    fn from(map: PackedSourceMap<'a>) -> Self {
        map.into_sourcemap()
    }
}

/// Joins [`PackedSourceMap`]s, like [`ConcatSourceMapBuilder`](crate::ConcatSourceMapBuilder)
/// joins [`SourceMap`]s.
///
/// The mappings are joined as bytes, see [`Mappings::append`]: the tokens are not decoded, and
/// the result is as compact as its inputs.
///
/// [`add_sourcemap`](Self::add_sourcemap) borrows the strings of a map that outlives the
/// builder, and [`add_sourcemap_owned`](Self::add_sourcemap_owned) moves them in. Neither
/// copies a string.
///
/// Scope information (`scopes` and `ranges`) of the input maps is dropped unless enabled with
/// [`with_scopes`](Self::with_scopes).
#[derive(Debug, Default)]
pub struct PackedConcatSourceMapBuilder<'a> {
    names: Vec<Cow<'a, str>>,
    sources: Vec<Option<Cow<'a, str>>>,
    source_contents: Vec<Option<Cow<'a, str>>>,
    mappings: Mappings,
    /// Whether the result includes the input maps' scope information.
    scopes_enabled: bool,
    /// Scope information of the input maps that have any, see
    /// [`ConcatSourceMapBuilder`](crate::ConcatSourceMapBuilder).
    scope_inputs: Vec<ScopeInput<'a>>,
}

impl<'a> PackedConcatSourceMapBuilder<'a> {
    /// Create a builder with room for `names_len` names, `sources_len` sources and
    /// `mappings_byte_len` bytes of mappings: the sum of [`Mappings::byte_len`] of the maps to
    /// add.
    pub fn with_capacity(names_len: usize, sources_len: usize, mappings_byte_len: usize) -> Self {
        Self {
            names: Vec::with_capacity(names_len),
            sources: Vec::with_capacity(sources_len),
            source_contents: Vec::with_capacity(sources_len),
            // A token at the start of each map may be written again, a few bytes longer.
            mappings: Mappings::with_byte_capacity(mappings_byte_len + mappings_byte_len / 64),
            scopes_enabled: false,
            scope_inputs: Vec::new(),
        }
    }

    /// Whether to include the input maps' scope information in the result. Off by default.
    /// See [`ConcatSourceMapBuilder::with_scopes`](crate::ConcatSourceMapBuilder::with_scopes).
    #[must_use]
    pub fn with_scopes(mut self, enabled: bool) -> Self {
        self.scopes_enabled = enabled;
        self
    }

    /// Sum the `names` / `sources` / mappings lengths across `maps`, to pre-size the builder.
    fn sum_lengths<'s, 'd: 's>(
        maps: impl Iterator<Item = &'s PackedSourceMap<'d>>,
    ) -> (usize, usize, usize) {
        maps.fold((0, 0, 0), |(names, sources, bytes), map| {
            (
                names + map.strings.names.len(),
                sources + map.strings.sources.len(),
                // The first token of each map may be written again, a few bytes longer.
                bytes + map.mappings.byte_len() + 16,
            )
        })
    }

    /// Create a builder from maps and the generated line that each one starts at.
    pub fn from_sourcemaps(sourcemap_and_line_offsets: &[(&'a PackedSourceMap<'_>, u32)]) -> Self {
        let (names_len, sources_len, byte_len) =
            Self::sum_lengths(sourcemap_and_line_offsets.iter().map(|(map, _)| *map));
        let mut builder = Self::with_capacity(names_len, sources_len, byte_len);
        for &(sourcemap, line_offset) in sourcemap_and_line_offsets {
            builder.add_sourcemap(sourcemap, line_offset);
        }
        builder
    }

    /// Create a builder from owned maps and the generated line that each one starts at, moving
    /// their strings in.
    pub fn from_owned_sourcemaps(
        sourcemap_and_line_offsets: Vec<(PackedSourceMap<'a>, u32)>,
    ) -> Self {
        let (names_len, sources_len, byte_len) =
            Self::sum_lengths(sourcemap_and_line_offsets.iter().map(|(map, _)| map));
        let mut builder = Self::with_capacity(names_len, sources_len, byte_len);
        for (sourcemap, line_offset) in sourcemap_and_line_offsets {
            builder.add_sourcemap_owned(sourcemap, line_offset);
        }
        builder
    }

    /// Add a map whose generated code starts at line `line_offset`, borrowing its strings.
    pub fn add_sourcemap(&mut self, sourcemap: &'a PackedSourceMap<'_>, line_offset: u32) {
        let source_offset = self.sources.len() as u32;
        let name_offset = self.names.len() as u32;

        let strings = &sourcemap.strings;
        self.sources.extend(strings.get_sources().map(|source| source.map(Cow::Borrowed)));
        self.source_contents
            .extend(strings.get_source_contents().map(|content| content.map(Cow::Borrowed)));
        self.pad_source_contents();
        self.names.extend(strings.get_names().map(Cow::Borrowed));

        if let Some(input) = ScopeInput::borrowed(
            strings,
            Offsets { line: line_offset, source: source_offset, name: name_offset },
        ) {
            self.scope_inputs.push(input);
        }
        self.mappings.append(&sourcemap.mappings, line_offset, source_offset, name_offset);
    }

    /// Add a map whose generated code starts at line `line_offset`, moving its strings in.
    pub fn add_sourcemap_owned(&mut self, sourcemap: PackedSourceMap<'a>, line_offset: u32) {
        let source_offset = self.sources.len() as u32;
        let name_offset = self.names.len() as u32;

        let PackedSourceMap { strings, mappings } = sourcemap;
        let parts = strings.into_parts();
        let (names_len, sources_len) = (parts.names.len(), parts.sources.len());
        self.sources.extend(parts.sources);
        self.source_contents.extend(parts.source_contents);
        self.pad_source_contents();
        self.names.extend(parts.names);

        if let Some(input) = ScopeInput::new(
            parts.scopes,
            parts.ranges,
            names_len,
            sources_len,
            Offsets { line: line_offset, source: source_offset, name: name_offset },
        ) {
            self.scope_inputs.push(input);
        }
        self.mappings.append(&mappings, line_offset, source_offset, name_offset);
    }

    /// Contents are indexed by source id, and a map may have fewer contents than sources.
    /// Pad with `None` so that the contents of the next map line up with its sources.
    fn pad_source_contents(&mut self) {
        self.source_contents.resize(self.sources.len(), None);
    }

    /// Finish, moving the names, sources and contents into a [`PackedSourceMap`].
    pub fn into_sourcemap(mut self) -> PackedSourceMap<'a> {
        let (scopes, ranges) = if self.scopes_enabled {
            join_scope_inputs(self.scope_inputs, self.sources.len())
        } else {
            (None, None)
        };
        self.mappings.shrink_to_fit();
        let mut map = PackedSourceMap::new(
            None,
            self.names,
            None,
            self.sources,
            self.source_contents,
            self.mappings,
        );
        map.strings.scopes = scopes;
        map.strings.ranges = ranges;
        map
    }
}
