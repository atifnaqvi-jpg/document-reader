//! D22 STAGE 2 PROBE — diagnostic only.
//!
//! Stage 1 measured recognition on the user's real document and it succeeded. This stage asks the
//! next question and nothing else: does that recognised text survive the shipped parser, reach
//! FTS5, and come back from the query the user typed?
//!
//! Every step calls the shipped function. Nothing here is reimplemented, so a pass is evidence
//! about the product and not about this file.

use std::path::Path;

use document_reader_lib::db::{search, Db};
use document_reader_lib::ocr::{parse_tsv, words_to_text, MIN_CONFIDENCE};

#[test]
fn d22_stage2_recognised_text_reaches_fts_and_answers_the_query() {
    let tsv_path =
        std::env::var("D22_TSV").unwrap_or_else(|_| "/tmp/d22tsv/user_document.tsv".into());
    let query = std::env::var("D22_QUERY").unwrap_or_else(|_| "Extended".to_string());

    // Stage 1's output is a local artifact, not a fixture: it is the engine's own bytes for the
    // user's document. On a clean checkout — and on every CI runner — it does not exist, and
    // panicking here failed the whole Windows job while telling nobody anything about the product.
    // The probe reports itself instead. This is a diagnostic, not a gate: the shipped behaviour it
    // checks is already covered by `ocr_gates` and `d22_app_path` on real fixtures.
    let Ok(tsv) = std::fs::read_to_string(Path::new(&tsv_path)) else {
        eprintln!(
            "D22S2_SKIPPED: no stage-1 TSV at {tsv_path}; \
             run d22_probe with D22_DUMP_TSV first to produce it"
        );
        return;
    };
    println!("D22S2 tsv_bytes={} ", tsv.len());

    // 1. The shipped parser, on the real engine output.
    let words = parse_tsv(&tsv);
    println!("D22S2 parsed_words={}", words.len());

    // 2. The shipped confidence floor.
    let kept: Vec<_> = words
        .iter()
        .filter(|w| w.confidence >= MIN_CONFIDENCE)
        .collect();
    println!(
        "D22S2 words_at_or_above_floor={} (floor {})",
        kept.len(),
        MIN_CONFIDENCE
    );
    let mentions = kept
        .iter()
        .filter(|w| w.text.to_lowercase().contains(&query.to_lowercase()))
        .count();
    println!("D22S2 kept_words_containing_{query}={mentions}");

    // 3. The joined page text the index would store.
    let text = words_to_text(&words).expect("words above the floor exist");
    println!("D22S2 joined_text_chars={}", text.chars().count());
    println!(
        "D22S2 joined_text_contains_query={}",
        text.to_lowercase().contains(&query.to_lowercase())
    );

    // 4. The real write path into a real schema, then the real query.
    let db = Db::open_in_memory().expect("schema");
    let written = db
        .with(|connection| search::insert_pages(connection, "doc-d22", &[(0u32, text.clone())]))
        .expect("insert");
    println!("D22S2 rows_inserted={written}");

    let hits = db
        .with(|connection| search::query(connection, &query, 10))
        .expect("query");
    println!("D22S2 hits_for_{query}={}", hits.len());
    for hit in &hits {
        println!(
            "D22S2   hit doc={} page={} snippet={}",
            hit.document_id, hit.page, hit.snippet
        );
    }

    // The one assertion: the path from real engine output to a real search hit is intact.
    assert!(
        !hits.is_empty(),
        "the user's own word must be findable once the engine has read the page"
    );
}
