use crate::models::web_article::{Cookie, Html, Text, WebArticle, WebSiteInterface};
use crate::shared::errors::{AppError, AppResult};
use chrono::DateTime;
use feed_parser::parsers;
use request::Url;

const URL: &str = "https://developers.cyberagent.co.jp/blog/rss";

#[derive(Debug, Clone)]
pub struct CyberAgentTechBlog {
    site_name: String,
    url: Url,
}

impl CyberAgentTechBlog {
    pub fn new() -> Self {
        let url = Url::parse(URL).unwrap();
        CyberAgentTechBlog {
            site_name: "CyberAgent Tech Blog".to_string(),
            url,
        }
    }
}

impl Default for CyberAgentTechBlog {
    fn default() -> Self {
        CyberAgentTechBlog::new()
    }
}

#[async_trait::async_trait]
impl WebSiteInterface for CyberAgentTechBlog {
    fn site_name(&self) -> String {
        self.site_name.clone()
    }
    fn site_url(&self) -> Url {
        self.url.clone()
    }
    fn domain(&self) -> String {
        self.url.domain().unwrap().to_string()
    }

    async fn login(&mut self) -> AppResult<Cookie> {
        Ok(Cookie::default())
    }
    async fn get_articles(&mut self) -> AppResult<Vec<WebArticle>> {
        let cookie = self.login().await?;
        let response = self.request(self.url.as_str(), &cookie).await?;
        let feeds = match parsers::rss2::parse(crate::shared::http::read_text(response).await?.as_str()) {
            Ok(feeds) => feeds,
            Err(e) => return Err(AppError::ScrapeError(format!("Failed to parse RSS: {}", e))),
        };
        let articles = feeds
            .iter()
            .map(|feed| -> AppResult<WebArticle> {
                let publish_date = feed
                    .publish_date
                    .clone()
                    .ok_or_else(|| AppError::ScrapeError("Missing publish_date".into()))?;
                Ok(WebArticle::new(
                    self.site_name(),
                    self.site_url().to_string(),
                    feed.title.clone(),
                    feed.link.clone(),
                    feed.description.clone().unwrap_or("".to_string()),
                    DateTime::parse_from_rfc2822(&publish_date)?.into(),
                ))
            })
            .collect::<AppResult<Vec<WebArticle>>>()?;
        Ok(articles)
    }
    async fn parse_article(&mut self, url: &str) -> AppResult<(Html, Text)> {
        let url = Url::parse(url).unwrap();
        let cookie = self.login().await?;
        let response = self.request(url.as_str(), &cookie).await?;
        let document = scraper::Html::parse_document(crate::shared::http::read_text(response).await?.as_str());
        let selector = scraper::Selector::parse("main div.notion-text").unwrap();
        match document.select(&selector).next() {
            Some(elem) => {
                let raw_html = elem.html().to_string();
                let html = self.clean_content(&raw_html);
                let text = html2md::rewrite_html(&html, false);
                return Ok((self.trim_text(&html), self.trim_text(&text)));
            }
            None => {}
        }
        let selector = scraper::Selector::parse("#main article div.entry-content").unwrap();
        match document.select(&selector).next() {
            Some(elem) => {
                let text = elem.text().collect::<Vec<_>>().join("\n");
                let raw_html = elem.html().to_string();
                let html = self.clean_content(&raw_html);
                return Ok((self.trim_text(&html), self.trim_text(&text)));
            }
            None => {}
        }
        Err(AppError::ScrapeError("Failed to parse article".into()))
    }
}
