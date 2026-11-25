use crate::models::provenance::Provenance;
use crate::models::web_article::{Cookie, Html, Text, WebArticle, WebSiteInterface};
use crate::shared::errors::{AppError, AppResult};
use chrono::DateTime;
use feed_parser::parsers;
use request::Url;
use scraper::Selector;

const URL: &str = "https://automaton-media.com/feed/";

#[derive(Debug, Clone)]
pub struct Automaton {
    site_name: String,
    url: Url,
}

impl Automaton {
    pub fn new() -> Self {
        Self {
            site_name: "AUTOMATON".to_string(),
            url: Url::parse(URL).unwrap(),
        }
    }

    fn parse_feed(&self, raw: &str) -> AppResult<Vec<WebArticle>> {
        let feeds = parsers::rss2::parse(raw).map_err(|error| AppError::ScrapeError(format!("Failed to parse AUTOMATON RSS: {error}")))?;
        feeds
            .into_iter()
            .map(|feed| {
                let published_at = feed
                    .publish_date
                    .ok_or_else(|| AppError::ScrapeError("Missing AUTOMATON pubDate".into()))?;
                Ok(WebArticle::new(
                    self.site_name(),
                    self.site_url().to_string(),
                    feed.title,
                    feed.link,
                    feed.description.unwrap_or_default(),
                    DateTime::parse_from_rfc2822(&published_at)?.into(),
                ))
            })
            .collect()
    }

    fn extract_article(&self, raw: &str) -> AppResult<(Html, Text)> {
        let document = scraper::Html::parse_document(raw);
        let selector = Selector::parse("section.maintext").unwrap();
        let body = document
            .select(&selector)
            .next()
            .ok_or_else(|| AppError::ScrapeError("Failed to find AUTOMATON article body".into()))?;
        let html = self.clean_content(&body.inner_html());
        let text = html2md::rewrite_html(&html, false);
        Ok((self.trim_text(&html), self.trim_text(&text)))
    }
}

impl Default for Automaton {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl WebSiteInterface for Automaton {
    fn site_name(&self) -> String {
        self.site_name.clone()
    }

    fn site_url(&self) -> Url {
        self.url.clone()
    }

    fn domain(&self) -> String {
        "automaton-media.com".to_string()
    }

    fn provenance(&self) -> Provenance {
        Provenance::Reporting
    }

    fn site_specific_exclude_selectors(&self) -> Vec<&'static str> {
        vec![".addtoany_shortcode", ".embed-x", ".wp-block-embed", ".wp-block-buttons"]
    }

    async fn login(&mut self) -> AppResult<Cookie> {
        Ok(Cookie::default())
    }

    async fn get_articles(&mut self) -> AppResult<Vec<WebArticle>> {
        let response = self.request(self.url.as_str(), "").await?;
        self.parse_feed(&crate::shared::http::read_text(response).await?)
    }

    async fn parse_article(&mut self, url: &str) -> AppResult<(Html, Text)> {
        let response = self.request(url, "").await?;
        self.extract_article(&crate::shared::http::read_text(response).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss2_fixture() {
        let site = Automaton::default();
        let articles = site.parse_feed(include_str!("../../../tests/fixtures/automaton.xml")).unwrap();

        assert_eq!(articles.len(), 1);
        assert_eq!(articles[0].site.name, "AUTOMATON");
        assert!(articles[0].article_url.contains("/articles/"));
    }

    #[test]
    fn extracts_article_body_without_social_buttons() {
        let site = Automaton::default();
        let (_, text) = site
            .extract_article(include_str!("../../../tests/fixtures/automaton_article.html"))
            .unwrap();

        assert!(text.chars().count() >= 200);
        assert!(text.contains("8種類のコース"));
        assert!(!text.contains("SNSでこの記事を共有"));
    }
}
