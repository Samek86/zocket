//! Admin OAuth applications (`rocketchat-oauth2-server-config` 0.74.3).
//!
//! The list subscribes to `oauthApps`. Save calls `addOAuthApp` or
//! `updateOAuthApp`. Delete calls `deleteOAuthApp`. The server fills
//! `clientId` and `clientSecret`.

use serde_json::{json, Value};

/// One row of `oauthApps.html`. Publication order is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthAppRow {
    pub id: String,
    pub name: String,
    pub created_by: String,
    pub created_at: String,
}

/// Fields of the application form. `active` is true only when the document
/// says so. A new form starts active, matching the template's `ReactiveVar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthAppForm {
    pub id: String,
    pub name: String,
    pub redirect_uri: String,
    pub active: bool,
    pub client_id: String,
    pub client_secret: String,
}

pub fn blank_oauth_app() -> OAuthAppForm {
    OAuthAppForm {
        id: String::new(),
        name: String::new(),
        redirect_uri: String::new(),
        active: true,
        client_id: String::new(),
        client_secret: String::new(),
    }
}

pub fn oauth_app_rows(docs: &[Value]) -> Vec<OAuthAppRow> {
    docs.iter().filter_map(oauth_app_row).collect()
}

fn oauth_app_row(doc: &Value) -> Option<OAuthAppRow> {
    let id = text(doc, "_id");
    if id.is_empty() {
        return None;
    }
    Some(OAuthAppRow {
        id,
        name: text(doc, "name"),
        created_by: pointer(doc, "/_createdBy/username"),
        created_at: crate::ts_string(doc.get("_createdAt")),
    })
}

/// `ChatOAuthApps.findOne` plus the two URLs the template adds.
pub fn oauth_app_form(doc: &Value) -> Option<OAuthAppForm> {
    let id = text(doc, "_id");
    if id.is_empty() {
        return None;
    }
    Some(OAuthAppForm {
        id,
        name: text(doc, "name"),
        redirect_uri: text(doc, "redirectUri"),
        active: doc.get("active").and_then(Value::as_bool) == Some(true),
        client_id: text(doc, "clientId"),
        client_secret: text(doc, "clientSecret"),
    })
}

/// `Meteor.absoluteUrl('oauth/authorize')` and `oauth/token`.
pub fn oauth_endpoints(server: &str) -> (String, String) {
    (
        absolute_url(server, "oauth/authorize"),
        absolute_url(server, "oauth/token"),
    )
}

/// The save handler trims, then refuses an empty name or redirect.
/// The method argument is `{ name, active, redirectUri }`.
pub fn oauth_app_payload(
    name: &str,
    redirect_uri: &str,
    active: bool,
) -> Result<Value, &'static str> {
    let name = name.trim();
    let redirect_uri = redirect_uri.trim();
    if name.is_empty() {
        return Err("The_application_name_is_required");
    }
    if redirect_uri.is_empty() {
        return Err("The_redirectUri_is_required");
    }
    Ok(json!({
        "name": name,
        "active": active,
        "redirectUri": redirect_uri,
    }))
}

pub fn add_oauth_app_params(application: &Value) -> Value {
    json!([application])
}

pub fn update_oauth_app_params(id: &str, application: &Value) -> Value {
    json!([id, application])
}

pub fn delete_oauth_app_params(id: &str) -> Value {
    json!([id])
}

fn absolute_url(server: &str, path: &str) -> String {
    let server = server.trim().trim_end_matches('/');
    if server.is_empty() {
        String::new()
    } else {
        format!("{server}/{path}")
    }
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn pointer(doc: &Value, path: &str) -> String {
    doc.pointer(path)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> Value {
        json!({
            "_id": "app1",
            "name": "Zapier",
            "redirectUri": "https://hooks.example/return",
            "active": true,
            "clientId": "cid",
            "clientSecret": "sec",
            "_createdAt": {"$date": 1_763_560_000_000_i64},
            "_createdBy": {"username": "ada"}
        })
    }

    #[test]
    fn list_keeps_publication_order_and_the_creator() {
        let rows = oauth_app_rows(&[
            json!({"name": "skip"}),
            app(),
            json!({"_id": "app2", "name": "Quiet", "active": false}),
        ]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "Zapier");
        assert_eq!(rows[0].created_by, "ada");
        assert!(!rows[0].created_at.is_empty());
        assert_eq!(rows[1].id, "app2");
    }

    #[test]
    fn form_reads_the_saved_application() {
        let form = oauth_app_form(&app()).unwrap();
        assert!(form.active);
        assert_eq!(form.client_id, "cid");
        assert_eq!(form.redirect_uri, "https://hooks.example/return");
        let off = oauth_app_form(&json!({"_id": "x", "active": false})).unwrap();
        assert!(!off.active);
    }

    #[test]
    fn save_trims_and_refuses_a_blank_field() {
        assert_eq!(
            oauth_app_payload("  ", "https://hooks.example", true),
            Err("The_application_name_is_required")
        );
        assert_eq!(
            oauth_app_payload("Desk", "  ", false),
            Err("The_redirectUri_is_required")
        );
        let body = oauth_app_payload("  Desk  ", " https://hooks.example/back ", false).unwrap();
        assert_eq!(
            body,
            json!({"name": "Desk", "active": false, "redirectUri": "https://hooks.example/back"})
        );
        assert_eq!(add_oauth_app_params(&body), json!([body]));
        assert_eq!(
            update_oauth_app_params("app1", &body),
            json!(["app1", body])
        );
        assert_eq!(delete_oauth_app_params("app1"), json!(["app1"]));
    }

    #[test]
    fn endpoints_follow_meteor_absolute_url() {
        assert_eq!(
            oauth_endpoints("https://chat.example/"),
            (
                "https://chat.example/oauth/authorize".into(),
                "https://chat.example/oauth/token".into()
            )
        );
        assert_eq!(
            oauth_endpoints("https://chat.example/rc"),
            (
                "https://chat.example/rc/oauth/authorize".into(),
                "https://chat.example/rc/oauth/token".into()
            )
        );
        assert_eq!(oauth_endpoints("  "), (String::new(), String::new()));
    }
}
