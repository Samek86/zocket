//! Action links under a message (`message.html` `.actionLinks`).
//!
//! `message.js` `actionLinks` maps the field with `_.map`, so an array is
//! keyed `"0"`, `"1"`, … and an object keeps its keys. The click calls
//! `actionLinkHandler(name, messageId)`. `joinJitsiCall` also checks
//! `room.jitsiTimeout` on the client (`videobridge/client/actionLink.js`).

use serde_json::{json, Value};

use crate::ddp::iso_millis;

/// One link drawn under the message. `id` is the key passed to the method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionLink {
    pub id: String,
    /// `i18nLabel` when set, otherwise `label`.
    pub label_key: String,
    pub label: String,
    /// Icon class as stored (`icon-videocam`). Empty when the link has none.
    pub icon: String,
    pub method_id: String,
}

/// What the client does besides `actionLinkHandler`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientAction {
    /// No client registration. The server method is the whole click.
    ServerOnly,
    /// `joinJitsiCall` while `jitsiTimeout` is still in the future, or
    /// `createLivechatCall`. Both open the video flex tab.
    OpenVideo,
    /// `joinJitsiCall` after the timeout. The toast is the key
    /// `Call Already Ended` (it is not in the i18n catalog, so it shows as is).
    CallEnded,
}

/// Links in document order. An empty field yields nothing (`hideActionLinks`).
pub fn action_links(raw: &Value) -> Vec<ActionLink> {
    let Some(field) = raw.get("actionLinks") else {
        return Vec::new();
    };
    match field {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| one(&index.to_string(), item))
            .collect(),
        Value::Object(map) => map
            .iter()
            .filter_map(|(key, item)| one(key, item))
            .collect(),
        _ => Vec::new(),
    }
}

fn one(id: &str, item: &Value) -> Option<ActionLink> {
    if !item.is_object() {
        return None;
    }
    let i18n = text(item, "i18nLabel");
    let label = text(item, "label");
    Some(ActionLink {
        id: id.to_string(),
        label_key: i18n,
        label,
        icon: text(item, "icon"),
        method_id: text(item, "method_id"),
    })
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `Meteor.call('actionLinkHandler', name, messageId)`.
pub fn action_link_params(name: &str, message_id: &str) -> Value {
    json!([name, message_id])
}

/// `room.jitsiTimeout` as epoch milliseconds. Mongo `$date` and ISO strings.
pub fn jitsi_timeout_ms(timeout: Option<&Value>) -> Option<i64> {
    ejson_millis(timeout)
}

/// `new Date((room && room.jitsiTimeout) || now)`. A missing or unparsable
/// timeout is `now`, so the call is already over.
pub fn jitsi_call_open(timeout: Option<&Value>, now_ms: i64) -> bool {
    jitsi_timeout_ms(timeout).is_some_and(|ms| ms > now_ms)
}

/// Client half of a click, from the `method_id` the link stores.
pub fn client_action(method_id: &str, jitsi_timeout: Option<&Value>, now_ms: i64) -> ClientAction {
    match method_id {
        "joinJitsiCall" => {
            if jitsi_call_open(jitsi_timeout, now_ms) {
                ClientAction::OpenVideo
            } else {
                ClientAction::CallEnded
            }
        }
        "createLivechatCall" => ClientAction::OpenVideo,
        _ => ClientAction::ServerOnly,
    }
}

fn ejson_millis(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => iso_millis(text),
        Value::Object(obj) => match obj.get("$date")? {
            Value::Number(number) => number.as_i64(),
            Value::String(text) => iso_millis(text),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddp::method_call;

    #[test]
    fn array_and_object_links_keep_the_click_key() {
        let array = json!({
            "actionLinks": [
                {"icon": "icon-videocam", "i18nLabel": "Accept", "method_id": "createLivechatCall", "params": ""},
                {"icon": "icon-cancel", "label": "No thanks", "method_id": "denyLivechatCall"}
            ]
        });
        let links = action_links(&array);
        assert_eq!(links[0].id, "0");
        assert_eq!(links[0].label_key, "Accept");
        assert_eq!(links[0].icon, "icon-videocam");
        assert_eq!(links[0].method_id, "createLivechatCall");
        assert_eq!(links[1].id, "1");
        assert_eq!(links[1].label, "No thanks");
        assert!(links[1].label_key.is_empty());

        let object = json!({
            "actionLinks": {
                "join": {"label": "Click to Join!", "method_id": "joinJitsiCall"}
            }
        });
        let links = action_links(&object);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].id, "join");
        assert_eq!(links[0].label, "Click to Join!");
        assert!(action_links(&json!({})).is_empty());
        assert!(action_links(&json!({"actionLinks": {}})).is_empty());
    }

    #[test]
    fn handler_frame_and_jitsi_timeout() {
        assert_eq!(
            method_call("c1", "actionLinkHandler", action_link_params("0", "MSG")),
            json!({"msg":"method","id":"c1","method":"actionLinkHandler","params":["0","MSG"]})
        );
        let now = 1_700_000_000_000;
        assert!(!jitsi_call_open(None, now));
        assert!(!jitsi_call_open(Some(&json!(now)), now));
        assert!(jitsi_call_open(Some(&json!({"$date": now + 35_000})), now));
        assert!(jitsi_call_open(
            Some(&json!("2026-11-25T00:00:35.000Z")),
            iso_millis("2026-11-25T00:00:00.000Z").unwrap()
        ));
        assert_eq!(
            client_action("joinJitsiCall", Some(&json!({"$date": now + 1})), now),
            ClientAction::OpenVideo
        );
        assert_eq!(
            client_action("joinJitsiCall", None, now),
            ClientAction::CallEnded
        );
        assert_eq!(
            client_action("createLivechatCall", None, now),
            ClientAction::OpenVideo
        );
        assert_eq!(
            client_action("denyLivechatCall", None, now),
            ClientAction::ServerOnly
        );
    }
}
