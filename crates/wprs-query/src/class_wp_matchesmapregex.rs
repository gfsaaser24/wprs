//! Port of `wp-includes/class-wp-matchesmapregex.php` (`WP_MatchesMapRegex`).

/// WordPress `WP_MatchesMapRegex` helper class.
#[derive(Debug, Clone)]
pub struct WpMatchesMapRegex {
    matches: Vec<Vec<u8>>,
    subject: String,
    pub output: String,
}

impl WpMatchesMapRegex {
    /// `WP_MatchesMapRegex::__construct( $subject, $matches )`.
    pub fn new(subject: &str, matches: Vec<Vec<u8>>) -> Self {
        let mut me = Self {
            matches,
            subject: subject.to_string(),
            output: String::new(),
        };
        me.output = me.map_subject();
        me
    }

    /// `WP_MatchesMapRegex::apply( $subject, $matches )`.
    pub fn apply(subject: &str, matches: &[Vec<u8>]) -> String {
        Self::new(subject, matches.to_vec()).output
    }

    /// `WP_MatchesMapRegex::_map()`.
    pub fn map_subject(&self) -> String {
        let mut out = String::new();
        let mut rest = self.subject.as_str();
        while let Some(at) = rest.find("$matches[") {
            let after = &rest[at + 9..];
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            let valid = !digits.is_empty()
                && !digits.starts_with('0')
                && after[digits.len()..].starts_with(']');
            if valid {
                out.push_str(&rest[..at]);
                let token = &rest[at..at + 9 + digits.len() + 1];
                out.push_str(&self.callback(token));
                rest = &after[digits.len() + 1..];
            } else {
                out.push_str(&rest[..at + 9]);
                rest = after;
            }
        }
        out.push_str(rest);
        out
    }

    /// `WP_MatchesMapRegex::callback( $matches )`.
    pub fn callback(&self, token: &str) -> String {
        let Some(inner) = token
            .strip_prefix("$matches[")
            .and_then(|s| s.strip_suffix(']'))
        else {
            return String::new();
        };
        let Ok(index) = inner.parse::<usize>() else {
            return String::new();
        };
        match self.matches.get(index) {
            Some(m) => {
                String::from_utf8_lossy(&wprs_formatting::query_arg::urlencode(m)).into_owned()
            }
            None => String::new(),
        }
    }
}
