use std::sync::Arc;

use crate::config::Config;
use crate::content::Content;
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
