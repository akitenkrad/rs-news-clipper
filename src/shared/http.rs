use crate::shared::errors::{AppError, AppResult};
use encoding_rs::{Encoding, EUC_JP, SHIFT_JIS, UTF_8};
use regex::Regex;
use request::{Response, Url};

pub async fn read_text(response: Response) -> AppResult<String> {
    let url = response.url().to_string();
    let content_type = response
        .headers()
        .get(request::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.bytes().await?;
    decode_response_html(&url, content_type.as_deref(), &bytes)
}

fn decode_response_html(url: &str, content_type: Option<&str>, bytes: &[u8]) -> AppResult<String> {
    if let Some(label) = content_type.and_then(charset_parameter) {
        return decode_declared(bytes, &label, "Content-Type header");
    }
    if let Some(label) = charset_from_meta(bytes) {
        return decode_declared(bytes, &label, "HTML meta or XML declaration");
    }
    if let Some((encoding, bom_len)) = Encoding::for_bom(bytes) {
        return Ok(decode_with(encoding, &bytes[bom_len..]));
    }
    if std::str::from_utf8(bytes).is_ok() {
        return Ok(decode_with(UTF_8, bytes));
    }
    if is_japanese_url(url) {
        let (shift_jis, shift_jis_had_errors) = SHIFT_JIS.decode_without_bom_handling(bytes);
        if !shift_jis_had_errors {
            return Ok(shift_jis.into_owned());
        }
        let (euc_jp, euc_jp_had_errors) = EUC_JP.decode_without_bom_handling(bytes);
        if !euc_jp_had_errors {
            return Ok(euc_jp.into_owned());
        }
        return Ok(shift_jis.into_owned());
    }
    Ok(decode_with(UTF_8, bytes))
}

fn decode_declared(bytes: &[u8], label: &str, source: &str) -> AppResult<String> {
    let encoding =
        Encoding::for_label(label.as_bytes()).ok_or_else(|| AppError::ScrapeError(format!("unsupported charset {label:?} in {source}")))?;
    Ok(decode_with(encoding, bytes))
}

fn decode_with(encoding: &'static Encoding, bytes: &[u8]) -> String {
    let (decoded, _) = encoding.decode_without_bom_handling(bytes);
    decoded.strip_prefix('\u{FEFF}').unwrap_or(&decoded).to_string()
}

fn charset_from_meta(bytes: &[u8]) -> Option<String> {
    const META_SCAN_LIMIT: usize = 2 * 1024;
    let ascii_head = bytes[..bytes.len().min(META_SCAN_LIMIT)]
        .iter()
        .map(|byte| if byte.is_ascii() { char::from(*byte) } else { ' ' })
        .collect::<String>();

    let xml = Regex::new(r"(?is)<\?xml\b[^>]*\?>").expect("static XML declaration regex");
    if let Some(label) = xml
        .find(&ascii_head)
        .and_then(|matched| attribute_value(matched.as_str(), "encoding"))
        .and_then(normalize_charset_label)
    {
        return Some(label);
    }

    let meta = Regex::new(r"(?is)<meta\b[^>]*>").expect("static meta regex");
    for tag in meta.find_iter(&ascii_head).map(|matched| matched.as_str()) {
        if let Some(label) = attribute_value(tag, "charset").and_then(normalize_charset_label) {
            return Some(label);
        }
        let is_content_type = attribute_value(tag, "http-equiv").is_some_and(|value| value.eq_ignore_ascii_case("content-type"));
        if !is_content_type {
            continue;
        }
        if let Some(label) = attribute_value(tag, "content").and_then(|value| charset_parameter(&value)) {
            return Some(label);
        }
    }
    None
}

fn charset_parameter(value: &str) -> Option<String> {
    let regex = Regex::new(r#"(?i)(?:^|;)\s*charset\s*=\s*(?:"([^"]+)"|'([^']+)'|([^\s;]+))"#).expect("static charset regex");
    let captures = regex.captures(value)?;
    (1..=3)
        .find_map(|index| captures.get(index).map(|matched| matched.as_str().to_string()))
        .and_then(normalize_charset_label)
}

fn normalize_charset_label(label: String) -> Option<String> {
    let label = label.trim().trim_matches(['\'', '"']).trim_end_matches('/').trim();
    (!label.is_empty()).then(|| label.to_string())
}

fn is_japanese_url(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_ascii_lowercase))
        .is_some_and(|host| host == "jp" || host.ends_with(".jp"))
}

fn attribute_value(tag: &str, attribute: &str) -> Option<String> {
    let pattern = format!(r#"(?is)\b{}\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#, regex::escape(attribute));
    let regex = Regex::new(&pattern).ok()?;
    let captures = regex.captures(tag)?;
    (1..=3).find_map(|index| captures.get(index).map(|value| value.as_str().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::{EUC_JP, SHIFT_JIS};

    fn encode(encoding: &'static encoding_rs::Encoding, value: &str) -> Vec<u8> {
        let (bytes, _, had_errors) = encoding.encode(value);
        assert!(!had_errors);
        bytes.into_owned()
    }

    #[test]
    fn decodes_shift_jis_from_http_equiv_meta() {
        let html = r#"<meta http-equiv="content-type" content="text/html;charset=shift_jis"><p>日本語の記事本文です。</p>"#;
        let bytes = encode(SHIFT_JIS, html);

        let decoded = decode_response_html("https://www.itmedia.co.jp/news/", None, &bytes).unwrap();

        assert!(decoded.contains("日本語の記事本文です。"));
        assert!(!decoded.contains('\u{FFFD}'));
    }

    #[test]
    fn http_charset_takes_precedence_over_meta() {
        let html = r#"<meta charset="shift_jis"><p>ヘッダーを優先します。</p>"#;
        let bytes = encode(EUC_JP, html);

        let decoded = decode_response_html("https://example.jp/article", Some("text/html; charset=EUC-JP"), &bytes).unwrap();

        assert!(decoded.contains("ヘッダーを優先します。"));
    }

    #[test]
    fn decodes_charset_from_xml_declaration() {
        let xml = r#"<?xml version="1.0" encoding="Shift_JIS"?><rss><title>日本語RSS</title></rss>"#;
        let bytes = encode(SHIFT_JIS, xml);

        let decoded = decode_response_html("https://example.com/feed.xml", None, &bytes).unwrap();

        assert!(decoded.contains("日本語RSS"));
    }

    #[test]
    fn keeps_undeclared_valid_utf8() {
        let html = "<p>宣言のないUTF-8です。🚀</p>";

        let decoded = decode_response_html("https://example.com/article", None, html.as_bytes()).unwrap();

        assert_eq!(decoded, html);
    }

    #[test]
    fn decodes_undeclared_euc_jp_for_japanese_host() {
        let html = "<p>宣言のない日本語の記事本文を正しく復号します。</p>";
        let bytes = encode(EUC_JP, html);

        let decoded = decode_response_html("https://example.jp/article", None, &bytes).unwrap();

        assert_eq!(decoded, html);
    }
}
