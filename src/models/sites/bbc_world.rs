use crate::models::provenance::Provenance;
use crate::models::web_article::{Cookie, Html, Text, WebArticle, WebSiteInterface};
use crate::shared::errors::{AppError, AppResult};
use chrono::DateTime;
use feed_parser::parsers;
use request::Url;
use scraper::Selector;

const URL: &str = "https://feeds.bbci.co.uk/news/world/rss.xml";

#[derive(Debug, Clone)]
pub struct BbcWorld {
    site_name: String,
    url: Url,
}

impl BbcWorld {
    pub fn new() -> Self {
        Self {
            site_name: "BBC World".to_string(),
            url: Url::parse(URL).unwrap(),
        }
    }

    fn parse_feed(&self, raw: &str) -> AppResult<Vec<WebArticle>> {
        let feeds = parsers::rss2::parse(raw).map_err(|error| AppError::ScrapeError(format!("Failed to parse BBC World RSS: {error}")))?;
        feeds
            .into_iter()
            .filter(|feed| feed.link.contains("/news/articles/"))
            .map(|feed| {
                let published_at = feed
                    .publish_date
                    .ok_or_else(|| AppError::ScrapeError("Missing BBC World pubDate".into()))?;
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
        let selector = Selector::parse("main article").unwrap();
        let body = document
            .select(&selector)
            .next()
            .ok_or_else(|| AppError::ScrapeError("Failed to find BBC World article body".into()))?;
        let html = self.clean_content(&body.inner_html());
        let text = html2md::rewrite_html(&html, false);
        Ok((self.trim_text(&html), self.trim_text(&text)))
    }
}

impl Default for BbcWorld {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl WebSiteInterface for BbcWorld {
    fn site_name(&self) -> String {
        self.site_name.clone()
    }

    fn site_url(&self) -> Url {
        self.url.clone()
    }

    fn domain(&self) -> String {
        "www.bbc.co.uk".to_string()
    }

    fn provenance(&self) -> Provenance {
        Provenance::Reporting
    }

    fn site_specific_exclude_selectors(&self) -> Vec<&'static str> {
        vec!["[data-component='related']", "[data-component='mostRead']", ".links-list"]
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
    fn keeps_only_bbc_article_links_from_fixture() {
        let site = BbcWorld::default();
        let articles = site.parse_feed(include_str!("../../../tests/fixtures/bbc_world.xml")).unwrap();

        assert_eq!(articles.len(), 1);
        assert_eq!(articles[0].site.name, "BBC World");
        assert!(articles[0].article_url.contains("/news/articles/"));
        assert!(!articles[0].article_url.contains("/news/videos/"));
    }

    #[test]
    fn extracts_article_body_without_related_content() {
        let site = BbcWorld::default();
        let (_, text) = site
            .extract_article(include_str!("../../../tests/fixtures/bbc_world_article.html"))
            .unwrap();

        assert!(text.chars().count() >= 200);
        assert!(text.contains("US Attorney General"));
        assert!(!text.contains("Most read and related stories"));
    }
}
