//! Share location, as `messageBoxActions.js` `share-location` does in 0.74.3.
//!
//! The item is shown when `MapView_Enabled` is on, `MapView_GMapsAPIKey` is
//! non-empty, and `RocketChat.Geolocation` holds a position (`navigator.geolocation`
//! on the web client). Confirm calls DDP `sendMessage` with an empty `msg` and
//! `location: { type: "Point", coordinates: [longitude, latitude] }`.
//! `mapview.js` then draws a Google static map, or the `Shared_Location` link
//! when the key is empty.

use serde_json::{json, Value};

/// A WGS84 point. GeoJSON stores longitude first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoPoint {
    pub latitude: f64,
    pub longitude: f64,
}

/// `Geolocation.get() !== false` together with the two MapView settings.
pub fn share_available(enabled: bool, api_key: &str, position: Option<GeoPoint>) -> bool {
    enabled && !api_key.is_empty() && position.is_some()
}

/// `Meteor.call('sendMessage', { _id, rid, msg: '', location })`.
pub fn location_params(id: &str, room_id: &str, point: GeoPoint) -> Value {
    json!([{
        "_id": id,
        "rid": room_id,
        "msg": "",
        "location": {
            "type": "Point",
            "coordinates": [point.longitude, point.latitude],
        },
    }])
}

/// `message.location.coordinates` as `[longitude, latitude]`.
pub fn message_point(value: &Value) -> Option<GeoPoint> {
    let coords = value.pointer("/location/coordinates")?.as_array()?;
    let longitude = number(coords.first()?)?;
    let latitude = number(coords.get(1)?)?;
    if !longitude.is_finite() || !latitude.is_finite() {
        return None;
    }
    Some(GeoPoint {
        latitude,
        longitude,
    })
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|n| n as f64))
        .or_else(|| value.as_u64().map(|n| n as f64))
}

/// What `MapView` writes into `message.html`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedPlace {
    /// `https://maps.google.com/maps?daddr=lat,lng`.
    pub href: String,
    /// Static map URL. Empty when `MapView_GMapsAPIKey` is empty, which draws
    /// the `Shared_Location` link instead of an image.
    pub image: String,
}

pub fn shared_place(point: GeoPoint, api_key: &str) -> SharedPlace {
    SharedPlace {
        href: maps_link(point),
        image: if api_key.is_empty() {
            String::new()
        } else {
            static_map(point, api_key, 250, 250)
        },
    }
}

/// The confirm dialog's preview (`size=500x250`).
pub fn preview_map(point: GeoPoint, api_key: &str) -> String {
    static_map(point, api_key, 500, 250)
}

pub fn maps_link(point: GeoPoint) -> String {
    format!(
        "https://maps.google.com/maps?daddr={},{}",
        coord(point.latitude),
        coord(point.longitude)
    )
}

fn static_map(point: GeoPoint, api_key: &str, width: u32, height: u32) -> String {
    format!(
        "https://maps.googleapis.com/maps/api/staticmap?zoom=14&size={width}x{height}&markers=color:gray%7Clabel:%7C{},{}&key={api_key}",
        coord(point.latitude),
        coord(point.longitude)
    )
}

/// The same decimal text JavaScript interpolates into the map URL.
fn coord(value: f64) -> String {
    let mut text = format!("{value}");
    if text.contains('e') || text.contains('E') {
        text = format!("{value:.10}");
        while text.contains('.') && text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokyo() -> GeoPoint {
        GeoPoint {
            latitude: 35.5,
            longitude: 139.25,
        }
    }

    #[test]
    fn the_menu_needs_the_setting_a_key_and_a_position() {
        let point = tokyo();
        assert!(!share_available(false, "test-key", Some(point)));
        assert!(!share_available(true, "", Some(point)));
        assert!(!share_available(true, "test-key", None));
        assert!(share_available(true, "test-key", Some(point)));
        assert!(share_available(true, " ", Some(point)));
    }

    #[test]
    fn send_message_is_a_geojson_point_with_longitude_first() {
        assert_eq!(
            location_params("MID", "RID", tokyo()),
            json!([{
                "_id": "MID",
                "rid": "RID",
                "msg": "",
                "location": {
                    "type": "Point",
                    "coordinates": [139.25, 35.5],
                },
            }])
        );
    }

    #[test]
    fn the_map_urls_match_mapview_and_the_share_dialog() {
        let point = tokyo();
        let place = shared_place(point, "test-key");
        assert_eq!(place.href, "https://maps.google.com/maps?daddr=35.5,139.25");
        assert_eq!(
            place.image,
            "https://maps.googleapis.com/maps/api/staticmap?zoom=14&size=250x250&markers=color:gray%7Clabel:%7C35.5,139.25&key=test-key"
        );
        assert_eq!(
            preview_map(point, "test-key"),
            "https://maps.googleapis.com/maps/api/staticmap?zoom=14&size=500x250&markers=color:gray%7Clabel:%7C35.5,139.25&key=test-key"
        );
        let link = shared_place(point, "");
        assert!(link.image.is_empty());
        assert_eq!(link.href, place.href);
    }

    #[test]
    fn a_message_point_reads_geojson_and_ignores_a_broken_one() {
        let raw = json!({
            "location": { "type": "Point", "coordinates": [139.25, 35.5] }
        });
        assert_eq!(message_point(&raw), Some(tokyo()));
        assert_eq!(
            message_point(&json!({"location": {"coordinates": [1, 2, 3]}})),
            Some(GeoPoint {
                latitude: 2.0,
                longitude: 1.0
            })
        );
        assert_eq!(message_point(&json!({"msg": "hi"})), None);
        assert_eq!(
            message_point(&json!({"location": {"coordinates": ["x", 1]}})),
            None
        );
    }
}
