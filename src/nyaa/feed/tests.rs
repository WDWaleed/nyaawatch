use super::*;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn feed(items: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><rss xmlns:nyaa=\"https://nyaa.si/xmlns/nyaa\" version=\"2.0\"><channel><title>t</title>{items}</channel></rss>"
    )
}

fn item(title: &str, hash: &str) -> String {
    format!(
        "<item><title>{title}</title><link>https://nyaa.si/download/1.torrent</link><guid isPermaLink=\"true\">https://nyaa.si/view/1</guid><pubDate>Wed, 16 Dec 2026 15:59:26 -0000</pubDate><nyaa:seeders>5</nyaa:seeders><nyaa:infoHash>{hash}</nyaa:infoHash><nyaa:size>1.5 GiB</nyaa:size><nyaa:trusted>No</nyaa:trusted></item>"
    )
}

const HASH: &str = "d6f4a3fb1048eb4c2009f019bae1d8ba53cc8427";

#[test]
fn the_real_sample_feed_has_ten_complete_releases() {
    let releases = parse_feed(&fixture("nyaa_rss_sample.xml")).unwrap();
    assert_eq!(releases.len(), 10);
    for r in &releases {
        assert!(!r.title.is_empty());
        assert_eq!(r.info_hash.len(), 40);
        assert!(
            r.info_hash
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert!(
            r.torrent_url.starts_with("https://nyaa.si/download/")
                && r.torrent_url.ends_with(".torrent")
        );
        assert!(r.view_url.starts_with("https://nyaa.si/view/"));
        assert!(r.size_bytes > 0 && r.published_at > 1_700_000_000);
    }
}

#[test]
fn one_item_is_read_field_by_field() {
    let releases = parse_feed(&fixture("nyaa_rss_sample.xml")).unwrap();
    let judas = releases
        .iter()
        .find(|r| r.view_url.ends_with("/2198083"))
        .unwrap();
    assert_eq!(
        judas.title,
        "[Judas] Tensei shitara Ken deshita (Reincarnated as a Sword) - S02E12 [1080p][HEVC x265 10bit][Eng-Subs] (Weekly)"
    );
    assert_eq!(
        judas.torrent_url,
        "https://nyaa.si/download/2198083.torrent"
    );
    assert_eq!(judas.info_hash, HASH);
    assert_eq!(judas.seeders, 218);
    assert!(!judas.trusted);
    let expected = DateTime::parse_from_rfc3339("2026-12-16T15:59:26Z")
        .unwrap()
        .timestamp();
    assert_eq!(judas.published_at, expected);
}

#[test]
fn sizes_and_trust_come_from_the_feed_and_non_latin_titles_survive() {
    let releases = parse_feed(&fixture("nyaa_rss_sample.xml")).unwrap();
    let batch = &releases[0];
    assert!(batch.title.contains("转生就是剑"), "{}", batch.title);
    assert_eq!(
        batch.size_bytes,
        (4.8f64 * 1024.0 * 1024.0 * 1024.0).round() as u64
    );
    let trusted: Vec<&str> = releases
        .iter()
        .filter(|r| r.trusted)
        .map(|r| r.title.split(']').next().unwrap())
        .collect();
    assert_eq!(trusted, vec!["[SubsPlease", "[Erai-raws"]);
}

#[test]
fn the_tags_sample_has_every_spelling() {
    let releases = parse_feed(&fixture("nyaa_rss_tags.xml")).unwrap();
    assert_eq!(releases.len(), 8);
    let titles: Vec<&str> = releases.iter().map(|r| r.title.as_str()).collect();
    for needle in [
        "[Dual-Audio]",
        "Dual Audio, Multi Subs",
        "Multi-Subs",
        "[MultiSub]",
        "MULTi",
    ] {
        assert!(
            titles.iter().any(|t| t.contains(needle)),
            "{needle} in {titles:?}"
        );
    }
}

#[test]
fn entities_cdata_and_character_references_are_resolved() {
    let xml = feed(&format!(
        "{}{}{}",
        item(
            "Fate &amp; Zero &lt;1080p&gt; &quot;x&quot; &apos;y&apos;",
            HASH
        ),
        item("<![CDATA[Raw & <tags>]]>", HASH),
        item("&#x4E2D;&#25991; &#38; more", HASH)
    ));
    let releases = parse_feed(&xml).unwrap();
    assert_eq!(releases[0].title, "Fate & Zero <1080p> \"x\" 'y'");
    assert_eq!(releases[1].title, "Raw & <tags>");
    assert_eq!(releases[2].title, "中文 & more");
}

#[test]
fn sizes_parse_in_binary_units() {
    assert_eq!(parse_size("1 KiB"), Some(1024));
    assert_eq!(parse_size("1.5 MiB"), Some(1_572_864));
    assert_eq!(parse_size("1.3 GiB"), Some(1_395_864_371));
    assert_eq!(parse_size("2 TiB"), Some(2 * 1024u64.pow(4)));
    assert_eq!(parse_size("533.1 MiB"), Some(558_995_866));
    assert_eq!(parse_size("12 Bytes"), Some(12));
    assert_eq!(parse_size("7"), Some(7));
    assert_eq!(parse_size("1,5 GiB"), parse_size("1.5 GiB"));
    assert_eq!(parse_size("lots"), None);
    assert_eq!(parse_size("5 parsecs"), None);
    assert_eq!(parse_size("-3 MiB"), None);
    assert_eq!(parse_size(""), None);
}

#[test]
fn a_web_page_instead_of_the_feed_is_an_api_error() {
    for page in [
        "<!DOCTYPE html><html><body>Down for maintenance</body></html>",
        "  \n<html lang=\"en\"><head></head></html>",
        "<!doctype HTML>",
    ] {
        let err = parse_feed(page).unwrap_err();
        assert!(
            matches!(&err, Error::Api(m) if m.contains("web page")),
            "{err:?}"
        );
        assert!(!err.is_retryable());
    }
}

#[test]
fn documents_that_are_not_rss_are_api_errors() {
    for body in [
        "",
        "   ",
        "plain text",
        "<error>nope</error>",
        "{\"json\": true}",
    ] {
        let err = parse_feed(body).unwrap_err();
        assert!(matches!(err, Error::Api(_)), "{body:?}: {err:?}");
    }
    let err = parse_feed("<rss><channel><item></channel></rss>").unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("not valid XML")),
        "{err:?}"
    );
}

#[test]
fn a_feed_without_items_is_an_empty_list() {
    assert!(parse_feed(&feed("")).unwrap().is_empty());
}

#[test]
fn an_item_that_cannot_be_handed_to_a_client_is_dropped() {
    let no_hash =
        "<item><title>No hash</title><link>https://nyaa.si/download/2.torrent</link></item>";
    let short_hash = item("Short hash", "abc123");
    let not_hex = item("Not hex", "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz");
    let no_link =
        format!("<item><title>No link</title><nyaa:infoHash>{HASH}</nyaa:infoHash></item>");
    let no_title = format!(
        "<item><link>https://nyaa.si/download/3.torrent</link><nyaa:infoHash>{HASH}</nyaa:infoHash></item>"
    );
    let xml = feed(&format!(
        "{no_hash}{short_hash}{not_hex}{no_link}{no_title}{}",
        item("Good", HASH)
    ));
    let releases = parse_feed(&xml).unwrap();
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].title, "Good");
}

#[test]
fn an_upper_case_hash_is_lowered_and_missing_optional_fields_default() {
    let upper = HASH.to_ascii_uppercase();
    let minimal = format!(
        "<item><title>Minimal</title><link>https://nyaa.si/download/9.torrent</link><nyaa:infoHash>{upper}</nyaa:infoHash></item>"
    );
    let releases = parse_feed(&feed(&minimal)).unwrap();
    let r = &releases[0];
    assert_eq!(r.info_hash, HASH);
    assert_eq!(
        (r.seeders, r.size_bytes, r.published_at, r.trusted),
        (0, 0, 0, false)
    );
    assert_eq!(r.view_url, "");
}

#[test]
fn unknown_elements_and_a_html_description_are_ignored() {
    let rich = format!(
        "<item><title>Rich</title><link>https://nyaa.si/download/9.torrent</link><nyaa:infoHash>{HASH}</nyaa:infoHash><nyaa:remake>No</nyaa:remake><nyaa:comments>3</nyaa:comments><description><![CDATA[<a href=\"https://nyaa.si/view/9\">x</a> | <b>1 GiB</b>]]></description><extra><nested>deep</nested></extra></item>"
    );
    let releases = parse_feed(&feed(&rich)).unwrap();
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].title, "Rich");
}

#[test]
fn only_item_fields_are_read_not_the_channel_title() {
    let xml = format!(
        "<rss><channel><title>Channel title</title><link>https://nyaa.si/</link>{}</channel></rss>",
        item("Item title", HASH)
    );
    let releases = parse_feed(&xml).unwrap();
    assert_eq!(releases[0].title, "Item title");
}

#[test]
fn a_bad_date_becomes_zero_not_an_error() {
    let xml = feed(&item("T", HASH).replace("Wed, 16 Dec 2026 15:59:26 -0000", "yesterday"));
    assert_eq!(parse_feed(&xml).unwrap()[0].published_at, 0);
}
