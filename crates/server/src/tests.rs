use super::*;
use honor_push_sdk::Client;

#[test]
fn validates_mobile_and_admin_auth() {
    assert!(bearer(&HeaderMap::new()).is_err());
    assert!(Client::new("https://push.example", "short").is_err());
}
