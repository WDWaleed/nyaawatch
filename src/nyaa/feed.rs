use chrono::DateTime;
use quick_xml::Reader;
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::Event;

use crate::error::{Error, Result};

/// One torrent of a Nyaa RSS feed (M3.1 notes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub title: String,
    /// The `.torrent` download address.
    pub torrent_url: String,
    /// The torrent's page.
    pub view_url: String,
    /// Lower-case hexadecimal.
    pub info_hash: String,
    pub seeders: u32,
    pub size_bytes: u64,
    pub trusted: bool,
    /// Unix seconds; 0 when the feed gave no readable date.
    pub published_at: i64,
}

#[derive(Default)]
struct ItemBuilder {
    title: String,
    link: String,
    guid: String,
    pub_date: String,
    seeders: String,
    info_hash: String,
    size: String,
    trusted: String,
}

impl ItemBuilder {
    fn set(&mut self, name: &str, value: String) {
        let value = value.trim().to_string();
        match name {
            "title" => self.title = value,
            "link" => self.link = value,
            "guid" => self.guid = value,
            "pubDate" => self.pub_date = value,
            "nyaa:seeders" => self.seeders = value,
            "nyaa:infoHash" => self.info_hash = value,
            "nyaa:size" => self.size = value,
            "nyaa:trusted" => self.trusted = value,
            _ => {}
        }
    }

    /// An item without a title, an info hash or a download address cannot be handed to a torrent
    /// client and is dropped.
    fn build(self) -> Option<Release> {
        let info_hash = self.info_hash.to_ascii_lowercase();
        let valid_hash = info_hash.len() == 40 && info_hash.chars().all(|c| c.is_ascii_hexdigit());
        if self.title.is_empty() || self.link.is_empty() || !valid_hash {
            return None;
        }
        Some(Release {
            title: self.title,
            torrent_url: self.link,
            view_url: self.guid,
            info_hash,
            seeders: self.seeders.parse().unwrap_or(0),
            size_bytes: parse_size(&self.size).unwrap_or(0),
            trusted: self.trusted.eq_ignore_ascii_case("yes"),
            published_at: DateTime::parse_from_rfc2822(&self.pub_date)
                .map(|d| d.timestamp())
                .unwrap_or(0),
        })
    }
}

/// `"1.3 GiB"`, `"533.1 MiB"`, `"12 Bytes"` to a byte count.
pub fn parse_size(text: &str) -> Option<u64> {
    let mut parts = text.split_whitespace();
    let number: f64 = parts.next()?.replace(',', ".").parse().ok()?;
    let unit = parts.next().unwrap_or("Bytes");
    let factor = match unit.to_ascii_lowercase().as_str() {
        "bytes" | "byte" | "b" => 1.0,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    (number >= 0.0).then(|| (number * factor).round() as u64)
}

fn looks_like_html(text: &str) -> bool {
    let head: String = text
        .trim_start()
        .chars()
        .take(40)
        .collect::<String>()
        .to_ascii_lowercase();
    head.starts_with("<!doctype html") || head.starts_with("<html")
}

/// Reads a Nyaa RSS feed. Anything that is not an RSS document (a maintenance page, an error page)
/// is an `Api` error; an empty feed is a valid empty list.
pub fn parse_feed(xml: &str) -> Result<Vec<Release>> {
    if looks_like_html(xml) {
        return Err(Error::Api(
            "Nyaa returned a web page instead of the RSS feed (it may be down for maintenance)"
                .into(),
        ));
    }
    let bad = |e: &dyn std::fmt::Display| Error::Api(format!("Nyaa's feed is not valid XML: {e}"));

    let mut reader = Reader::from_str(xml);
    let mut releases = Vec::new();
    let mut seen_root = false;
    let mut item: Option<ItemBuilder> = None;
    let mut field: Option<String> = None;
    let mut text = String::new();

    loop {
        match reader.read_event().map_err(|e| bad(&e))? {
            Event::Start(e) => {
                let name = e.name().as_ref().to_string();
                if !seen_root {
                    if name != "rss" {
                        return Err(Error::Api(format!(
                            "Nyaa answered with a <{name}> document, not an RSS feed"
                        )));
                    }
                    seen_root = true;
                } else if name == "item" {
                    item = Some(ItemBuilder::default());
                } else if item.is_some() {
                    field = Some(name);
                    text.clear();
                }
            }
            Event::Text(t) => {
                if field.is_some() {
                    text.push_str(&t.xml_content(XmlVersion::default()));
                }
            }
            Event::CData(c) => {
                if field.is_some() {
                    text.push_str(&c.xml_content(XmlVersion::default()));
                }
            }
            Event::GeneralRef(r) => {
                if field.is_some() {
                    if let Some(ch) = r.resolve_char_ref().map_err(|e| bad(&e))? {
                        text.push(ch);
                    } else if let Some(resolved) = resolve_xml_entity(&r.into_inner()) {
                        text.push_str(resolved);
                    }
                }
            }
            Event::End(e) => {
                let name = e.name().as_ref().to_string();
                if name == "item" {
                    if let Some(done) = item.take()
                        && let Some(release) = done.build()
                    {
                        releases.push(release);
                    }
                    field = None;
                } else if field.as_deref() == Some(name.as_str())
                    && let (Some(builder), Some(field_name)) = (item.as_mut(), field.take())
                {
                    builder.set(&field_name, std::mem::take(&mut text));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !seen_root {
        return Err(Error::Api(
            "Nyaa answered with an empty document, not an RSS feed".into(),
        ));
    }
    Ok(releases)
}

#[cfg(test)]
mod tests;
