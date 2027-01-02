use crate::{SourceMap, Token};

/// Lookups through a cursor mostly move forward along a line, so a lookup scans this many tokens
/// from the previous result before it falls back to binary search.
const FORWARD_SCAN: usize = 8;

/// A stateful cursor for many token lookups in one [`SourceMap`].
///
/// Created by [`SourceMap::lookup_cursor`]. It owns the map's lookup table and remembers the
/// line and token index of its previous result. When the next query is on the same line and every
/// token before that index is before the queried column, the search starts there: a short forward
/// scan, then a binary search over the rest of the line. Otherwise it searches the whole line.
/// This makes runs of mostly-forward queries, such as tracing every token of one map through
/// another when composing sourcemaps, cheaper than independent lookups.
///
/// The previous result only changes where the search starts, never its answer:
/// [`lookup_token`](Self::lookup_token) and [`lookup_token_approx`](Self::lookup_token_approx)
/// return exactly what [`SourceMap::lookup_token`] and [`SourceMap::lookup_token_approx`]
/// return for the same map, in any query order, as long as each line's tokens are sorted by
/// generated column.
///
/// Like those lookups, the cursor assumes that order. Maps with unsorted segments on a line are
/// not supported: the cursor's results for them are unspecified and can differ from the
/// stateless lookups.
///
/// ```
/// use oxc_sourcemap::SourceMapBuilder;
///
/// let mut builder = SourceMapBuilder::default();
/// let source = builder.add_source_and_content("a.js", "");
/// builder.add_token(0, 2, 0, 0, Some(source), None);
/// builder.add_token(0, 6, 0, 4, Some(source), None);
/// let map = builder.into_sourcemap();
///
/// let mut cursor = map.lookup_cursor();
/// // Clamps to the line's first token.
/// assert_eq!(cursor.lookup_token_approx(0, 0).map(|t| t.get_dst_col()), Some(2));
/// // The last token before the column.
/// assert_eq!(cursor.lookup_token_approx(0, 5).map(|t| t.get_dst_col()), Some(2));
/// assert_eq!(cursor.lookup_token_approx(0, 9).map(|t| t.get_dst_col()), Some(6));
/// // The exact lookup does not clamp.
/// assert_eq!(cursor.lookup_token(0, 0), None);
/// ```
#[derive(Debug, Clone)]
pub struct LookupCursor<'a> {
    lines: Vec<&'a [Token]>,
    /// All tokens, to find a range mapping that started on an earlier line.
    tokens: &'a [Token],
    /// Whether any token is a range mapping. Maps without range mappings skip the search for one
    /// on an earlier line.
    has_ranges: bool,
    /// The line and token index of the previous result.
    prev: Option<(u32, usize)>,
}

impl<'a> LookupCursor<'a> {
    pub(crate) fn new(map: &'a SourceMap<'_>) -> Self {
        Self {
            lines: map.generate_lookup_table(),
            tokens: &map.tokens,
            has_ranges: map.has_range_mappings,
            prev: None,
        }
    }

    /// Lookup the mapping of a generated position, honoring range mappings
    /// ([Range Mappings proposal](https://github.com/tc39/ecma426/blob/main/proposals/range-mappings.md)).
    ///
    /// Finds the token that [`lookup_token`](Self::lookup_token) finds and, if there is none on
    /// the line, a range mapping that started on an earlier line and covers the position. Returns
    /// that token moved to `(line, col)`, with the original position that the range maps the
    /// position to (see [`Token::src_position_at`]). Without range mappings, the result is the
    /// token from `lookup_token`, moved to `(line, col)`.
    pub fn lookup_mapping(&mut self, line: u32, col: u32) -> Option<Token> {
        let token = match self.lookup_token(line, col) {
            Some(token) => token,
            None if self.has_ranges => {
                // The last token before the line, if it is a range mapping, covers every position
                // up to the line's first token.
                let line_start = self.tokens.partition_point(|token| token.dst_line < line);
                *self.tokens[..line_start].last().filter(|token| token.is_range())?
            }
            None => return None,
        };
        Some(token.moved_to(line, col))
    }

    /// Lookup a token by line and column, like [`SourceMap::lookup_token`].
    ///
    /// Returns the first token at `col` if there is one, else the last token before it. Returns
    /// `None` when `col` is before the line's first token, or the line is empty or missing.
    #[inline]
    pub fn lookup_token(&mut self, line: u32, col: u32) -> Option<Token> {
        let (tokens, next) = self.first_at_or_after(line, col)?;
        let index = if tokens.get(next).is_some_and(|token| token.dst_col == col) {
            next
        } else {
            next.checked_sub(1)?
        };
        self.remember(line, tokens, index)
    }

    /// Lookup a token by line and column, like [`SourceMap::lookup_token_approx`].
    ///
    /// Returns the first token at `col` if there is one, else the last token before it, clamped
    /// to the line's first token. Returns `None` when the line is empty or missing.
    #[inline]
    pub fn lookup_token_approx(&mut self, line: u32, col: u32) -> Option<Token> {
        let (tokens, next) = self.first_at_or_after(line, col)?;
        let index = if tokens.get(next).is_some_and(|token| token.dst_col == col) {
            next
        } else {
            next.saturating_sub(1)
        };
        self.remember(line, tokens, index)
    }

    /// Returns `line`'s tokens and the index of the first token at or after `col`.
    #[inline]
    fn first_at_or_after(&self, line: u32, col: u32) -> Option<(&'a [Token], usize)> {
        let tokens = *self.lines.get(line as usize)?;
        // The search may start at the previous result only when every token before it is before
        // `col`, so a previous result never changes the answer.
        let mut next = match self.prev {
            Some((prev_line, index))
                if prev_line == line && (index == 0 || tokens[index - 1].dst_col < col) =>
            {
                index
            }
            _ => 0,
        };
        // Bound the scan so distant jumps cannot turn a lookup into a linear search.
        let end = tokens.len().min(next + FORWARD_SCAN);
        while next < end && tokens[next].dst_col < col {
            next += 1;
        }
        if next == end {
            next += tokens[next..].partition_point(|token| token.dst_col < col);
        }
        Some((tokens, next))
    }

    /// Returns the token at `index`, remembering it as the previous result. An empty line has no
    /// token.
    #[inline]
    fn remember(&mut self, line: u32, tokens: &[Token], index: usize) -> Option<Token> {
        let token = *tokens.get(index)?;
        self.prev = Some((line, index));
        Some(token)
    }
}
