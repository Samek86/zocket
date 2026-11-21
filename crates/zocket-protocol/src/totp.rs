//! Account security calls from `packages/rocketchat-2fa` at tag 0.74.3.
//!
//! The page calls `2fa:enable`, `2fa:validateTempToken`, `2fa:disable`,
//! `2fa:regenerateCodes` and `2fa:checkCodesRemaining`. Login retries with
//! `code`, which `loginCompatibility` rewrites to `{ totp: { code, login } }`.

use serde_json::{json, Value};

/// `2fa:enable` result: the base32 secret and the otpauth URL drawn as a QR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpSetup {
    pub secret: String,
    pub url: String,
}

pub fn totp_setup(value: &Value) -> Option<TotpSetup> {
    let secret = value.get("secret")?.as_str()?.trim().to_string();
    let url = value.get("url")?.as_str()?.trim().to_string();
    if secret.is_empty() || url.is_empty() {
        return None;
    }
    Some(TotpSetup { secret, url })
}

/// `2fa:validateTempToken` and `2fa:regenerateCodes` return `{ codes }` when
/// the token was accepted. A rejected token is `null` / `false`, not an error.
pub fn backup_codes(value: &Value) -> Option<Vec<String>> {
    let codes = value.get("codes")?.as_array()?;
    let out: Vec<String> = codes
        .iter()
        .filter_map(|code| code.as_str().map(str::to_string))
        .filter(|code| !code.is_empty())
        .collect();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// `2fa:checkCodesRemaining` → `{ remaining }`.
pub fn codes_remaining(value: &Value) -> Option<i64> {
    value.get("remaining").and_then(Value::as_i64)
}

/// True when the method result means "the code was not accepted".
pub fn totp_rejected(value: &Value) -> bool {
    value.is_null() || value.as_bool() == Some(false)
}

/// `accountSecurity.js` `showBackupCodes`: four codes per line, a space after
/// each code, and a newline after every fourth while `index < 11`.
pub fn format_backup_codes(codes: &[String]) -> String {
    let mut out = String::new();
    for (index, value) in codes.iter().enumerate() {
        out.push_str(value);
        if (index + 1) % 4 == 0 && index < 11 {
            out.push('\n');
        } else {
            out.push(' ');
        }
    }
    out
}

/// Body of `POST /api/v1/login`. A non-empty `code` is the optional field
/// `loginCompatibility` turns into `{ totp: { code, login } }`.
pub fn login_payload(username: &str, password: &str, code: Option<&str>) -> Value {
    let mut body = json!({
        "username": username,
        "password": password,
    });
    if let Some(code) = code.map(str::trim).filter(|code| !code.is_empty()) {
        body["code"] = json!(code);
    }
    body
}

/// `read_json` surfaces the REST `error` field. `totp-required` is that code;
/// the DDP reason string is `TOTP Required`.
pub fn is_totp_required(text: &str) -> bool {
    text == "totp-required" || text == "TOTP Required"
}

/// A wrong authenticator or backup code. REST uses `totp-invalid`. The method
/// error code is `invalid-totp`, and the reason text is `TOTP Invalid`.
pub fn is_totp_invalid(text: &str) -> bool {
    text == "totp-invalid"
        || text == "invalid-totp"
        || text == "TOTP Invalid"
        || text.contains("invalid-totp")
        || text.contains("totp-invalid")
}

#[cfg(test)]
mod tests {
    use super::{
        backup_codes, codes_remaining, format_backup_codes, is_totp_invalid, is_totp_required,
        login_payload, totp_rejected, totp_setup,
    };
    use serde_json::json;

    #[test]
    fn enable_result_is_the_secret_and_otpauth_url() {
        let setup = totp_setup(&json!({
            "secret": "JBSWY3DPEHPK3PXP",
            "url": "otpauth://totp/Rocket.Chat:ada?secret=JBSWY3DPEHPK3PXP"
        }))
        .unwrap();
        assert_eq!(setup.secret, "JBSWY3DPEHPK3PXP");
        assert!(setup.url.contains("Rocket.Chat:ada"));
        assert!(totp_setup(&json!({"secret": "  ", "url": "x"})).is_none());
    }

    #[test]
    fn backup_codes_ignore_a_rejected_token() {
        assert!(backup_codes(&json!(null)).is_none());
        assert!(backup_codes(&json!(false)).is_none());
        assert!(totp_rejected(&json!(null)));
        assert!(totp_rejected(&json!(false)));
        assert!(!totp_rejected(&json!(1)));
        let codes = backup_codes(&json!({"codes": ["abcd1234", "", "efgh5678"]})).unwrap();
        assert_eq!(codes, vec!["abcd1234".to_string(), "efgh5678".to_string()]);
    }

    #[test]
    fn remaining_count_comes_from_check_codes_remaining() {
        assert_eq!(codes_remaining(&json!({"remaining": 12})), Some(12));
        assert_eq!(codes_remaining(&json!({})), None);
    }

    #[test]
    fn backup_code_layout_matches_account_security_js() {
        let codes: Vec<String> = (0..12).map(|n| format!("c{n:02}")).collect();
        let text = format_backup_codes(&codes);
        assert_eq!(text, "c00 c01 c02 c03\nc04 c05 c06 c07\nc08 c09 c10 c11 ");
    }

    #[test]
    fn login_body_adds_code_only_when_the_user_typed_one() {
        assert_eq!(
            login_payload("ada", "secret", None),
            json!({"username": "ada", "password": "secret"})
        );
        assert_eq!(
            login_payload("ada", "secret", Some("  ")),
            json!({"username": "ada", "password": "secret"})
        );
        assert_eq!(
            login_payload("ada", "secret", Some("123456")),
            json!({"username": "ada", "password": "secret", "code": "123456"})
        );
    }

    #[test]
    fn totp_login_errors_use_the_0743_codes() {
        assert!(is_totp_required("totp-required"));
        assert!(is_totp_required("TOTP Required"));
        assert!(!is_totp_required("Unauthorized"));
        assert!(is_totp_invalid("totp-invalid"));
        assert!(is_totp_invalid("invalid-totp"));
        assert!(is_totp_invalid("TOTP Invalid"));
        assert!(is_totp_invalid("[invalid-totp]"));
        assert!(!is_totp_invalid("totp-required"));
    }
}
