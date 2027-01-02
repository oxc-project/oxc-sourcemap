use crate::SourceMap;

/// Sentinel value representing an invalid/missing ID for source or name.
/// Used when a token doesn't have an associated source file or name.
pub(crate) const INVALID_ID: u32 = u32::MAX;

/// Marks a [range mapping](Token::is_range) in the high bit of `Token::source_id`, so the flag
/// costs no memory. Source ids are at most [`MAX_SOURCE_ID`], and a range mapping always has a
/// source, so a flagged id is never `INVALID_ID`.
const RANGE_BIT: u32 = 1 << 31;

/// The largest source id: the next one with `RANGE_BIT` set would be `INVALID_ID`.
const MAX_SOURCE_ID: u32 = RANGE_BIT - 2;

/// The `Token` is used to generate vlq `mappings`.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Token {
    pub(crate) dst_line: u32,
    pub(crate) dst_col: u32,
    pub(crate) src_line: u32,
    pub(crate) src_col: u32,
    source_id: u32,
    name_id: u32,
}

impl Token {
    /// Create an unmapped token at the generated position.
    pub fn unmapped(dst_line: u32, dst_col: u32) -> Self {
        Self::new(dst_line, dst_col, 0, 0, None, None)
    }

    /// Create a token that maps the generated position to the original position.
    ///
    /// A `source_id` above 2^31 - 2, which no source map has the sources for, is the same as
    /// `None`.
    pub fn new(
        dst_line: u32,
        dst_col: u32,
        src_line: u32,
        src_col: u32,
        source_id: Option<u32>,
        name_id: Option<u32>,
    ) -> Self {
        Self {
            dst_line,
            dst_col,
            src_line,
            src_col,
            source_id: source_id.filter(|&id| id <= MAX_SOURCE_ID).unwrap_or(INVALID_ID),
            name_id: name_id.unwrap_or(INVALID_ID),
        }
    }

    /// Like [`new`](Self::new), with `INVALID_ID` for missing ids, for decoding. It has checked
    /// the source id against the map's sources, and checking it again measurably slows it down.
    #[inline]
    pub(crate) fn from_valid_ids(
        dst_line: u32,
        dst_col: u32,
        src_line: u32,
        src_col: u32,
        source_id: u32,
        name_id: u32,
    ) -> Self {
        debug_assert!(source_id <= MAX_SOURCE_ID || source_id == INVALID_ID);
        Self { dst_line, dst_col, src_line, src_col, source_id, name_id }
    }

    /// Returns this token as a [range mapping](Self::is_range), or as a regular mapping when
    /// `is_range` is `false`. A token without a source cannot be a range mapping, so it is
    /// returned unchanged.
    #[must_use]
    #[inline]
    pub fn with_range(self, is_range: bool) -> Self {
        if self.source_id == INVALID_ID {
            return self;
        }
        let source_id =
            if is_range { self.source_id | RANGE_BIT } else { self.source_id & !RANGE_BIT };
        Self { source_id, ..self }
    }

    /// Whether this token is a range mapping
    /// ([Range Mappings proposal](https://github.com/tc39/ecma426/blob/main/proposals/range-mappings.md)):
    /// every generated position from this token up to the next token maps to the original
    /// position offset by the same distance, rather than to this token's original position.
    #[inline]
    pub fn is_range(&self) -> bool {
        self.source_id != INVALID_ID && self.source_id & RANGE_BIT != 0
    }

    /// The original `(line, column)` of the generated position `(dst_line, dst_col)`, which must
    /// be at or after this token and before the next one.
    ///
    /// For a regular mapping, this is the token's original position. For a range mapping, on the
    /// token's own line the original column advances with the generated column; on a later line,
    /// the original line advances by the same number of lines and the column is the generated
    /// column, since text copied verbatim restarts at column 0 after a newline on both sides.
    /// This follows <https://github.com/tc39/ecma426/pull/297> and the tc39 test
    /// `rangeMappingsNewline`, rather than the draft spec text, which keeps the range's original
    /// column on later lines.
    #[inline]
    pub fn src_position_at(&self, dst_line: u32, dst_col: u32) -> (u32, u32) {
        if !self.is_range() {
            return (self.src_line, self.src_col);
        }
        let line_delta = dst_line.saturating_sub(self.dst_line);
        if line_delta == 0 {
            (self.src_line, self.src_col.saturating_add(dst_col.saturating_sub(self.dst_col)))
        } else {
            (self.src_line.saturating_add(line_delta), dst_col)
        }
    }

    /// This token moved to the generated position `(dst_line, dst_col)` that it covers, with the
    /// original position that it maps that position to.
    #[inline]
    pub(crate) fn moved_to(self, dst_line: u32, dst_col: u32) -> Self {
        let (src_line, src_col) = self.src_position_at(dst_line, dst_col);
        Self { dst_line, dst_col, src_line, src_col, ..self }
    }

    /// Translate this token for a concatenated source map: shift the generated line by
    /// `line_offset` and renumber the source/name ids by `source_offset` / `name_offset`,
    /// preserving the missing-id sentinel. Operates on the raw ids so there is no `Option`
    /// round-trip in the concat hot loop.
    #[inline]
    pub(crate) fn translated(self, line_offset: u32, source_offset: u32, name_offset: u32) -> Self {
        let shift = |id: u32, offset: u32| if id == INVALID_ID { INVALID_ID } else { id + offset };
        Self {
            dst_line: self.dst_line + line_offset,
            source_id: shift(self.source_id, source_offset),
            name_id: shift(self.name_id, name_offset),
            ..self
        }
    }

    /// Translate this token for a section of an index map that starts at `line_offset` and,
    /// on the section's first line, `column_offset`. Returns `None` when the generated position
    /// does not fit in a `u32`.
    #[inline]
    pub(crate) fn offset_by_section(
        self,
        line_offset: u32,
        column_offset: u32,
        source_offset: u32,
        name_offset: u32,
    ) -> Option<Self> {
        let dst_col = if self.dst_line == 0 {
            self.dst_col.checked_add(column_offset)?
        } else {
            self.dst_col
        };
        let dst_line = self.dst_line.checked_add(line_offset)?;
        Some(Self { dst_line, dst_col, ..self.translated(0, source_offset, name_offset) })
    }

    #[inline]
    pub fn get_dst_line(&self) -> u32 {
        self.dst_line
    }

    #[inline]
    pub fn get_dst_col(&self) -> u32 {
        self.dst_col
    }

    #[inline]
    pub fn get_src_line(&self) -> u32 {
        self.src_line
    }

    #[inline]
    pub fn get_src_col(&self) -> u32 {
        self.src_col
    }

    #[inline]
    pub fn get_name_id(&self) -> Option<u32> {
        if self.name_id == INVALID_ID { None } else { Some(self.name_id) }
    }

    /// The source id, for a token known not to be a range mapping: without masking out the range
    /// flag, which measurably slows down encoding.
    #[inline]
    pub(crate) fn get_source_id_of_regular(&self) -> Option<u32> {
        debug_assert!(!self.is_range());
        if self.source_id == INVALID_ID { None } else { Some(self.source_id) }
    }

    #[inline]
    pub fn get_source_id(&self) -> Option<u32> {
        if self.source_id == INVALID_ID { None } else { Some(self.source_id & !RANGE_BIT) }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenChunk {
    pub start: u32,
    pub end: u32,
    pub prev_dst_line: u32,
    pub prev_dst_col: u32,
    pub prev_src_line: u32,
    pub prev_src_col: u32,
    pub prev_name_id: u32,
    pub prev_source_id: u32,
}

impl TokenChunk {
    #[expect(clippy::too_many_arguments)]
    pub fn new(
        start: u32,
        end: u32,
        prev_dst_line: u32,
        prev_dst_col: u32,
        prev_src_line: u32,
        prev_src_col: u32,
        prev_name_id: u32,
        prev_source_id: u32,
    ) -> Self {
        Self {
            start,
            end,
            prev_dst_line,
            prev_dst_col,
            prev_src_line,
            prev_src_col,
            prev_name_id,
            prev_source_id,
        }
    }
}

/// The `SourceViewToken` provider extra `source` and `source_content` value.
///
/// Two lifetimes:
/// * `'sm` — the borrow of the [`SourceMap`] reference itself.
/// * `'data` — the underlying string data inside the [`SourceMap`] (the input
///   JSON buffer, for maps parsed via [`SourceMap::from_json_string`]).
#[derive(Debug, Clone, Copy)]
pub struct SourceViewToken<'sm, 'data> {
    pub(crate) token: Token,
    pub(crate) sourcemap: &'sm SourceMap<'data>,
}

impl<'sm, 'data> SourceViewToken<'sm, 'data> {
    pub fn new(token: Token, sourcemap: &'sm SourceMap<'data>) -> Self {
        Self { token, sourcemap }
    }

    pub fn get_dst_line(&self) -> u32 {
        self.token.dst_line
    }

    pub fn get_dst_col(&self) -> u32 {
        self.token.dst_col
    }

    pub fn get_src_line(&self) -> u32 {
        self.token.src_line
    }

    pub fn get_src_col(&self) -> u32 {
        self.token.src_col
    }

    pub fn get_name_id(&self) -> Option<u32> {
        self.token.get_name_id()
    }

    pub fn get_source_id(&self) -> Option<u32> {
        self.token.get_source_id()
    }

    pub fn get_name(&self) -> Option<&'sm str> {
        self.get_name_id().and_then(|id| self.sourcemap.get_name(id))
    }

    pub fn get_source(&self) -> Option<&'sm str> {
        self.get_source_id().and_then(|id| self.sourcemap.get_source(id))
    }

    pub fn get_source_content(&self) -> Option<&'sm str> {
        self.get_source_id().and_then(|id| self.sourcemap.get_source_content(id))
    }

    pub fn get_source_and_content(&self) -> Option<(&'sm str, &'sm str)> {
        self.get_source_id().and_then(|id| self.sourcemap.get_source_and_content(id))
    }

    #[expect(clippy::wrong_self_convention)]
    pub fn to_tuple(&self) -> (Option<&'sm str>, u32, u32, Option<&'sm str>) {
        (self.get_source(), self.get_src_line(), self.get_src_col(), self.get_name())
    }
}
