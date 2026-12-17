use std::sync::Arc;

use crate::config::Config;
use crate::content::Content;
use crate::lang::Lang;
use crate::mailer::Mailer;
use crate::spam::RateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub content: Arc<Content>,
    pub mailer: Arc<dyn Mailer>,
    pub limiter: Arc<RateLimiter>,
    pub asset_version: String,
}

impl AppState {
    /// The language from `site.toml` (`default_lang`); French if the value is unusable.
    pub fn default_lang(&self) -> Lang {
        Lang::from_code(&self.content.site.default_lang).unwrap_or(Lang::Fr)
    }
}
