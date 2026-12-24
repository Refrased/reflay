//! Minecraft `latest.log` chat-line parsing.
//!
//! Handles vanilla/Forge lines:
//!   [12:34:56] [Client thread/INFO]: [CHAT] ONLINE: a, b, c
//! Lunar-style prefixes (extra bracketed segments, [CHAT] elsewhere)
//! and bare chat text. Colour codes (§x) and ANSI escapes are stripped.
//!
//! Honest limitation (also in README): Hypixel obfuscates pregame player
//! names, so the roster really loads from `/who` after the game starts
//! plus join/quit lines. This parser does not pretend otherwise.

#[derive(Clone, Debug, PartialEq)]
pub enum LogEvent {
    /// `/who` response — replace the roster with these names.
    Who(Vec<String>),
    Join(String),
    Quit(String),
    /// Victim was final-killed. Killer if the line named one.
    FinalKill { victim: String, killer: Option<String> },
    BedDestroyed { team: String, destroyer: Option<String> },
    /// Names from a `/party list` response.
    Party(Vec<String>),
    /// Another player said your IGN in chat.
    Mention { sender: String },
    /// Bedwars game is starting — prompt the user to type /who.
    GameStart,
    /// Joined a game server (Sending you to mini...) — /who soon.
    GameJoin,
    /// Back in a lobby — roster can clear.
    Lobby,
}

/// Strip § colour codes and ANSI escape sequences.
pub fn strip_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '§' => {
                // Skip the code character that follows.
                let _ = chars.next();
            }
            '\u{1b}' => {
                // Skip CSI sequence: ESC [ ... final byte @-~
                if chars.peek() == Some(&'[') {
                    chars.next();
                    for c2 in chars.by_ref() {
                        if ('@'..='~').contains(&c2) {
                            break;
                        }
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Extract the chat message from a raw log line, if it is one.
/// Returns None for non-chat log noise (rendering, sound, etc.) when a
/// recognisable log prefix exists but carries no [CHAT] marker; bare
/// lines are returned as-is so plain fixtures also parse.
pub fn chat_text(raw_line: &str) -> Option<String> {
    let line = strip_codes(raw_line);
    let line = line.trim_end_matches(['\r', '\n']).trim();
    if line.is_empty() {
        return None;
    }
    if let Some(idx) = line.rfind("[CHAT]") {
        let msg = line[idx + "[CHAT]".len()..].trim();
        if msg.is_empty() {
            return None;
        }
        return Some(msg.to_string());
    }
    // Looks like a timestamped log line but no [CHAT] -> not chat.
    if line.starts_with('[') && line.contains("]:") {
        return None;
    }
    Some(line.to_string())
}

fn is_valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 16
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// First whitespace-separated token, if it looks like a Minecraft name.
fn first_name_token(msg: &str) -> Option<String> {
    let tok = msg.split_whitespace().next()?;
    let tok = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    if is_valid_name(tok) {
        Some(tok.to_string())
    } else {
        None
    }
}

/// Strip a leading rank bracket like "[MVP++] " / "[VIP] " from a name
/// segment, returning the bare name if valid.
fn bare_name(segment: &str) -> Option<String> {
    let mut s = segment.trim();
    // Remove rank brackets and party symbols.
    while s.starts_with('[') {
        if let Some(end) = s.find(']') {
            s = s[end + 1..].trim();
        } else {
            break;
        }
    }
    let tok = s
        .split_whitespace()
        .next()?
        .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    if is_valid_name(tok) {
        Some(tok.to_string())
    } else {
        None
    }
}

fn parse_party_line(msg: &str) -> Option<Vec<String>> {
    let lower = msg.to_ascii_lowercase();
    let is_party = lower.starts_with("party leader:")
        || lower.starts_with("party moderators:")
        || lower.starts_with("party members:")
        || lower.starts_with("party members (");
    if !is_party {
        return None;
    }
    let after_colon = msg.split_once(':')?.1;
    let mut names = Vec::new();
    // Entries are separated by ● (and sometimes commas).
    for part in after_colon.split(['●', ',']) {
        if let Some(name) = bare_name(part) {
            names.push(name);
        }
    }
    if names.is_empty() {
        None
    } else {
        Some(names)
    }
}

/// Split a player-chat line into (sender, message). Handles:
///   "[MVP++] Name: hello"   "Name: hello"   "Party > [MVP+] Name: hi"
///   "Guild > Name: hi"      "[VIP] Name » hello"
fn split_chat(msg: &str) -> Option<(String, String)> {
    let mut rest = msg.trim();
    // Channel prefixes: "Party > ", "Guild > ", "Co-op > ", "From ", "To "
    for prefix in ["Party > ", "Guild > ", "Co-op > ", "From ", "To "] {
        if let Some(stripped) = rest.strip_prefix(prefix) {
            rest = stripped.trim();
            break;
        }
    }
    // Find ": " or " » " separating sender from body. Sender side must
    // reduce to a valid name (after rank brackets).
    let (sender_part, body) = if let Some((a, b)) = rest.split_once(": ") {
        (a, b)
    } else if let Some((a, b)) = rest.split_once(" » ") {
        (a, b)
    } else {
        return None;
    };
    // Sender part may include a guild tag etc after the name; bare_name
    // takes the first token after rank brackets.
    let sender = bare_name(sender_part)?;
    // Reject system lines that happen to contain ": " (e.g. "ONLINE: ...",
    // "BED DESTRUCTION > ..." handled earlier, URLs, etc.). A real sender
    // segment is short: rank bracket + name (+ optional tag).
    if sender_part.split_whitespace().count() > 3 {
        return None;
    }
    Some((sender, body.trim().to_string()))
}

fn contains_word(haystack_lower: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find(needle_lower) {
        let i = start + pos;
        let before_ok = i == 0
            || !haystack_lower[..i]
                .chars()
                .last()
                .map(|c| c.is_ascii_alphanumeric() || c == '_')
                .unwrap_or(false);
        let after_idx = i + needle_lower.len();
        let after_ok = after_idx >= haystack_lower.len()
            || !haystack_lower[after_idx..]
                .chars()
                .next()
                .map(|c| c.is_ascii_alphanumeric() || c == '_')
                .unwrap_or(false);
        if before_ok && after_ok {
            return true;
        }
        start = i + needle_lower.len();
    }
    false
}

/// Parse one raw log line into an event. `own_ign` enables mention
/// detection; pass "" to disable.
pub fn parse_line(raw_line: &str, own_ign: &str) -> Option<LogEvent> {
    let msg = chat_text(raw_line)?;
    parse_message(&msg, own_ign)
}

/// Parse an already-extracted chat message.
pub fn parse_message(msg: &str, own_ign: &str) -> Option<LogEvent> {
    let msg = msg.trim();

    // /who response
    if let Some(rest) = msg.strip_prefix("ONLINE:") {
        let names: Vec<String> = rest
            .split(',')
            .filter_map(|part| bare_name(part))
            .collect();
        if !names.is_empty() {
            return Some(LogEvent::Who(names));
        }
        return None;
    }

    // Bed destruction: "BED DESTRUCTION > Red Bed was destroyed by Name!"
    if msg.starts_with("BED DESTRUCTION") {
        let team = msg
            .split('>')
            .nth(1)
            .map(|s| s.trim())
            .and_then(|s| s.split_whitespace().next())
            .unwrap_or("?")
            .to_string();
        let destroyer = msg
            .split("destroyed by ")
            .nth(1)
            .and_then(|s| first_name_token(s));
        return Some(LogEvent::BedDestroyed { team, destroyer });
    }

    // Final kill: "Victim was killed by Killer. FINAL KILL!" and variants
    // ("was shot by", "was thrown off a cliff by", "fell into the void"
    // with FINAL KILL, etc.). Victim is the first token.
    if msg.contains("FINAL KILL") {
        if let Some(victim) = first_name_token(msg) {
            let killer = ["killed by ", "shot by ", "thrown off a cliff by ", "by "]
                .iter()
                .find_map(|pat| msg.split(pat).nth(1))
                .and_then(|s| first_name_token(s))
                .filter(|k| k != &victim);
            return Some(LogEvent::FinalKill { victim, killer });
        }
        return None;
    }

    // Join / quit (pregame + in-game). "Name has joined (3/16)!"
    if let Some((name, _)) = msg.split_once(" has joined (") {
        if let Some(name) = bare_name(name) {
            return Some(LogEvent::Join(name));
        }
    }
    if let Some((name, _)) = msg.split_once(" has quit!") {
        if let Some(name) = bare_name(name) {
            return Some(LogEvent::Quit(name));
        }
    }

    // Party list lines.
    if let Some(names) = parse_party_line(msg) {
        return Some(LogEvent::Party(names));
    }

    // Game start prompts.
    if msg.contains("Protect your bed and destroy the enemy beds")
        || msg.contains("The game starts in 1 second")
        || msg.starts_with("Teaming is not allowed in Solo mode")
    {
        return Some(LogEvent::GameStart);
    }

    // Server transfers / lobby returns.
    let lower = msg.to_ascii_lowercase();
    if lower.contains("sending you to") {
        if lower.contains("lobby") {
            return Some(LogEvent::Lobby);
        }
        return Some(LogEvent::GameJoin);
    }
    if (lower.starts_with("you joined") && lower.contains("lobby"))
        || lower.contains("welcome to hypixel")
    {
        return Some(LogEvent::Lobby);
    }

    // Chat mention of own IGN by someone else.
    if !own_ign.is_empty() {
        if let Some((sender, body)) = split_chat(msg) {
            if !sender.eq_ignore_ascii_case(own_ign)
                && contains_word(&body.to_ascii_lowercase(), &own_ign.to_ascii_lowercase())
            {
                return Some(LogEvent::Mention { sender });
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREFIX: &str = "[12:34:56] [Client thread/INFO]: [CHAT] ";

    #[test]
    fn who_response_vanilla_and_lunar() {
        let line = format!("{PREFIX}ONLINE: Steve, Alex_99, [MVP+] CoolGuy, xX_sniper_Xx");
        assert_eq!(
            parse_line(&line, ""),
            Some(LogEvent::Who(vec![
                "Steve".into(),
                "Alex_99".into(),
                "CoolGuy".into(),
                "xX_sniper_Xx".into()
            ]))
        );
        // Lunar-style: extra segments before [CHAT].
        let lunar = "[12:34:56] [main/INFO] [LC] [CHAT] ONLINE: Steve, Alex";
        assert_eq!(
            parse_line(lunar, ""),
            Some(LogEvent::Who(vec!["Steve".into(), "Alex".into()]))
        );
        // Colour codes inside names list.
        let coloured = format!("{PREFIX}§aONLINE: §fSteve§7, §fAlex");
        assert_eq!(
            parse_line(&coloured, ""),
            Some(LogEvent::Who(vec!["Steve".into(), "Alex".into()]))
        );
    }

    #[test]
    fn join_and_quit() {
        assert_eq!(
            parse_line(&format!("{PREFIX}Steve has joined (3/16)!"), ""),
            Some(LogEvent::Join("Steve".into()))
        );
        assert_eq!(
            parse_line(&format!("{PREFIX}[MVP++] Steve has joined (16/16)!"), ""),
            Some(LogEvent::Join("Steve".into()))
        );
        assert_eq!(
            parse_line(&format!("{PREFIX}Steve has quit!"), ""),
            Some(LogEvent::Quit("Steve".into()))
        );
    }

    #[test]
    fn final_kill_variants() {
        assert_eq!(
            parse_line(
                &format!("{PREFIX}Victim99 was killed by KillerX. FINAL KILL!"),
                ""
            ),
            Some(LogEvent::FinalKill {
                victim: "Victim99".into(),
                killer: Some("KillerX".into())
            })
        );
        assert_eq!(
            parse_line(&format!("{PREFIX}Victim99 fell into the void. FINAL KILL!"), ""),
            Some(LogEvent::FinalKill {
                victim: "Victim99".into(),
                killer: None
            })
        );
        // Normal (non-final) kill is not an event.
        assert_eq!(
            parse_line(&format!("{PREFIX}Victim99 was killed by KillerX."), ""),
            None
        );
    }

    #[test]
    fn bed_destruction() {
        assert_eq!(
            parse_line(
                &format!("{PREFIX}BED DESTRUCTION > Red Bed was destroyed by Steve!"),
                ""
            ),
            Some(LogEvent::BedDestroyed {
                team: "Red".into(),
                destroyer: Some("Steve".into())
            })
        );
    }

    #[test]
    fn party_list() {
        assert_eq!(
            parse_line(&format!("{PREFIX}Party Leader: [MVP+] Steve ●"), ""),
            Some(LogEvent::Party(vec!["Steve".into()]))
        );
        assert_eq!(
            parse_line(
                &format!("{PREFIX}Party Members: [VIP] Alex ● Bob_1 ● [MVP++] Carol ●"),
                ""
            ),
            Some(LogEvent::Party(vec![
                "Alex".into(),
                "Bob_1".into(),
                "Carol".into()
            ]))
        );
        assert_eq!(
            parse_line(&format!("{PREFIX}Party Moderators: Dave ●"), ""),
            Some(LogEvent::Party(vec!["Dave".into()]))
        );
    }

    #[test]
    fn mention_detection() {
        assert_eq!(
            parse_line(&format!("{PREFIX}[MVP+] Steve: refrased queue doubles?"), "refrased"),
            Some(LogEvent::Mention {
                sender: "Steve".into()
            })
        );
        // Own message mentioning self does not count.
        assert_eq!(
            parse_line(&format!("{PREFIX}[MVP+] refrased: refrased is me"), "refrased"),
            None
        );
        // Substring of a longer word does not count.
        assert_eq!(
            parse_line(&format!("{PREFIX}Steve: unrefrasedx lol"), "refrased"),
            None
        );
        // Party chat mention counts, sender parsed after prefix.
        assert_eq!(
            parse_line(&format!("{PREFIX}Party > [VIP] Alex: refrased ready up"), "refrased"),
            Some(LogEvent::Mention {
                sender: "Alex".into()
            })
        );
        // Disabled when own_ign empty.
        assert_eq!(
            parse_line(&format!("{PREFIX}Steve: refrased hi"), ""),
            None
        );
    }

    #[test]
    fn game_start_and_lobby() {
        assert_eq!(
            parse_line(
                &format!("{PREFIX}Protect your bed and destroy the enemy beds. Upgrade yourself and your team by collecting Iron, Gold, Emerald and Diamond from generators to access powerful upgrades."),
                ""
            ),
            Some(LogEvent::GameStart)
        );
        assert_eq!(
            parse_line(&format!("{PREFIX}Sending you to mini123A!"), ""),
            Some(LogEvent::GameJoin)
        );
        assert_eq!(
            parse_line(&format!("{PREFIX}Sending you to lobby..."), ""),
            Some(LogEvent::Lobby)
        );
        assert_eq!(
            parse_line(&format!("{PREFIX}You joined Steve's lobby!"), ""),
            Some(LogEvent::Lobby)
        );
    }

    #[test]
    fn non_chat_log_noise_ignored() {
        assert_eq!(
            parse_line("[12:34:56] [Client thread/INFO]: Setting user: Steve", ""),
            None
        );
        assert_eq!(parse_line("", ""), None);
        assert_eq!(
            parse_line(&format!("{PREFIX}Steve: gg"), "refrased"),
            None
        );
    }
}
