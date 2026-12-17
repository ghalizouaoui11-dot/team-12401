//! Stub: replaced by the mailer task.

pub trait Mailer: Send + Sync {}

/// Placeholder mailer that sends nothing.
pub struct LogMailer;

impl Mailer for LogMailer {}
