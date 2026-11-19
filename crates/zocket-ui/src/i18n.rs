//! Strings the window shows. Japanese comes from Rocket.Chat 0.74.3
//! `packages/rocketchat-i18n/i18n/ja.i18n.json` and from
//! Rocket.Chat.Electron 2.17.11 `src/i18n/lang/ja.i18n.json`.
//! The menu bar itself keeps those labels in `ui/app.slint`.

pub fn use_japanese() -> bool {
    if std::env::var("ZOCKET_LANG")
        .map(|value| value.eq_ignore_ascii_case("ja"))
        .unwrap_or(false)
    {
        return true;
    }
    let lang = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    if lang.to_lowercase().starts_with("ja") {
        return true;
    }
    os_japanese()
}

fn os_japanese() -> bool {
    #[cfg(windows)]
    {
        return unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x11;
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

pub fn section(english: &str, ja: bool) -> &'static str {
    if !ja {
        return match english {
            "Private Groups" => "Private Groups",
            "Direct Messages" => "Direct Messages",
            "Favorites" => "Favorites",
            "Unread" => "Unread",
            _ => "Channels",
        };
    }
    match english {
        "Private Groups" => "プライベートグループ",
        "Direct Messages" => "ダイレクトメッセージ",
        "Favorites" => "お気に入り",
        "Unread" => "未読",
        _ => "チャンネル",
    }
}

pub struct Chrome {
    pub placeholder: &'static str,
    pub login: &'static str,
    pub register: &'static str,
    pub forgot: &'static str,
    pub user_field: &'static str,
    pub password_field: &'static str,
    pub server_field: &'static str,
}

pub fn chrome(ja: bool) -> Chrome {
    if ja {
        Chrome {
            placeholder: "メッセージ",
            login: "ログイン",
            register: "新しいアカウントを登録",
            forgot: "パスワードをお忘れですか?",
            user_field: "メールまたはユーザー名",
            password_field: "パスワード",
            server_field: "サーバーのURLを入力してください",
        }
    } else {
        Chrome {
            placeholder: "Message",
            login: "Login",
            register: "Register a new account",
            forgot: "Forgot your password?",
            user_field: "Email or username",
            password_field: "Password",
            server_field: "Enter your server URL",
        }
    }
}

pub fn notice(id: &str, ja: bool) -> &'static str {
    match (id, ja) {
        ("devtools", true) => "このネイティブクライアントにウェブ開発ツールはありません",
        ("devtools", false) => "This native client has no web developer tools",
        ("audio", true) => "音声メッセージはまだ接続していません",
        ("audio", false) => "Audio messages are not wired yet",
        ("certificates", true) => "保存した証明書はありません",
        ("certificates", false) => "No saved certificates",
        ("about", true) => "zocket — Rocket.Chat 0.74.3 クライアント。Slint を使用。",
        ("about", false) => "zocket — a Rocket.Chat 0.74.3 client, built with Slint.",
        (_, true) => "この項目はまだ接続していません",
        _ => "This item is not wired yet",
    }
}

#[cfg(test)]
mod tests {
    use super::{chrome, section};

    #[test]
    fn japanese_sidebar_matches_0743() {
        assert_eq!(section("Channels", true), "チャンネル");
        assert_eq!(section("Private Groups", true), "プライベートグループ");
        assert_eq!(section("Direct Messages", true), "ダイレクトメッセージ");
        assert_eq!(section("Favorites", true), "お気に入り");
        assert_eq!(section("Unread", true), "未読");
    }

    #[test]
    fn japanese_composer_and_login_match_0743() {
        let text = chrome(true);
        assert_eq!(text.placeholder, "メッセージ");
        assert_eq!(text.login, "ログイン");
        assert_eq!(text.register, "新しいアカウントを登録");
        assert_eq!(text.forgot, "パスワードをお忘れですか?");
        assert_eq!(text.password_field, "パスワード");
    }
}
