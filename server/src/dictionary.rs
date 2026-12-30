//! The user's dictionary: `dictionary.txt` next to the exe, one `heard = right` per line, `#` for comments.
//! Read again for every clip, so an edit counts from the next one.
use std::path::PathBuf;

pub struct Dictionary {
    /// Heard words (lower case) and what to write instead; the longest first.
    entries: Vec<(Vec<String>, String)>,
}

fn path() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name("dictionary.txt"))
}

/// The word inside a token, without the punctuation around it: (before, word, after).
fn split(token: &str) -> (&str, &str, &str) {
    let start = token.find(char::is_alphanumeric).unwrap_or(token.len());
    let end = token.rfind(char::is_alphanumeric).map_or(start, |i| i + token[i..].chars().next().unwrap().len_utf8());
    (&token[..start], &token[start..end], &token[end..])
}

impl Dictionary {
    pub fn load() -> Dictionary {
        Dictionary::parse(&path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default())
    }

    fn parse(text: &str) -> Dictionary {
        let mut entries: Vec<(Vec<String>, String)> = text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .filter_map(|line| line.split_once('='))
            .map(|(heard, right)| {
                let words = heard.split_whitespace().map(|w| split(w).1.to_lowercase()).collect();
                (words, right.trim().to_string())
            })
            .filter(|(heard, right): &(Vec<String>, String)| !heard.is_empty() && !right.is_empty())
            .collect();
        // a right word heard in the wrong case ("rust") is corrected too
        let own_case: Vec<_> = entries.iter().map(|(_, right)| (right.split_whitespace().map(str::to_lowercase).collect(), right.clone())).collect();
        entries.extend(own_case);
        entries.sort_by_key(|(heard, _)| std::cmp::Reverse(heard.len()));
        Dictionary { entries }
    }

    /// The right words, for the recognizer to lean towards.
    pub fn hints(&self) -> Vec<&str> {
        let mut hints: Vec<&str> = self.entries.iter().map(|(_, right)| right.as_str()).collect();
        hints.sort();
        hints.dedup();
        hints
    }

    /// `text` with every heard phrase replaced. Whole words only, any case; the punctuation around a phrase stays.
    pub fn fix(&self, text: &str) -> String {
        let tokens: Vec<&str> = text.split_whitespace().collect();
        let parts: Vec<_> = tokens.iter().map(|t| split(t)).collect();
        let lower: Vec<String> = parts.iter().map(|p| p.1.to_lowercase()).collect();
        let (mut out, mut at) = (Vec::new(), 0);
        while at < tokens.len() {
            let hit = self.entries.iter().find(|(heard, _)| {
                let end = at + heard.len();
                // punctuation inside the phrase means these are not one phrase
                lower.get(at..end) == Some(heard)
                    && (at..end).all(|i| (i == at || parts[i].0.is_empty()) && (i + 1 == end || parts[i].2.is_empty()))
            });
            match hit {
                Some((heard, right)) => {
                    let mut right = right.clone();
                    let starts = at == 0 || parts[at - 1].2.ends_with(['.', '?', '!']);
                    if starts && parts[at].1.starts_with(char::is_uppercase) {
                        let first = right.remove(0);
                        right = first.to_uppercase().chain(right.chars()).collect();
                    }
                    out.push(format!("{}{right}{}", parts[at].0, parts[at + heard.len() - 1].2));
                    at += heard.len();
                }
                None => {
                    out.push(tokens[at].to_string());
                    at += 1;
                }
            }
        }
        out.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::Dictionary;

    #[test]
    fn fixes_whole_phrases_only() {
        let d = Dictionary::parse("# x\nPasel = Paseo\nba xeo = Paseo\nplace in = plugin\nlúc idol = lúc idle\n = a\nb =\n");
        assert_eq!(d.fix("Mở pasel, rồi (Ba xeo) lên."), "Mở Paseo, rồi (Paseo) lên.");
        assert_eq!(d.fix("Lúc idol thì idol hát"), "Lúc idle thì idol hát");
        assert_eq!(d.fix("place, in Paselo ba"), "place, in Paselo ba");
        assert_eq!(d.fix("cái PLUGIN của paseo"), "cái plugin của Paseo");
        assert_eq!(d.fix(""), "");
    }
}
