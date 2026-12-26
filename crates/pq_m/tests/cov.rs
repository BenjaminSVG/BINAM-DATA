mod common;

/// Coverage batch (oracle/m_cov.txt -> corpus/eval/m_cov.json, python oracle/m_cases.py cov): lazy database and cloud sources, Cube.*,
/// spatial text, Diagnostics.*, ... measured on the real engine. MAX_BAD only goes down.
const MAX_BAD: usize = 4; // options of AzureStorage.Blobs, GoogleAnalytics.Accounts and AdobeAnalytics.Cubes are not validated (their valid names were not measured)

#[test]
fn cov_matches_engine() {
    common::check("/w/corpus/eval/m_cov.json", MAX_BAD, None);
}
