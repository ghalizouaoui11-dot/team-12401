use std::sync::Arc;

use crate::config::Config;
use crate::content::Content;
use crate::lang::Lang;
use crate::mailer::Mailer;
use crate::spam::{RateLimiter, SpentTokens};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub content: Arc<Content>,
    pub mailer: Arc<dyn Mailer>,
    pub limiter: Arc<RateLimiter>,
    pub spent_tokens: Arc<SpentTokens>,
    pub asset_version: String,
}

impl AppState {
    /// The language from `site.toml` (`default_lang`); French if the value is unusable.
    pub fn default_lang(&self) -> Lang {
        Lang::from_code(&self.content.site.default_lang).unwrap_or(Lang::Fr)
    }
}

/// A fully wired state over the shipped content, for unit tests.
#[cfg(test)]
pub(crate) fn test_state() -> AppState {
    use std::time::Duration;

    use crate::spam::TOKEN_MAX_AGE_SECS;

    let config = Config::for_tests();
    AppState {
        content: Arc::new(
            Content::load(&config.content_dir, &config.static_dir)
                .expect("shipped content must load"),
        ),
        mailer: Arc::new(crate::mailer::LogMailer),
        limiter: Arc::new(RateLimiter::new(
            config.rate_limit_per_hour,
            Duration::from_secs(3600),
        )),
        spent_tokens: Arc::new(SpentTokens::new(
            Duration::from_secs(TOKEN_MAX_AGE_SECS),
            10_000,
        )),
        asset_version: crate::views::asset_version(&config.static_dir),
        config: Arc::new(config),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_lang_follows_site_toml() {
        let mut state = test_state();
        assert_eq!(state.default_lang(), Lang::Fr);
        let mut content = (*state.content).clone();
        content.site.default_lang = "en".into();
        state.content = Arc::new(content);
        assert_eq!(state.default_lang(), Lang::En);
    }

    #[test]
    fn default_lang_falls_back_to_french_when_unusable() {
        let mut state = test_state();
        let mut content = (*state.content).clone();
        content.site.default_lang = "de".into();
        state.content = Arc::new(content);
        assert_eq!(state.default_lang(), Lang::Fr);
    }
}
