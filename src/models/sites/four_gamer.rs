use crate::models::provenance::Provenance;
use crate::models::web_article::{Cookie, Html, Text, WebArticle, WebSiteInterface};
use crate::shared::errors::{AppError, AppResult};
use chrono::DateTime;
use feed_parser::parsers;
use request::Url;
use scraper::Selector;

const URL: &str = "https://www.4gamer.net/rss/index.xml";

#[derive(Debug, Clone)]
pub struct FourGamer {
    site_name: String,
    url: Url,
}

impl FourGamer {
    pub fn new() -> Self {
        Self {
            site_name: "4Gamer".to_string(),
            url: Url::parse(URL).unwrap(),
        }
    }

    fn parse_feed(&self, raw: &str) -> AppResult<Vec<WebArticle>> {
        let feeds = parsers::rss1::parse(raw).map_err(|error| AppError::ScrapeError(format!("Failed to parse 4Gamer RSS: {error}")))?;
        feeds
            .into_iter()
            .map(|feed| {
                let published_at = feed.date.ok_or_else(|| AppError::ScrapeError("Missing 4Gamer dc:date".into()))?;
                Ok(WebArticle::new(
                    self.site_name(),
                    self.site_url().to_string(),
                    feed.title,
                    feed.link,
                    feed.description.unwrap_or_default(),
                    DateTime::parse_from_rfc3339(&published_at)?.into(),
                ))
            })
            .collect()
    }

    fn extract_article(&self, raw: &str) -> AppResult<(Html, Text)> {
        let document = scraper::Html::parse_document(raw);
        let selector = Selector::parse("div.entry-content").unwrap();
        let body = document
            .select(&selector)
            .next()
            .ok_or_else(|| AppError::ScrapeError("Failed to find 4Gamer article body".into()))?;
        let html = self.clean_content(&body.inner_html());
        let text = html2md::rewrite_html(&html, false);
        Ok((self.trim_text(&html), self.trim_text(&text)))
    }
}

impl Default for FourGamer {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl WebSiteInterface for FourGamer {
    fn site_name(&self) -> String {
        self.site_name.clone()
    }

    fn site_url(&self) -> Url {
        self.url.clone()
    }

    fn domain(&self) -> String {
        "www.4gamer.net".to_string()
    }

    fn provenance(&self) -> Provenance {
        Provenance::Reporting
    }

    fn site_specific_exclude_selectors(&self) -> Vec<&'static str> {
        vec!["#APPENDLINK", ".related", ".finding", ".paging"]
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
    fn parses_rss1_fixture() {
        let site = FourGamer::default();
        let articles = site.parse_feed(include_str!("../../../tests/fixtures/4gamer.rdf")).unwrap();

        assert_eq!(articles.len(), 1);
        assert_eq!(articles[0].site.name, "4Gamer");
        assert!(articles[0].article_url.contains("/games/"));
    }

    #[test]
    fn extracts_article_body_without_related_content() {
        let site = FourGamer::default();
        let (_, text) = site.extract_article(include_str!("../../../tests/fixtures/4gamer_article.html")).unwrap();

        assert!(text.chars().count() >= 200);
        assert!(text.contains("鍵言葉システム"));
        assert!(!text.contains("関連記事一覧"));
    }
}
