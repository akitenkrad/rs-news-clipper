use crate::models::provenance::Provenance;
use crate::models::web_article::{Cookie, Html, Text, WebArticle, WebSiteInterface};
use crate::shared::errors::{AppError, AppResult};
use chrono::DateTime;
use feed_parser::parsers;
use request::Url;
use scraper::Selector;

const URL: &str = "https://game.watch.impress.co.jp/data/rss/1.0/gmw/feed.rdf";

#[derive(Debug, Clone)]
pub struct GameWatch {
    site_name: String,
    url: Url,
}

impl GameWatch {
    pub fn new() -> Self {
        Self {
            site_name: "Game Watch".to_string(),
            url: Url::parse(URL).unwrap(),
        }
    }

    fn parse_feed(&self, raw: &str) -> AppResult<Vec<WebArticle>> {
        let feeds = parsers::rss1::parse(raw).map_err(|error| AppError::ScrapeError(format!("Failed to parse Game Watch RSS: {error}")))?;
        feeds
            .into_iter()
            .map(|feed| {
                let published_at = feed.date.ok_or_else(|| AppError::ScrapeError("Missing Game Watch dc:date".into()))?;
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
        let selector = Selector::parse("div.main-contents").unwrap();
        let body = document
            .select(&selector)
            .next()
            .ok_or_else(|| AppError::ScrapeError("Failed to find Game Watch article body".into()))?;
        let html = self.clean_content(&body.inner_html());
        let text = html2md::rewrite_html(&html, false);
        Ok((self.trim_text(&html), self.trim_text(&text)))
    }
}

impl Default for GameWatch {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl WebSiteInterface for GameWatch {
    fn site_name(&self) -> String {
        self.site_name.clone()
    }

    fn site_url(&self) -> Url {
        self.url.clone()
    }

    fn domain(&self) -> String {
        "game.watch.impress.co.jp".to_string()
    }

    fn provenance(&self) -> Provenance {
        Provenance::Reporting
    }

    fn site_specific_exclude_selectors(&self) -> Vec<&'static str> {
        vec![
            ".related",
            ".social-bookmark",
            "[id*='gpt-']",
            "[class*='affiliate']",
            ".amazon-widget",
            ".multi-aff-button",
        ]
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
        let site = GameWatch::default();
        let articles = site.parse_feed(include_str!("../../../tests/fixtures/game_watch.rdf")).unwrap();

        assert_eq!(articles.len(), 1);
        assert_eq!(articles[0].site.name, "Game Watch");
        assert!(articles[0].article_url.contains("game.watch.impress.co.jp"));
    }

    #[test]
    fn extracts_article_body_without_related_content() {
        let site = GameWatch::default();
        let (_, text) = site
            .extract_article(include_str!("../../../tests/fixtures/game_watch_article.html"))
            .unwrap();

        assert!(text.chars().count() >= 200);
        assert!(text.contains("ミニPC"));
        assert!(!text.contains("おすすめの関連記事"));
        assert!(!text.contains("楽天で商品を購入"));
    }
}
