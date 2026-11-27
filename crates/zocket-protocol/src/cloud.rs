//! Rocket.Chat Cloud connect (`packages/rocketchat-cloud` 0.74.3).
//!
//! `cloud:checkRegisterStatus` picks the section. Update email calls
//! `cloud:updateEmail`. The token field calls `cloud:connectWorkspace`.
//! Login calls `cloud:getOAuthAuthorizationUrl`. The return page is the
//! web client's `/admin/cloud/oauth-callback`, which this client does not embed.

use serde_json::{json, Value};

/// `retrieveRegistrationStatus`. `token` on the wire is always empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudStatus {
    pub registered: bool,
    pub connected: bool,
    pub associated: bool,
    pub email: String,
}

/// The branch the cloud template draws after the "what is it" section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudPane {
    /// `Show_Setup_Wizard` never registered the workspace.
    Register,
    /// Registered, waiting for an email update and a token.
    Connect,
    /// Workspace connected and a cloud account is associated.
    Linked,
    /// Connected, and Login to Rocket.Chat Cloud is offered.
    Login,
}

pub fn cloud_status(value: &Value) -> Option<CloudStatus> {
    if !value.is_object() {
        return None;
    }
    Some(CloudStatus {
        registered: flag(value, "registeredWithWizard"),
        connected: flag(value, "workspaceConnected"),
        associated: flag(value, "userAssociated"),
        email: text(value, "email"),
    })
}

pub fn cloud_pane(status: &CloudStatus) -> CloudPane {
    if !status.registered {
        CloudPane::Register
    } else if !status.connected {
        CloudPane::Connect
    } else if status.associated {
        CloudPane::Linked
    } else {
        CloudPane::Login
    }
}

pub fn cloud_page(pane: CloudPane) -> &'static str {
    match pane {
        CloudPane::Register => "cloud-register",
        CloudPane::Connect => "cloud-connect",
        CloudPane::Linked => "cloud-linked",
        CloudPane::Login => "cloud-login",
    }
}

pub fn cloud_update_email_params(email: &str) -> Value {
    json!([email])
}

pub fn cloud_connect_params(token: &str) -> Value {
    json!([token])
}

/// `connectWorkspace` returns false when the token is refused.
pub fn cloud_connected(value: &Value) -> bool {
    value.as_bool() == Some(true)
}

/// The authorization URL is a string. Anything else is not opened.
pub fn cloud_login_url(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_string)
}

fn flag(doc: &Value, key: &str) -> bool {
    doc.get(key).and_then(Value::as_bool) == Some(true)
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_picks_the_template_branch() {
        let register = cloud_status(&json!({
            "registeredWithWizard": false,
            "workspaceConnected": false,
            "userAssociated": false,
            "email": "ada@example",
            "token": ""
        }))
        .unwrap();
        assert_eq!(cloud_pane(&register), CloudPane::Register);
        assert_eq!(register.email, "ada@example");

        let connect = CloudStatus {
            registered: true,
            connected: false,
            associated: false,
            email: "ada@example".into(),
        };
        assert_eq!(cloud_pane(&connect), CloudPane::Connect);
        assert_eq!(cloud_page(CloudPane::Connect), "cloud-connect");

        let login = CloudStatus {
            connected: true,
            registered: true,
            ..connect
        };
        assert_eq!(cloud_pane(&login), CloudPane::Login);
        assert_eq!(cloud_page(CloudPane::Login), "cloud-login");

        let linked = CloudStatus {
            associated: true,
            ..login
        };
        assert_eq!(cloud_pane(&linked), CloudPane::Linked);
        assert_eq!(cloud_page(CloudPane::Linked), "cloud-linked");
        assert_eq!(cloud_page(CloudPane::Register), "cloud-register");
    }

    #[test]
    fn a_missing_object_is_not_a_status() {
        assert!(cloud_status(&Value::Null).is_none());
    }

    #[test]
    fn methods_match_the_cloud_handlers() {
        assert_eq!(
            cloud_update_email_params("ada@example"),
            json!(["ada@example"])
        );
        assert_eq!(cloud_connect_params("tok"), json!(["tok"]));
        assert!(cloud_connected(&json!(true)));
        assert!(!cloud_connected(&json!(false)));
        assert!(!cloud_connected(&Value::Null));
        assert_eq!(
            cloud_login_url(&json!(" https://cloud.example/authorize?x=1 ")).as_deref(),
            Some("https://cloud.example/authorize?x=1")
        );
        assert!(cloud_login_url(&json!("  ")).is_none());
        assert!(cloud_login_url(&json!(true)).is_none());
    }
}
