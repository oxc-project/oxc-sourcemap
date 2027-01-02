//! Measures the costs and the precision of range mappings on the source maps that
//! `benches/range_mappings/prepare.mjs` writes.
//!
//! ```sh
//! cargo run --release --example range_mappings -- <scenario-dir>...
//! ```
//!
//! For each scenario directory, prints a table of each `output.<mode>.map` (and of
//! `output.range.map` without its `rangeMappings`): its mappings, the heap its decoded
//! [`SourceMap`] keeps, and the median time to decode and encode it. When the directory has
//! `minified.map`, also composes it with each map and reports the time and how many mappings
//! resolve to the same original position as through `output.hires.map`, which has a mapping per
//! character. When it has `trace-mapping.json`, also compares range-aware lookups in
//! `output.range.map` with those of `@jridgewell/trace-mapping`.

#![expect(clippy::print_stdout)]

use std::{
    alloc::{GlobalAlloc, Layout, System},
    fs,
    hint::black_box,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use oxc_sourcemap::{SourceMap, Token};

/// Counts the live heap bytes, to measure the heap a decoded map keeps.
struct CountingAllocator;

static LIVE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        LIVE.fetch_add(new_size, Ordering::Relaxed);
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// The median time of `f`, run until about half a second has passed (at least 5 and at most 101
/// times).
fn median_time<T>(mut f: impl FnMut() -> T) -> Duration {
    black_box(f());
    let mut times = Vec::new();
    let start = Instant::now();
    while times.len() < 5 || (times.len() < 101 && start.elapsed() < Duration::from_millis(500)) {
        let run = Instant::now();
        black_box(f());
        times.push(run.elapsed());
    }
    times.sort();
    times[times.len() / 2]
}

fn format_time(time: Duration) -> String {
    let micros = time.as_secs_f64() * 1e6;
    if micros >= 1000.0 { format!("{:.2} ms", micros / 1000.0) } else { format!("{micros:.1} µs") }
}

fn format_bytes(bytes: usize) -> String {
    format!("{:.1} KiB", bytes as f64 / 1024.0)
}

/// `json` without its `rangeMappings` field, as a consumer that ignores it reads it.
fn without_range_mappings(json: &str) -> String {
    let mut value: serde_json::Value = serde_json::from_str(json).unwrap();
    value.as_object_mut().unwrap().remove("rangeMappings");
    value.to_string()
}

/// The generated position, source and original position of each token.
fn positions(map: &SourceMap<'_>) -> Vec<(u32, u32, Option<u32>, u32, u32)> {
    map.get_tokens()
        .map(|t| {
            (
                t.get_dst_line(),
                t.get_dst_col(),
                t.get_source_id(),
                t.get_src_line(),
                t.get_src_col(),
            )
        })
        .collect()
}

fn report(dir: &Path) {
    println!("### {}\n", dir.display());
    let read = |name: &str| fs::read_to_string(dir.join(name)).ok();
    let range_json = read("output.range.map").expect("output.range.map");
    let mut variants: Vec<(String, String)> = ["lowres", "boundary", "hires", "range"]
        .into_iter()
        .filter_map(|mode| Some((mode.to_owned(), read(&format!("output.{mode}.map"))?)))
        .collect();
    // The ground truth, when the directory has it.
    let hires_json = read("output.hires.map");
    variants.push(("range, ignored".to_owned(), without_range_mappings(&range_json)));

    let minified = read("minified.map");
    let minified = minified.as_deref().map(|json| SourceMap::from_json_string(json).unwrap());
    let expected = minified.as_ref().zip(hires_json.as_deref()).map(|(minified, hires)| {
        positions(&minified.clone().compose(SourceMap::from_json_string(hires).unwrap()))
    });

    println!(
        "| map | mappings | range mappings | token heap | total heap | decode | encode | compose | same as hires |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    for (name, json) in &variants {
        let live = LIVE.load(Ordering::Relaxed);
        let map = SourceMap::from_json_string(json).unwrap();
        let heap = LIVE.load(Ordering::Relaxed) - live;
        let decode = median_time(|| SourceMap::from_json_string(json).unwrap());
        let encode = median_time(|| map.to_json_string());
        let ranges = map.get_tokens().filter(Token::is_range).count();
        let compose = minified.as_ref().map_or("-".to_owned(), |minified| {
            format_time(median_time(|| minified.clone().compose(map.clone())))
        });
        let same = match (&minified, &expected) {
            (Some(minified), Some(expected)) => {
                let composed = positions(&minified.clone().compose(map.clone()));
                let same = composed.iter().zip(expected).filter(|(a, b)| a == b).count();
                format!("{:.1}%", same as f64 * 100.0 / expected.len() as f64)
            }
            _ => "-".to_owned(),
        };
        println!(
            "| {name} | {} | {ranges} | {} | {} | {} | {} | {compose} | {same} |",
            map.get_tokens().len(),
            format_bytes(map.get_tokens().len() * size_of::<Token>()),
            format_bytes(heap),
            format_time(decode),
            format_time(encode),
        );
    }
    if let (Some(minified), Some(hires)) = (&minified, hires_json.as_deref()) {
        println!(
            "\n`minified.map` has {} mappings; composing with `output.hires.map` takes {}.",
            minified.get_tokens().len(),
            format_time(median_time(|| minified
                .clone()
                .compose(SourceMap::from_json_string(hires).unwrap())))
        );
    }

    if let Some(lookups) = read("trace-mapping.json") {
        let lookups: Vec<(u32, u32, Option<u32>, Option<u32>)> =
            serde_json::from_str(&lookups).unwrap();
        let map = SourceMap::from_json_string(&range_json).unwrap();
        let mut cursor = map.lookup_cursor();
        let oxc: Vec<_> = lookups
            .iter()
            .map(|&(line, col, ..)| {
                cursor
                    .lookup_mapping(line, col)
                    .filter(|t| t.get_source_id().is_some())
                    .map(|t| (t.get_src_line(), t.get_src_col()))
            })
            .collect();
        let differ: Vec<_> = lookups
            .iter()
            .zip(&oxc)
            .filter(|((_, _, line, col), oxc)| line.zip(*col) != **oxc)
            .collect();
        // Lookups on a later line than their range mapping's, where the proposal's open question
        // about the original column applies (tc39/ecma426#297).
        let later_line = differ
            .iter()
            .filter(|((line, col, ..), _)| {
                let mut cursor = map.lookup_cursor();
                cursor.lookup_token(*line, *col).is_none()
                    && cursor.lookup_mapping(*line, *col).is_some()
            })
            .count();
        // At each sampled character (where the per-character map has a mapping exactly), the
        // per-character map gives the ground truth.
        let agreement = hires_json.as_deref().map_or(String::new(), |hires| {
            let hires = SourceMap::from_json_string(hires).unwrap();
            let mut hires_cursor = hires.lookup_cursor();
            let (mut characters, mut agree) = (0, 0);
            for (&(line, col, ..), oxc) in lookups.iter().zip(&oxc) {
                let Some(token) = hires_cursor.lookup_token(line, col) else { continue };
                if token.get_dst_col() != col || token.get_source_id().is_none() {
                    continue;
                }
                characters += 1;
                agree += usize::from(*oxc == Some((token.get_src_line(), token.get_src_col())));
            }
            format!("{agree} of the {characters} at a character agree with `output.hires.map`; ")
        });
        let time = median_time(|| {
            let mut cursor = map.lookup_cursor();
            lookups.iter().filter_map(|&(line, col, ..)| cursor.lookup_mapping(line, col)).count()
        });
        println!(
            "\n{} sampled lookups in `output.range.map`: {agreement}{} differ from `@jridgewell/trace-mapping`, {later_line} of them on a later line than their range mapping. All lookups take {}.",
            lookups.len(),
            differ.len(),
            format_time(time),
        );
        for ((line, col, src_line, src_col), oxc) in differ.iter().take(3) {
            println!("  - at {line}:{col}: trace-mapping {src_line:?}:{src_col:?}, oxc {oxc:?}");
        }
    }
    println!();
}

fn main() {
    let dirs: Vec<String> = std::env::args().skip(1).collect();
    assert!(
        !dirs.is_empty(),
        "usage: cargo run --release --example range_mappings -- <scenario-dir>..."
    );
    for dir in dirs {
        report(Path::new(&dir));
    }
}
