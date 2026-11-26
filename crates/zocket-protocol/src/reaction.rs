//! Who reacted, from `message.js` `reactions()` and `.people`.
//!
//! The tooltip is the first 15 names (`you` for the viewer, `@user` otherwise),
//! joined with commas. Fifteen or fewer replace the last comma with `and`.
//! More than fifteen append `And_more` instead. The first letter is upper case
//! when the line does not start with `@`. The gray half is
//! `Reacted_with` lowercased, then the `:emoji:` key.

/// The two halves of `.people`: the bold names, and the gray reaction phrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionTip {
    pub people: String,
    pub tail: String,
}

/// `message.js` `reactions()`. `you`, `and_word`, `and_more`, and `reacted_with`
/// are the i18n strings before this function lowercases them. `and_more` still
/// contains `__length__`. `emoji` is the reaction key, colons included.
pub fn reaction_tip(
    usernames: &[&str],
    me: &str,
    you: &str,
    and_word: &str,
    and_more: &str,
    reacted_with: &str,
    emoji: &str,
) -> ReactionTip {
    let total = usernames.len();
    let you_lower = you.to_lowercase();
    let mut people = usernames
        .iter()
        .take(15)
        .map(|username| {
            if *username == me {
                you_lower.clone()
            } else {
                format!("@{username}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    if total > 15 {
        let more = and_more
            .replace("__length__", &(total - 15).to_string())
            .to_lowercase();
        people = format!("{people} {more}");
    } else if let Some((head, last)) = people.rsplit_once(',') {
        people = format!("{head} {and_word}{last}");
    }
    if !people.starts_with('@') {
        people = capitalize_first(&people);
    }
    ReactionTip {
        people,
        tail: format!(" {} {emoji}", reacted_with.to_lowercase()),
    }
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tip(names: &[&str], me: &str) -> ReactionTip {
        reaction_tip(
            names,
            me,
            "You",
            "and",
            "And __length__ more",
            "Reacted with",
            ":smile:",
        )
    }

    #[test]
    fn the_viewer_is_you_and_the_last_name_uses_and() {
        let one = tip(&["me"], "me");
        assert_eq!(one.people, "You");
        assert_eq!(one.tail, " reacted with :smile:");

        let two = tip(&["me", "alice"], "me");
        assert_eq!(two.people, "You and @alice");

        let three = tip(&["alice", "me", "bob"], "me");
        assert_eq!(three.people, "@alice, you and @bob");

        let others = tip(&["alice", "bob"], "me");
        assert_eq!(others.people, "@alice and @bob");
    }

    #[test]
    fn more_than_fifteen_names_say_and_more() {
        let owned: Vec<String> = (0..16).map(|n| format!("u{n}")).collect();
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let tip = reaction_tip(
            &refs,
            "me",
            "You",
            "and",
            "And __length__ more",
            "Reacted with",
            ":joy:",
        );
        assert!(tip.people.starts_with("@u0, @u1, "));
        assert!(tip.people.ends_with("@u14 and 1 more"));
        assert!(!tip.people.contains("@u15"));
        assert!(!tip.people.contains(" and @u14"));
        assert_eq!(tip.tail, " reacted with :joy:");
    }

    #[test]
    fn the_viewer_first_of_a_long_list_is_capitalized() {
        let mut names = vec!["me"];
        names.extend((0..15).map(|_| "ada"));
        let tip = tip(&names, "me");
        assert!(tip.people.starts_with("You, @ada, "));
        assert!(tip.people.ends_with("and 1 more"));
    }

    #[test]
    fn japanese_labels_stay_in_the_same_places() {
        let tip = reaction_tip(
            &["me", "alice"],
            "me",
            "あなた",
            "と",
            "さらに __length__",
            "がリアクションしています",
            ":smile:",
        );
        assert_eq!(tip.people, "あなた と @alice");
        assert_eq!(tip.tail, " がリアクションしています :smile:");

        let mut names = vec!["ada"; 16];
        names[0] = "me";
        let long = reaction_tip(
            &names,
            "me",
            "あなた",
            "と",
            "さらに __length__",
            "がリアクションしています",
            ":ok_hand:",
        );
        assert!(long.people.starts_with("あなた, "));
        assert!(long.people.ends_with("さらに 1"));
    }
}
