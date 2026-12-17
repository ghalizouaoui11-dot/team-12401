mod common;

use common::{get, test_state};
use team12401::app;

const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; font-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'self'";

#[tokio::test]
async fn healthz_ok() {
    let (status, headers, body) = get(app(test_state()), "/healthz").await;
    assert_eq!(status, 200);
    assert_eq!(body, "ok");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["content-security-policy"], CSP);
    assert_eq!(
        headers["referrer-policy"],
        "strict-origin-when-cross-origin"
    );
}
