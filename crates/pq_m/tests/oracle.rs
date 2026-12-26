mod common;

/// Results of the real mashup engine (oracle/m_cases.py). MAX_BAD only goes down.
/// (corpus file, allowed differences). m_cases: exact decimals (2), error message localization, ISO-like leftovers; m_examples: Hijri (2), FileTime exact ticks (2), Table.Join order
/// m_tipos (oracle/m/14_inferencia_tipos.txt, notes/13, 21): 59 left, all .NET date quirks (year 234 from "1.234", a bare "12" as datetime, d/M two-digit years, ISO with offset to datetime)
const FILES: &[(&str, usize)] = &[("/w/corpus/eval/m_cases.json", 5), ("/w/corpus/eval/m_examples.json", 5), ("/w/corpus/eval/m_tipos.json", 59)];

#[test]
fn m_matches_engine() {
    for (path, max) in FILES {
        common::check(path, *max, None);
    }
}
