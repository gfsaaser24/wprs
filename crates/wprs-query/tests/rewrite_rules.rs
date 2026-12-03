//! Generated rules must equal the `rewrite_rules` option PHP stored after
//! flushing each permalink variant (tests/rules/*.tsv, captured from the
//! reference with harness/php/variant.php).
use wprs_query::rewrite::Rewrite;

fn check(name: &str, structure: &str, category_base: &str, tag_base: &str) {
    let path = format!("{}/tests/rules/{name}.tsv", env!("CARGO_MANIFEST_DIR"));
    let expected: Vec<(String, String)> = std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| {
            let (k, v) = l.split_once('\t').unwrap();
            (k.to_string(), v.to_string())
        })
        .collect();
    let rules = Rewrite::new(structure, category_base, tag_base, 0, true).rewrite_rules();
    for (i, (got, want)) in rules.0.iter().zip(&expected).enumerate() {
        assert_eq!(got, want, "{name}: rule {i}");
    }
    assert_eq!(rules.0.len(), expected.len(), "{name}: rule count");
}

#[test]
fn postname() {
    check("postname", "/%postname%/", "", "");
}
#[test]
fn day_name() {
    check("day-name", "/%year%/%monthnum%/%day%/%postname%/", "", "");
}
#[test]
fn month_name() {
    check("month-name", "/%year%/%monthnum%/%postname%/", "", "");
}
#[test]
fn numeric() {
    check("numeric", "/archives/%post_id%", "", "");
}
#[test]
fn custom() {
    check("custom", "/blog/%category%/%postname%/", "topics", "labels");
}
