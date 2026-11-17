//! Ported and modified from <https://github.com/getsentry/rust-sourcemap/blob/9.1.0/src/encoder.rs>

use std::ops::{Deref, DerefMut};

use json_escape_simd::escape_into;

use crate::{JSONSourceMap, SourceMap, Token, token::TokenChunk};

pub fn encode(sourcemap: &SourceMap<'_>) -> JSONSourceMap {
    JSONSourceMap {
        version: 3,
        file: sourcemap.get_file().map(ToString::to_string),
        mappings: {
            let mut mappings = String::with_capacity(estimate_mappings_length(sourcemap));
            serialize_sourcemap_mappings(sourcemap, &mut mappings);
            mappings
        },
        source_root: sourcemap.get_source_root().map(ToString::to_string),
        sources: sourcemap.get_sources().map(|source| source.map(str::to_owned)).collect(),
        sources_content: sourcemap.source_contents.iter().any(Option::is_some).then(|| {
            sourcemap.get_source_contents().map(|content| content.map(str::to_owned)).collect()
        }),
        names: sourcemap.names.iter().map(ToString::to_string).collect(),
        debug_id: sourcemap.get_debug_id().map(ToString::to_string),
        ignore_list: sourcemap.ignore_list.clone(),
        scopes: sourcemap
            .get_encoded_scopes()
            .map(|scopes| scopes.map(|scope| scope.map(str::to_owned)).collect()),
        ranges: sourcemap.get_encoded_ranges().map(|ranges| ranges.map(str::to_owned).collect()),
    }
}

pub fn encode_to_string(sourcemap: &SourceMap<'_>) -> String {
    // Reserve for the escaped strings (see `estimate_escaped_strings_len`) and an
    // estimate of the mappings. Both can be exceeded; serialization reserves more as needed.
    let mut estimated_capacity = 0usize;

    // {"version":3,
    estimated_capacity += 13;

    // Optional "file":"...",
    if let Some(file) = sourcemap.get_file() {
        estimated_capacity += 8 /* "file": */ + file.len() * 6 + 2 /* quotes */ + 1 /* , */;
    }

    // Optional "sourceRoot":"...",
    if let Some(source_root) = sourcemap.get_source_root() {
        estimated_capacity += 14 /* "sourceRoot": */ + source_root.len() * 6 + 2 /* quotes */ + 1 /* , */;
    }

    // Calculate string lengths in a single pass for better cache locality
    let names_count = sourcemap.names.len();
    let sources_count = sourcemap.sources.len();
    // Accumulate total string bytes across all collections
    let mut total_string_bytes = 0usize;

    for name in &sourcemap.names {
        total_string_bytes += name.len();
    }

    for source in &sourcemap.sources {
        match source {
            Some(source) => total_string_bytes += source.len(),
            None => estimated_capacity += 4, // "null"
        }
    }

    // Single pass over source_contents to check existence and accumulate byte lengths
    let (has_source_contents, sc_bytes) =
        sourcemap.source_contents.iter().fold((false, 0usize), |(has_some, bytes), content| {
            match content {
                Some(s) => (true, bytes + s.len()),
                None => (has_some, bytes + 4), // "null"
            }
        });
    total_string_bytes += sc_bytes;
    let sc_count = if has_source_contents { sourcemap.source_contents.len() } else { 0 };

    // Calculate total capacity needed
    estimated_capacity += 9 + 13; // "names":[ + ],"sources":[
    if has_source_contents {
        estimated_capacity += 20; // ],"sourcesContent":[
    }
    estimated_capacity += estimate_escaped_strings_len(total_string_bytes);
    estimated_capacity += 2 * (names_count + sources_count + sc_count); // quotes around each item

    // Commas between array items
    let comma_count = names_count.saturating_sub(1)
        + sources_count.saturating_sub(1)
        + sc_count.saturating_sub(1);
    estimated_capacity += comma_count;

    // Optional ],"ignoreList":[
    if let Some(ignore_list) = &sourcemap.ignore_list {
        estimated_capacity += 16; // ],"ignoreList":[

        let ig_count = ignore_list.len();
        // At most 10 digits per u32, plus commas between items.
        estimated_capacity += 10 * ig_count + ig_count.saturating_sub(1);
    }

    // Optional ],"scopes":[ and ],"ranges":[
    // Encoded scopes and ranges are base64 VLQs and commas, which never need escaping.
    if let Some(scopes) = &sourcemap.scopes {
        estimated_capacity += 12; // ],"scopes":[
        for scope in scopes {
            // Quotes and a comma, or null and a comma.
            estimated_capacity += scope.as_ref().map_or(5, |scope| scope.len() + 3);
        }
    }
    if let Some(ranges) = &sourcemap.ranges {
        estimated_capacity += 12; // ],"ranges":[
        estimated_capacity += ranges.iter().map(|segment| segment.len() + 3).sum::<usize>();
    }

    // ],"mappings":"
    estimated_capacity += 14;
    estimated_capacity += estimate_mappings_length(sourcemap);

    // Optional ,"debugId":<escaped>
    if let Some(debug_id) = sourcemap.get_debug_id() {
        estimated_capacity += 12 /* ,"debugId": */ + debug_id.len() * 6 + 2 /* quotes */;
    }

    // "} (closing quote of mappings + closing brace)
    estimated_capacity += 2;
    let mut contents = PreAllocatedString::new(estimated_capacity);

    contents.push("{\"version\":3,");
    if let Some(file) = sourcemap.get_file() {
        contents.push("\"file\":");
        contents.push_json_str(file);
        contents.push(",");
    }

    if let Some(source_root) = sourcemap.get_source_root() {
        contents.push("\"sourceRoot\":");
        contents.push_json_str(source_root);
        contents.push(",");
    }

    contents.push("\"names\":[");
    // Names and sources are identifiers and paths, short enough to escape directly: skipping
    // the length check of `push_json_str` for each one is measurable on maps with many names.
    contents.push_list(sourcemap.names.iter(), |s, out| out.push_json_str_unchunked(s));

    contents.push("],\"sources\":[");
    contents.push_list(sourcemap.sources.iter(), |source, out| match source {
        Some(source) => out.push_json_str_unchunked(source),
        None => out.push("null"),
    });

    if has_source_contents {
        let source_contents = &sourcemap.source_contents;
        contents.push("],\"sourcesContent\":[");
        contents.push_list(source_contents.iter(), |v, out| match v {
            Some(s) => out.push_json_str(s),
            None => out.push("null"),
        });
    }

    if let Some(ignore_list) = &sourcemap.ignore_list {
        contents.push("],\"ignoreList\":[");
        contents.push_list(ignore_list.iter(), |s, out| out.push(&s.to_string()));
    }

    if let Some(scopes) = &sourcemap.scopes {
        contents.push("],\"scopes\":[");
        contents.push_list(scopes.iter(), |scope, output| match scope {
            Some(scope) => escape_into(scope, output),
            None => output.extend_from_slice(b"null"),
        });
    }

    if let Some(ranges) = &sourcemap.ranges {
        contents.push("],\"ranges\":[");
        contents.push_list(ranges.iter(), escape_into);
    }

    contents.push("],\"mappings\":\"");
    serialize_sourcemap_mappings(sourcemap, &mut contents);
    contents.push("\"");

    if let Some(debug_id) = sourcemap.get_debug_id() {
        contents.push(",\"debugId\":");
        contents.push_json_str(debug_id);
    }

    contents.push("}");

    contents.consume()
}

/// Strings longer than this are escaped in chunks of at most this many bytes, through a
/// scratch buffer (see `PreAllocatedString::push_json_str`).
const ESCAPE_CHUNK_LEN: usize = 16 * 1024;

/// Spare capacity `escape_into` reserves past the end of its destination to escape `len`
/// bytes, whatever the length of the escaped output: its SIMD kernels make full-register
/// speculative stores and may expand each byte to six (`\u00XX`).
const fn escape_into_spare_len(len: usize) -> usize {
    len * 6 + 32 + 3
}

/// Capacity to reserve for the escaped `names`, `sources` and `sourcesContent` strings,
/// excluding their quotes and separators.
fn estimate_escaped_strings_len(total_string_bytes: usize) -> usize {
    // Every byte escaped to `\u00XX`. Always enough, and the smaller estimate for small maps.
    let worst_case = total_string_bytes * 6;
    // Escapes (mostly `\n` and `\"`) add a few percent to source text, about 5% in the perf
    // fixtures; allow an eighth. On top of that, the spare capacity `escape_into` needs past
    // the end for a single call, which chunking caps at `ESCAPE_CHUNK_LEN` bytes of input.
    // That cap is used rather than the longest string's length: tracking the longest string
    // costs more on small maps than the at most ~96 KiB of extra capacity it would save. If
    // escapes run denser than this, the buffer grows like any `String`.
    let typical =
        total_string_bytes + total_string_bytes / 8 + escape_into_spare_len(ESCAPE_CHUNK_LEN);
    worst_case.min(typical)
}

fn estimate_mappings_length(sourcemap: &SourceMap<'_>) -> usize {
    // Twelve bytes per token is a heuristic, not an upper bound. Generated line
    // breaks contribute once across the whole map, regardless of chunk boundaries.
    sourcemap.tokens.len() * 12 + sourcemap.tokens.last().map_or(0, |t| t.dst_line as usize)
}

fn serialize_sourcemap_mappings(sm: &SourceMap<'_>, output: &mut String) {
    if let Some(token_chunks) = sm.token_chunks.as_ref() {
        token_chunks.iter().for_each(|token_chunk| {
            serialize_mappings(&sm.tokens, token_chunk, output);
        })
    } else {
        serialize_mappings(
            &sm.tokens,
            &TokenChunk::new(0, sm.tokens.len() as u32, 0, 0, 0, 0, 0, 0),
            output,
        );
    }
}

// Max length of a single VLQ encoding
const MAX_VLQ_BYTES: usize = 7;

fn serialize_mappings(tokens: &[Token], token_chunk: &TokenChunk, output: &mut String) {
    let TokenChunk {
        start,
        end,
        mut prev_dst_line,
        mut prev_dst_col,
        mut prev_src_line,
        mut prev_src_col,
        mut prev_name_id,
        mut prev_source_id,
    } = *token_chunk;

    let mut need_comma = start != 0;

    for token in &tokens[start as usize..end as usize] {
        // Max length of a single VLQ encoding is 7 bytes. Max number of calls to `encode_vlq` is 5.
        // Also need 1 byte for each line number difference, or 1 byte if no line num difference.
        // Reserve this amount of capacity in `rv` early, so can skip bounds checks in code below.
        // As well as skipping the bounds checks, this also removes a function call to
        // `alloc::raw_vec::RawVec::grow_one` for every byte that's pushed.
        // https://godbolt.org/z/44G8jjss3
        const MAX_TOTAL_VLQ_BYTES: usize = 5 * MAX_VLQ_BYTES;

        let num_line_breaks = token.get_dst_line() - prev_dst_line;
        if num_line_breaks != 0 {
            let required = MAX_TOTAL_VLQ_BYTES + num_line_breaks as usize;
            if output.capacity() - output.len() < required {
                output.reserve(required);
            }
            // Most mapped lines are adjacent. Avoid a bulk fill for a single semicolon.
            // SAFETY: We have reserved sufficient capacity for `num_line_breaks` bytes.
            unsafe {
                if num_line_breaks == 1 {
                    push_byte_unchecked(output, b';');
                } else {
                    push_bytes_unchecked(output, b';', num_line_breaks);
                }
            }
            prev_dst_col = 0;
            prev_dst_line += num_line_breaks;
        } else if need_comma {
            let required = MAX_TOTAL_VLQ_BYTES + 1;
            if output.capacity() - output.len() < required {
                output.reserve(required);
            }
            // SAFETY: We have reserved sufficient capacity for 1 byte
            unsafe { push_byte_unchecked(output, b',') };
        } else {
            // First token of the first chunk: no delimiter is emitted, but the
            // five VLQ fields below still write up to 35 bytes, and the
            // caller's estimate can be tighter than that (~12 bytes/token), so
            // capacity must still be ensured here.
            if output.capacity() - output.len() < MAX_TOTAL_VLQ_BYTES {
                output.reserve(MAX_TOTAL_VLQ_BYTES);
            }
        }

        if let Some(source_id) = token.get_source_id() {
            // The dominant segment shape in real bundler output is 4 or 5
            // single-digit VLQ fields (small deltas). Transform all field
            // deltas up front so that shape can be detected with one test and
            // written with a single 8-byte store, instead of running the
            // digit-at-a-time VLQ loop per field.
            let v0 = vlq_value(token.get_dst_col(), prev_dst_col);
            let v1 = vlq_value(source_id, prev_source_id);
            let v2 = vlq_value(token.get_src_line(), prev_src_line);
            let v3 = vlq_value(token.get_src_col(), prev_src_col);
            prev_dst_col = token.get_dst_col();
            prev_source_id = source_id;
            prev_src_line = token.get_src_line();
            prev_src_col = token.get_src_col();

            if let Some(name_id) = token.get_name_id() {
                let v4 = vlq_value(name_id, prev_name_id);
                prev_name_id = name_id;
                if !try_push_fast_4_or_5_segment(output, [v0, v1, v2, v3, v4]) {
                    // SAFETY: `MAX_TOTAL_VLQ_BYTES` (35) spare capacity was
                    // ensured above — five `encode_vlq` calls need 7 bytes each.
                    unsafe {
                        encode_vlq(output, v0);
                        encode_vlq(output, v1);
                        encode_vlq(output, v2);
                        encode_vlq(output, v3);
                        encode_vlq(output, v4);
                    }
                }
            } else if !try_push_fast_4_or_5_segment(output, [v0, v1, v2, v3]) {
                // SAFETY: same as above, with only four fields.
                unsafe {
                    encode_vlq(output, v0);
                    encode_vlq(output, v1);
                    encode_vlq(output, v2);
                    encode_vlq(output, v3);
                }
            }
        } else {
            // SAFETY: `MAX_TOTAL_VLQ_BYTES` spare capacity was ensured above.
            unsafe { encode_vlq(output, vlq_value(token.get_dst_col(), prev_dst_col)) };
            prev_dst_col = token.get_dst_col();
        }

        need_comma = true;
    }
}

/// Transform the diff `a - b` into its VLQ integer representation: the sign
/// goes in the low bit and the remaining bits are the magnitude (the
/// branchless inverse of `decode_sign` in `decode.rs`).
/// The result encodes to a single base64 char iff it fits the 5 payload bits
/// of one char, i.e. no bit at or above the continuation bit is set
/// (`value & !0x1F == 0`).
#[inline]
fn vlq_value(a: u32, b: u32) -> u64 {
    (u64::from(a.abs_diff(b)) << 1) | u64::from(a < b)
}

/// Fast path for the dominant sourcemap segment shapes: a 4- or 5-field
/// segment whose VLQ values are all single-digit (no continuation bit).
/// Pushes all fields' base64 chars with a single unaligned 8-byte store and
/// one length update, and returns `true`. Returns `false` without writing
/// anything when any field needs more than one char (or, in theory, when
/// `out` lacks 8 bytes of spare capacity — never the case in
/// `serialize_mappings`, which reserves 35 bytes per token), so the caller
/// can fall back to the per-digit `encode_vlq` loop.
#[inline]
fn try_push_fast_4_or_5_segment<const N: usize>(out: &mut String, vals: [u64; N]) -> bool {
    const { assert!(N <= 8) };

    let mut all = 0u64;
    for &v in &vals {
        all |= v;
    }
    // A value with any bit at or above the VLQ continuation bit needs more
    // than one base64 char. This is the u64-wide analogue of the `& 0xE0`
    // test in `decode.rs` — `!0x1F` rather than `0xE0` because these are
    // full VLQ integers, not single decoded base64 bytes.
    if all & !0x1F != 0 {
        return false;
    }

    // The store below always writes 8 bytes (only the first `N` become
    // visible via `set_len`). The caller reserves more than this for the
    // fallback path anyway, so this predictable branch never fails.
    if out.capacity() - out.len() < 8 {
        return false;
    }

    let mut packed = 0u64;
    for (i, &v) in vals.iter().enumerate() {
        // `& 0x1F` keeps the index provably in bounds for the 64-entry table;
        // it is a no-op here since the mask test above established `v < 32`.
        packed |= u64::from(B64_CHARS.0[(v & 0x1F) as usize]) << (i * 8);
    }

    // SAFETY: the capacity check above guarantees 8 spare bytes for the
    // 8-byte store. All bytes in `B64_CHARS` are ASCII, so the buffer stays
    // valid UTF-8.
    unsafe {
        let vec = out.as_mut_vec();
        let len = vec.len();
        let ptr = vec.as_mut_ptr().add(len);
        // `to_le` so the first char lands at the lowest address on any target.
        ptr.cast::<u64>().write_unaligned(packed.to_le());
        vec.set_len(len + N);
    }
    true
}

// Align chars lookup table on 64 so occupies a single cache line
#[repr(align(64))]
struct Aligned64([u8; 64]);

static B64_CHARS: Aligned64 =
    Aligned64(*b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/");

/// Encode a VLQ integer representation (see [`vlq_value`]) and push encoding
/// into `out`. Will push between 1 byte (num = 0) and 7 bytes (num from a
/// diff of -u32::MAX).
///
/// # SAFETY
/// Caller must ensure at least 7 bytes spare capacity in `out`,
/// as this function does not perform any bounds checks.
unsafe fn encode_vlq(out: &mut String, mut num: u64) {
    unsafe {
        // Breaking out of loop early when have reached last char (rather than conditionally adding
        // 32 for last char within the loop) removes 3 instructions from the loop.
        // https://godbolt.org/z/Es4Pavh9j
        // This translates to a 16% speed-up for VLQ encoding.
        // (A packed-u64 variant with a single 8-byte store and one length
        // update was benchmarked at ~25% slower on serialize: it adds ALU work
        // to the dominant single-byte case, and the per-byte length update
        // does not stall in practice.)
        let mut digit;
        loop {
            digit = num & 0b11111;
            num >>= 5;
            if num == 0 {
                break;
            }

            let b = B64_CHARS.0[digit as usize + 32];
            // SAFETY:
            // * This loop can execute a maximum of 7 times, and on last turn will exit before getting here.
            //   Caller promises there are at least 7 bytes spare capacity in `out` at start. We only
            //   push 1 byte on each turn, so guaranteed there is at least 1 byte capacity in `out` here.
            // * All values in `B64_CHARS` lookup table are ASCII bytes.
            push_byte_unchecked(out, b);
        }

        let b = B64_CHARS.0[digit as usize];
        // SAFETY:
        // * The loop above pushes max 6 bytes. Caller promises there are at least 7 bytes spare capacity
        //   in `out` at start. So guaranteed there is at least 1 byte capacity in `out` here.
        // * All values in `B64_CHARS` lookup table are ASCII bytes.
        push_byte_unchecked(out, b);
    }
}

/// Push a byte to `out` without bounds checking.
///
/// # SAFETY
/// * `out` must have at least 1 byte spare capacity.
/// * `b` must be an ASCII byte (i.e. not `>= 128`).
//
// `#[inline(always)]` to ensure that `len` is stored in a register during `encode_vlq`'s loop.
#[expect(clippy::inline_always)]
#[inline(always)]
unsafe fn push_byte_unchecked(out: &mut String, b: u8) {
    unsafe {
        debug_assert!(out.len() < out.capacity());
        debug_assert!(b.is_ascii());

        let out = out.as_mut_vec();
        let len = out.len();
        let ptr = out.as_mut_ptr().add(len);
        ptr.write(b);
        out.set_len(len + 1);
    }
}

/// Push a byte to `out` a number of times without bounds checking.
///
/// # SAFETY
/// * `out` must have at least `repeats` bytes spare capacity.
/// * `b` must be an ASCII byte (i.e. not `>= 128`).
#[inline]
unsafe fn push_bytes_unchecked(out: &mut String, b: u8, repeats: u32) {
    unsafe {
        debug_assert!(out.capacity() - out.len() >= repeats as usize);
        debug_assert!(b.is_ascii());

        let out = out.as_mut_vec();
        let len = out.len();
        let mut ptr = out.as_mut_ptr().add(len);
        for _ in 0..repeats {
            ptr.write(b);
            ptr = ptr.add(1);
        }
        out.set_len(len + repeats as usize);
    }
}

/// A preallocated JSON string buffer that grows as needed.
struct PreAllocatedString {
    buf: String,
    /// Escape output for one chunk of a long string; allocated on first use.
    scratch: Vec<u8>,
}

impl Deref for PreAllocatedString {
    type Target = String;

    fn deref(&self) -> &Self::Target {
        &self.buf
    }
}

impl DerefMut for PreAllocatedString {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.buf
    }
}

impl PreAllocatedString {
    fn new(estimated_capacity: usize) -> Self {
        Self { buf: String::with_capacity(estimated_capacity), scratch: Vec::new() }
    }

    #[inline]
    fn push(&mut self, s: &str) {
        self.buf.push_str(s);
    }

    /// Append `value` as a JSON string literal, quotes included.
    #[inline]
    fn push_json_str(&mut self, value: &str) {
        if value.len() <= ESCAPE_CHUNK_LEN {
            self.push_json_str_unchunked(value);
        } else {
            self.push_json_str_chunked(value);
        }
    }

    /// Like `push_json_str`, but always escapes `value` in one call, so `buf` gets the spare
    /// capacity `escape_into` reserves for all of it. Correct for any string; use it for
    /// strings that are short in practice.
    #[inline]
    fn push_json_str_unchunked(&mut self, value: &str) {
        // SAFETY: `escape_into` appends valid UTF-8.
        escape_into(value, unsafe { self.buf.as_mut_vec() });
    }

    /// `escape_into` reserves six times its input past the end of its destination, however
    /// little of that the escaped output uses. Escaping a long string (typically a
    /// `sourcesContent` entry) straight into `buf` would grow `buf` by that much, so escape it
    /// in bounded chunks through `scratch` instead and copy only the escaped bytes over.
    #[inline(never)]
    fn push_json_str_chunked(&mut self, value: &str) {
        // SAFETY: only `"` and escaped chunks of valid UTF-8 are appended.
        let out = unsafe { self.buf.as_mut_vec() };
        let scratch = &mut self.scratch;
        out.push(b'"');
        let mut rest = value;
        while !rest.is_empty() {
            // JSON escaping maps each char independently, so escaping a string piecewise at
            // char boundaries produces the same bytes as escaping it whole. A char is at most
            // four bytes, so every chunk is non-empty.
            let (chunk, tail) = rest.split_at(rest.floor_char_boundary(ESCAPE_CHUNK_LEN));
            scratch.clear();
            // Pass `&&str` so this call gets its own instance of `escape_into`. Sharing the
            // `&str` instance with `push_json_str` stops LLVM from inlining it there, which
            // costs ~2% on serialize benchmarks made of many short strings.
            #[expect(clippy::needless_borrows_for_generic_args)]
            escape_into(&chunk, scratch);
            // Drop the quotes `escape_into` puts around each chunk.
            out.extend_from_slice(&scratch[1..scratch.len() - 1]);
            rest = tail;
        }
        out.push(b'"');
    }

    #[inline]
    fn push_list<S, I>(&mut self, mut iter: I, encode: impl Fn(S, &mut Self))
    where
        I: Iterator<Item = S>,
    {
        let Some(first) = iter.next() else {
            return;
        };
        encode(first, self);

        for other in iter {
            self.buf.push(',');
            encode(other, self);
        }
    }

    #[inline]
    fn consume(self) -> String {
        self.buf
    }
}

#[cfg(test)]
mod tests {
    use json_escape_simd::escape;

    use super::*;

    #[test]
    fn encode_empty_ignore_list() {
        let mut sm = SourceMap::default();
        sm.set_ignore_list(vec![]);
        assert_eq!(
            sm.to_json_string(),
            r#"{"version":3,"names":[],"sources":[],"ignoreList":[],"mappings":""}"#
        );
    }

    #[test]
    fn encode_ignore_list() {
        for fields in [
            "",
            r#", "ignoreList": []"#,
            r#", "ignoreList": [0]"#,
            r#", "x_google_ignoreList": []"#,
            r#", "x_google_ignoreList": [0]"#,
            r#", "ignoreList": [], "x_google_ignoreList": [0]"#,
        ] {
            let input = format!(r#"{{"version":3,"sources":["a.js"],"mappings":""{fields}}}"#);
            let sm = SourceMap::from_json_string(&input).unwrap();
            assert_eq!(sm.to_json().ignore_list.as_deref(), sm.get_ignore_list());

            let encoded = sm.to_json_string();
            let json: serde_json::Value = serde_json::from_str(&encoded).unwrap();
            assert!(json.get("x_google_ignoreList").is_none());
            assert_eq!(
                json.get("ignoreList"),
                sm.get_ignore_list().map(|list| serde_json::json!(list)).as_ref()
            );
            let decoded = SourceMap::from_json_string(&encoded).unwrap();
            assert_eq!(decoded.get_ignore_list(), sm.get_ignore_list());
        }
    }

    #[test]
    fn encode_roundtrip() {
        let input = r#"{
        "version": 3,
        "sources": ["coolstuff.js"],
        "sourceRoot": "x",
        "names": ["x","alert"],
        "mappings": "AAAA,GAAIA,GAAI,EACR,IAAIA,GAAK,EAAG,CACVC,MAAM",
        "ignoreList": [0]
    }"#;
        let sm = SourceMap::from_json_string(input).unwrap();
        let encoded = sm.to_json_string();
        let sm2 = SourceMap::from_json_string(&encoded).unwrap();

        for (tok1, tok2) in sm.get_tokens().zip(sm2.get_tokens()) {
            assert_eq!(tok1, tok2);
        }

        // spellchecker:off
        let input = r#"{
        "version": 3,
        "file": "index.js",
        "names": [
            "text",
            "text"
        ],
        "sources": [
            "../../hmr.js",
            "../../main.js",
            "../../index.html"
        ],
        "sourcesContent": [
            "export const foo = 'hello'\n\ntext('.hmr', foo)\n\nfunction text(el, text) {\n  document.querySelector(el).textContent = text\n}\n\nimport.meta.hot?.accept((mod) =\u003E {\n  if (mod) {\n    text('.hmr', mod.foo)\n  }\n})\n",
            "import './hmr.js'\n\ntext('.app', 'hello')\n\nfunction text(el, text) {\n  document.querySelector(el).textContent = text\n}\n",
            "\u003Ch1\u003EHMR Full Bundle Mode\u003C/h1\u003E\n\n\u003Cdiv class=\"app\"\u003E\u003C/div\u003E\n\u003Cdiv class=\"hmr\"\u003E\u003C/div\u003E\n\n\u003Cscript type=\"module\" src=\"./main.js\"\u003E\u003C/script\u003E\n"
        ],
        "mappings": ";;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;AAAA,MAAa,MAAM;AAEnBA,OAAK,QAAQ,IAAI;AAEjB,SAASA,OAAK,IAAI,QAAM;AACtB,UAAS,cAAc,GAAG,CAAC,cAAcA;;SAG1B,QAAQ,QAAQ;AAC/B,KAAI,KAAK;AACP,SAAK,QAAQ,IAAI,IAAI;;EAEvB;;;;;;;ACVF,KAAK,QAAQ,QAAQ;AAErB,SAAS,KAAK,IAAI,QAAM;AACtB,UAAS,cAAc,GAAG,CAAC,cAAcC"
    }"#;
        // spellchecker:on
        let sm = SourceMap::from_json_string(input).unwrap();
        let encoded = sm.to_json_string();
        let sm2 = SourceMap::from_json_string(&encoded).unwrap();

        for (tok1, tok2) in sm.get_tokens().zip(sm2.get_tokens()) {
            assert_eq!(tok1, tok2);
        }
    }

    #[test]
    fn encode_escape_string() {
        // '\0' should be escaped.
        let mut sm = SourceMap::new(
            None,
            vec!["name_length_greater_than_16_\0".into()],
            None,
            vec![Some("\0".into())],
            vec![Some("emoji-👀-\0".into())],
            vec![].into_boxed_slice(),
            None,
        );
        sm.set_ignore_list(vec![0]);
        sm.set_debug_id("56431d54-c0a6-451d-8ea2-ba5de5d8ca2e");
        assert_eq!(
            sm.to_json_string(),
            r#"{"version":3,"names":["name_length_greater_than_16_\u0000"],"sources":["\u0000"],"sourcesContent":["emoji-👀-\u0000"],"ignoreList":[0],"mappings":"","debugId":"56431d54-c0a6-451d-8ea2-ba5de5d8ca2e"}"#
        );
    }

    #[test]
    fn vlq_encode_diff() {
        // Most important tests here are that with maximum values, `encode_vlq` pushes maximum of 7 bytes.
        // This invariant is essential to safety of `encode_vlq`.
        #[rustfmt::skip]
    const FIXTURES: &[(u32, u32, &str)] = &[
        (0,           0, "A"),
        (1,           0, "C"),
        (2,           0, "E"),
        (15,          0, "e"),
        (16,          0, "gB"),
        (511,         0, "+f"),
        (512,         0, "ggB"),
        (16_383,      0, "+/f"),
        (16_384,      0, "gggB"),
        (524_287,     0, "+//f"),
        (524_288,     0, "ggggB"),
        (16_777_215,  0, "+///f"),
        (16_777_216,  0, "gggggB"),
        (536_870_911, 0, "+////f"),
        (536_870_912, 0, "ggggggB"),
        (u32::MAX,    0, "+/////H"), // 7 bytes

        (0, 1,           "D"),
        (0, 2,           "F"),
        (0, 15,          "f"),
        (0, 16,          "hB"),
        (0, 511,         "/f"),
        (0, 512,         "hgB"),
        (0, 16_383,      "//f"),
        (0, 16_384,      "hggB"),
        (0, 524_287,     "///f"),
        (0, 524_288,     "hgggB"),
        (0, 16_777_215,  "////f"),
        (0, 16_777_216,  "hggggB"),
        (0, 536_870_911, "/////f"),
        (0, 536_870_912, "hgggggB"),
        (0, u32::MAX,    "//////H"), // 7 bytes
    ];

        for (a, b, res) in FIXTURES.iter().copied() {
            let mut out = String::with_capacity(MAX_VLQ_BYTES);
            // SAFETY: `out` has 7 bytes spare capacity
            unsafe { encode_vlq(&mut out, vlq_value(a, b)) };
            assert_eq!(&out, res);
        }
    }

    #[test]
    fn encode_fast_4_or_5_segment() {
        // Exercises the packed single-store fast path and its boundary with the
        // per-digit slow path: deltas of ±15 are single-digit (fast), ±16 are
        // not (slow), and negative deltas must keep the sign in the VLQ LSB.
        let tokens = vec![
            Token::new(0, 15, 15, 15, Some(0), Some(0)), // all-small, fast (5 fields)
            Token::new(0, 30, 0, 0, Some(0), None),      // negative deltas, fast (4 fields)
            Token::new(0, 46, 16, 16, Some(0), Some(0)), // +16 src deltas, slow
            Token::new(0, 47, 0, 0, Some(0), Some(0)),   // -16 src deltas, slow
            Token::new(1, 1, 1, 1, Some(0), Some(0)),    // after line break, fast
            Token::new(1, 2, 1, 1, None, None),          // no source, dst_col only
        ];
        let sm = SourceMap::new(
            None,
            vec!["a".into()],
            None,
            vec![Some("a.js".into())],
            vec![],
            tokens.into_boxed_slice(),
            None,
        );
        assert_eq!(sm.to_json().mappings, "eAeeA,eAff,gBAgBgBA,CAhBhBA;CACCA,C"); // spellchecker:disable-line
        let encoded = sm.to_json_string();
        let reparsed = SourceMap::from_json_string(&encoded).unwrap();
        assert!(sm.get_tokens().eq(reparsed.get_tokens()));
    }

    #[test]
    fn encode_all_sources_content_null() {
        let sm = SourceMap::new(
            None,
            vec![],
            None,
            vec![Some("a.js".into()), Some("b.js".into())],
            vec![None, None],
            vec![].into_boxed_slice(),
            None,
        );
        let json = sm.to_json_string();
        assert!(
            !json.contains("sourcesContent"),
            "sourcesContent should be omitted when all items are None"
        );

        let json_map = encode(&sm);
        assert!(json_map.sources_content.is_none());

        let sm = SourceMap::new(
            None,
            vec![],
            None,
            vec![Some("a.js".into()), Some("b.js".into())],
            vec![Some("content".into()), None],
            vec![].into_boxed_slice(),
            None,
        );
        let json = sm.to_json_string();
        assert!(
            json.contains("sourcesContent"),
            "sourcesContent should be present when at least one item is Some"
        );
        assert!(
            json.contains(r#""sourcesContent":["content",null]"#),
            "None source_contents should be encoded as raw null, not quoted \"null\""
        );

        let json_map = encode(&sm);
        assert!(json_map.sources_content.is_some());
    }

    #[test]
    fn encode_escape_file_and_source_root() {
        let sm = SourceMap::new(
            Some("file\0name.js".into()),
            vec![],
            Some("root\0path".into()),
            vec![],
            vec![],
            vec![].into_boxed_slice(),
            None,
        );
        let json = sm.to_json_string();
        assert!(
            json.contains(r#""file":"file\u0000name.js""#),
            "file field should have \\0 escaped: {json}"
        );
        assert!(
            json.contains(r#""sourceRoot":"root\u0000path""#),
            "sourceRoot field should have \\0 escaped: {json}"
        );
        // Verify the output is valid JSON by round-tripping
        SourceMap::from_json_string(&json).unwrap();
    }

    #[test]
    fn encode_escape_debug_id() {
        let mut sm = SourceMap::default();
        // A debug_id containing JSON-special characters must be escaped, otherwise
        // the output is malformed JSON.
        sm.set_debug_id("id-with-\"quote\"-and-\\backslash");
        let json = sm.to_json_string();
        // Round-trip must succeed (would fail if the quote isn't escaped).
        let roundtripped = SourceMap::from_json_string(&json).unwrap();
        assert_eq!(roundtripped.get_debug_id(), Some("id-with-\"quote\"-and-\\backslash"));
    }

    #[test]
    fn encode_reserves_when_estimate_is_tight() {
        // `to_json` pre-sizes the mappings buffer at ~12 bytes/token. Several
        // tokens on the *same* generated line with large deltas each need more
        // than that, forcing the in-loop `reserve` (comma branch) to run.
        // Odd-indexed tokens carry no name id so the source-without-name
        // serialization branch is exercised too.
        let tokens: Vec<Token> = (0..32u32)
            .map(|i| {
                let name = if i % 2 == 0 { Some(0) } else { None };
                let source_position = (i % 2) * 536_870_912;
                Token::new(0, i * 100_000_000, source_position, source_position, Some(0), name)
            })
            .collect();
        let sm = SourceMap::new(
            None,
            vec!["n".into()],
            None,
            vec![Some("a.js".into())],
            vec![],
            tokens.into_boxed_slice(),
            None,
        );

        // Both encoders must round-trip the same tokens despite the realloc.
        let encoded = sm.to_json_string();
        let reparsed = SourceMap::from_json_string(&encoded).unwrap();
        assert!(sm.get_tokens().eq(reparsed.get_tokens()));
        let reparsed = SourceMap::from_json(sm.to_json()).unwrap();
        assert!(sm.get_tokens().eq(reparsed.get_tokens()));
    }

    #[test]
    fn encode_first_token_with_max_deltas() {
        // The first token of the first chunk emits no `;`/`,` delimiter, so it
        // must still trigger the per-token capacity check: its fields alone
        // can need up to 35 bytes while `to_json`'s estimate reserves ~12 per
        // token. src_line/src_col are unbounded by any array length.
        let sm = SourceMap::new(
            None,
            vec![],
            None,
            vec![Some("a.js".into())],
            vec![],
            vec![Token::new(0, 536_870_912, 536_870_912, 536_870_912, Some(0), None)]
                .into_boxed_slice(),
            None,
        );
        let json = sm.to_json();
        assert_eq!(json.mappings, "ggggggBAggggggBggggggB");
        let json_string = sm.to_json_string();
        let reparsed = SourceMap::from_json_string(&json_string).unwrap();
        assert!(sm.get_tokens().eq(reparsed.get_tokens()));
    }

    #[test]
    fn encode_multiline_reserves_on_line_breaks() {
        // Tokens spread across many generated lines drive the semicolon
        // (line-break) reserve branch with a tight `to_json` estimate.
        let tokens: Vec<Token> = (0..8u32)
            .map(|i| Token::new(i * 3, 50_000, 50_000, 50_000, Some(0), Some(0)))
            .collect();
        let sm = SourceMap::new(
            None,
            vec!["name".into()],
            None,
            vec![Some("a.js".into())],
            vec![],
            tokens.into_boxed_slice(),
            None,
        );
        let reparsed = SourceMap::from_json(sm.to_json()).unwrap();
        assert!(sm.get_tokens().eq(reparsed.get_tokens()));
    }

    #[test]
    fn encode_tokens_without_source() {
        // Generated-column-only mappings (no source id) skip the source/name
        // VLQ fields entirely — the `source_id == None` serialization branch.
        let sm = SourceMap::new(
            None,
            vec![],
            None,
            vec![],
            vec![],
            vec![Token::new(0, 0, 0, 0, None, None), Token::new(0, 4, 0, 0, None, None)]
                .into_boxed_slice(),
            None,
        );
        let encoded = sm.to_json_string();
        let reparsed = SourceMap::from_json_string(&encoded).unwrap();
        assert!(sm.get_tokens().eq(reparsed.get_tokens()));
        assert!(reparsed.get_tokens().all(|token| token.get_source_id().is_none()));
    }

    fn source_content_map(content: &str) -> SourceMap<'_> {
        SourceMap::new(
            None,
            vec![],
            None,
            vec![Some("a.js".into())],
            vec![Some(content.into())],
            vec![].into_boxed_slice(),
            None,
        )
    }

    /// Long strings are escaped in chunks; the result must be byte-identical to
    /// escaping the whole string at once.
    fn assert_escapes_like_unchunked(content: &str) {
        let json = source_content_map(content).to_json_string();
        let expected = format!("\"sourcesContent\":[{}]", escape(content));
        assert!(json.contains(&expected), "content of {} bytes escaped differently", content.len());
        let reparsed = SourceMap::from_json_string(&json).unwrap();
        assert_eq!(reparsed.get_source_content(0), Some(content));
    }

    #[test]
    fn encode_long_source_content_at_chunk_boundaries() {
        // Either side of the chunking threshold.
        assert_escapes_like_unchunked(&"x".repeat(ESCAPE_CHUNK_LEN));
        assert_escapes_like_unchunked(&"x".repeat(ESCAPE_CHUNK_LEN + 1));

        // A multi-byte char or an escape straddling or touching the first chunk boundary.
        for (pad, ch) in [
            (1, "é"),
            (1, "中"),
            (2, "中"),
            (1, "👀"),
            (2, "👀"),
            (3, "👀"),
            (0, "\""),
            (1, "\""),
            (1, "\\"),
            (1, "\n"),
            (1, "\u{1}"),
            (1, "\u{2028}"),
        ] {
            let mut content = "x".repeat(ESCAPE_CHUNK_LEN - pad);
            content.push_str(ch);
            content.push_str(&"y".repeat(ESCAPE_CHUNK_LEN));
            assert_escapes_like_unchunked(&content);
        }

        // Mixed 1- to 4-byte chars and escapes across several chunks; each prefix
        // shifts where the boundaries land.
        for prefix in ["", "x", "xx", "xxx"] {
            let mut content = String::from(prefix);
            while content.len() < 3 * ESCAPE_CHUNK_LEN + 7 {
                content.push_str("ab\"c\\d\n\té中👀\u{1}\u{7f}\u{2028}");
            }
            assert_escapes_like_unchunked(&content);
        }

        // Escape-dense content outgrows the typical-case estimate and must still
        // serialize correctly once the buffer grows.
        assert_escapes_like_unchunked(&"\u{1}\"".repeat(2 * ESCAPE_CHUNK_LEN + 3));
    }

    #[test]
    fn encode_long_source_content_capacity_stays_near_length() {
        // ~1 MiB of ordinary source text (~6% of its bytes escaped).
        let content = "  if (value) {\n    return compute(value, 'key');\n  }\n".repeat(20_000);
        let mut names = vec![];
        let mut sources = vec![];
        let mut source_contents = vec![];
        for i in 0..4 {
            names.push(format!("name{i}").into());
            sources.push(Some(format!("src/file{i}.js").into()));
            source_contents.push(Some(content.as_str().into()));
        }
        let sm = SourceMap::new(
            None,
            names,
            None,
            sources,
            source_contents,
            vec![].into_boxed_slice(),
            None,
        );
        let json = sm.to_json_string();
        // Reserving the worst case (6x the string bytes) would leave ~5x the length unused.
        assert!(
            json.capacity() < json.len() + json.len() / 4,
            "capacity {} for length {}",
            json.capacity(),
            json.len()
        );
        let reparsed = SourceMap::from_json_string(&json).unwrap();
        assert!(reparsed.get_source_contents().all(|c| c == Some(content.as_str())));
    }
}
