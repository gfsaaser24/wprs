//! Port of `wp-includes/class-wp-token-map.php` (`WP_Token_Map`).

use std::cmp::Ordering;
use std::collections::BTreeMap;

/// WordPress `WP_Token_Map` class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WpTokenMap {
    key_length: usize,
    groups: Vec<u8>,
    large_words: Vec<Vec<u8>>,
    small_words: Vec<u8>,
    small_mappings: Vec<Vec<u8>>,
}

/// Precomputed table state passed to [`WpTokenMap::from_precomputed_table`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrecomputedTokenMapState {
    pub storage_version: String,
    pub key_length: usize,
    pub groups: Vec<u8>,
    pub large_words: Vec<Vec<u8>>,
    pub small_words: Vec<u8>,
    pub small_mappings: Vec<Vec<u8>>,
}

impl WpTokenMap {
    pub const STORAGE_VERSION: &'static str = "6.6.0-trunk";
    pub const MAX_LENGTH: usize = 256;

    /// `WP_Token_Map::from_array( array $mappings, int $key_length = 2 )`.
    pub fn from_array(mappings: &[(Vec<u8>, Vec<u8>)], key_length: usize) -> Option<Self> {
        let mut map_dedup: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        for (k, v) in mappings {
            map_dedup.insert(k.clone(), v.clone());
        }
        type GroupEntries = Vec<(Vec<u8>, Vec<u8>)>;
        let mut groups: BTreeMap<Vec<u8>, GroupEntries> = BTreeMap::new();
        let mut shorts: Vec<Vec<u8>> = Vec::new();

        for (word, mapping) in &map_dedup {
            if word.len() >= Self::MAX_LENGTH || mapping.len() >= Self::MAX_LENGTH {
                return None;
            }
            if key_length >= word.len() {
                shorts.push(word.clone());
            } else {
                let group = word[..key_length].to_vec();
                groups
                    .entry(group)
                    .or_default()
                    .push((word[key_length..].to_vec(), mapping.clone()));
            }
        }

        shorts.sort_by(|a, b| Self::longest_first_then_alphabetical(a, b));
        for list in groups.values_mut() {
            list.sort_by(|a, b| Self::longest_first_then_alphabetical(&a.0, &b.0));
        }

        let mut small_words = Vec::new();
        let mut small_mappings = Vec::new();
        for word in &shorts {
            small_words.extend_from_slice(word);
            let pad = (key_length + 1).saturating_sub(word.len());
            small_words.extend(std::iter::repeat_n(0u8, pad));
            small_mappings.push(map_dedup[word].clone());
        }

        let mut groups_bytes = Vec::new();
        let mut large_words = Vec::new();
        for (group_key, items) in groups {
            groups_bytes.extend_from_slice(&group_key);
            groups_bytes.push(0u8);

            let mut group_bytes = Vec::new();
            for (word, mapping) in items {
                group_bytes.push(word.len() as u8);
                group_bytes.extend_from_slice(&word);
                group_bytes.push(mapping.len() as u8);
                group_bytes.extend_from_slice(&mapping);
            }
            large_words.push(group_bytes);
        }

        Some(Self {
            key_length,
            groups: groups_bytes,
            large_words,
            small_words,
            small_mappings,
        })
    }

    /// `WP_Token_Map::from_precomputed_table( $state )`.
    pub fn from_precomputed_table(state: PrecomputedTokenMapState) -> Option<Self> {
        if state.storage_version != Self::STORAGE_VERSION {
            return None;
        }
        Some(Self {
            key_length: state.key_length,
            groups: state.groups,
            large_words: state.large_words,
            small_words: state.small_words,
            small_mappings: state.small_mappings,
        })
    }

    /// Returns the internal state for round-trip tests.
    pub fn state(&self) -> PrecomputedTokenMapState {
        PrecomputedTokenMapState {
            storage_version: Self::STORAGE_VERSION.to_string(),
            key_length: self.key_length,
            groups: self.groups.clone(),
            large_words: self.large_words.clone(),
            small_words: self.small_words.clone(),
            small_mappings: self.small_mappings.clone(),
        }
    }

    /// `WP_Token_Map::contains( string $word, string $case_sensitivity = 'case-sensitive' )`.
    pub fn contains(&self, word: &[u8], case_sensitivity: &str) -> bool {
        if word.contains(&0u8) {
            return false;
        }
        let ignore_case = case_sensitivity == "ascii-case-insensitive";

        if self.key_length >= word.len() {
            if self.small_words.is_empty() {
                return false;
            }
            let mut term = word.to_vec();
            let pad = (self.key_length + 1).saturating_sub(term.len());
            term.extend(std::iter::repeat_n(0u8, pad));
            return find_subslice(&self.small_words, &term, ignore_case).is_some();
        }

        let group_key = &word[..self.key_length];
        let Some(group_at) = find_subslice(&self.groups, group_key, ignore_case) else {
            return false;
        };
        let group = &self.large_words[group_at / (self.key_length + 1)];
        let slug = &word[self.key_length..];
        let mut at = 0usize;
        while at < group.len() {
            let token_len = group[at] as usize;
            at += 1;
            let token = &group[at..at + token_len];
            at += token_len;
            let mapping_len = group[at] as usize;
            at += 1;
            if token_len == slug.len() && bytes_eq(token, slug, ignore_case) {
                return true;
            }
            at += mapping_len;
        }
        false
    }

    /// `WP_Token_Map::read_token( string $text, int $offset = 0, &$matched_token_byte_length = null, $case_sensitivity = 'case-sensitive' )`.
    pub fn read_token(
        &self,
        text: &[u8],
        offset: usize,
        case_sensitivity: &str,
    ) -> Option<(Vec<u8>, usize)> {
        let ignore_case = case_sensitivity == "ascii-case-insensitive";
        if offset >= text.len() {
            return None;
        }
        if text.len() > self.key_length && offset + self.key_length <= text.len() {
            let group_key = &text[offset..offset + self.key_length];
            if group_key.contains(&0u8) {
                return None;
            }
            if let Some(group_at) = find_subslice(&self.groups, group_key, ignore_case) {
                let group = &self.large_words[group_at / (self.key_length + 1)];
                let mut at = 0usize;
                while at < group.len() {
                    let token_len = group[at] as usize;
                    at += 1;
                    let token = &group[at..at + token_len];
                    at += token_len;
                    let mapping_len = group[at] as usize;
                    at += 1;
                    let mapping = &group[at..at + mapping_len];
                    at += mapping_len;

                    let rest_start = offset + self.key_length;
                    if rest_start + token_len <= text.len()
                        && bytes_eq(
                            &text[rest_start..rest_start + token_len],
                            token,
                            ignore_case,
                        )
                    {
                        return Some((mapping.to_vec(), self.key_length + token_len));
                    }
                }
            }
        }

        if !self.small_words.is_empty() {
            self.read_small_token(text, offset, case_sensitivity)
        } else {
            None
        }
    }

    /// `WP_Token_Map::read_small_token(...)`.
    pub fn read_small_token(
        &self,
        text: &[u8],
        offset: usize,
        case_sensitivity: &str,
    ) -> Option<(Vec<u8>, usize)> {
        let ignore_case = case_sensitivity == "ascii-case-insensitive";
        if offset >= text.len() {
            return None;
        }
        let end = (offset + self.key_length).min(text.len());
        let search_text: Vec<u8> = if ignore_case {
            text[offset..end]
                .iter()
                .map(|b| b.to_ascii_uppercase())
                .collect()
        } else {
            text[offset..end].to_vec()
        };
        if search_text.is_empty() {
            return None;
        }
        let starting_char = search_text[0];
        let stride = self.key_length + 1;
        let mut at = 0usize;
        while at < self.small_words.len() {
            let c0 = self.small_words[at];
            if starting_char != c0 && (!ignore_case || c0.to_ascii_uppercase() != starting_char) {
                at += stride;
                continue;
            }
            let mut matched = true;
            let mut adjust = 1usize;
            while adjust < self.key_length {
                let sw = self.small_words[at + adjust];
                if sw == 0 {
                    return Some((self.small_mappings[at / stride].clone(), adjust));
                }
                if adjust >= search_text.len() {
                    matched = false;
                    break;
                }
                let sc = search_text[adjust];
                if sc != sw && (!ignore_case || sw.to_ascii_uppercase() != sc) {
                    matched = false;
                    break;
                }
                adjust += 1;
            }
            if matched {
                return Some((self.small_mappings[at / stride].clone(), adjust));
            }
            at += stride;
        }
        None
    }

    /// `WP_Token_Map::to_array()`.
    pub fn to_array(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        let mut tokens = Vec::new();
        let stride = self.key_length + 1;
        let mut at = 0usize;
        let mut small_idx = 0usize;
        while at < self.small_words.len() {
            let slice = &self.small_words[at..at + stride];
            let trimmed_len = slice.iter().rposition(|&b| b != 0).map_or(0, |pos| pos + 1);
            tokens.push((
                slice[..trimmed_len].to_vec(),
                self.small_mappings[small_idx].clone(),
            ));
            small_idx += 1;
            at += stride;
        }

        for (index, group) in self.large_words.iter().enumerate() {
            let prefix_start = index * stride;
            // Matches pinned WP 7.1.4 line 665: substr($this->groups, $index * ($this->key_length + 1), 2)
            let prefix_len = 2.min(self.groups.len().saturating_sub(prefix_start));
            let prefix = &self.groups[prefix_start..prefix_start + prefix_len];
            let mut gat = 0usize;
            while gat < group.len() {
                let klen = group[gat] as usize;
                gat += 1;
                let mut key = prefix.to_vec();
                key.extend_from_slice(&group[gat..gat + klen]);
                gat += klen;
                let vlen = group[gat] as usize;
                gat += 1;
                let value = group[gat..gat + vlen].to_vec();
                gat += vlen;
                tokens.push((key, value));
            }
        }
        tokens
    }

    /// `WP_Token_Map::precomputed_php_source_table( string $indent = "\t" )`.
    pub fn precomputed_php_source_table(&self, indent: &str) -> String {
        let i1 = indent.to_string();
        let i2 = format!("{i1}{indent}");
        let i3 = format!("{i2}{indent}");

        let mut output = String::new();
        output.push_str("WP_Token_Map::from_precomputed_table(\n");
        output.push_str(&format!("{i1}array(\n"));
        output.push_str(&format!(
            "{i2}\"storage_version\" => \"{}\",\n",
            Self::STORAGE_VERSION
        ));
        output.push_str(&format!("{i2}\"key_length\" => {},\n", self.key_length));

        let groups_str = String::from_utf8_lossy(&self.groups).replace('\0', "\\x00");
        output.push_str(&format!("{i2}\"groups\" => \"{groups_str}\",\n"));
        output.push_str(&format!("{i2}\"large_words\" => array(\n"));

        for (index, prefix_bytes) in self.groups.split(|&b| b == 0).enumerate() {
            if prefix_bytes.is_empty() {
                break;
            }
            let prefix = String::from_utf8_lossy(prefix_bytes);
            let group = &self.large_words[index];
            let mut comment_line = format!("{i3}//");
            let mut data_line = format!("{i3}\"");
            let mut at = 0usize;
            while at < group.len() {
                let token_len = group[at] as usize;
                at += 1;
                let token = String::from_utf8_lossy(&group[at..at + token_len]);
                at += token_len;
                let mapping_len = group[at] as usize;
                at += 1;
                let mapping_raw = &group[at..at + mapping_len];
                at += mapping_len;

                let escaped = escape_mapping(mapping_raw);
                comment_line.push_str(&format!(" {prefix}{token}[{escaped}]"));
                data_line.push_str(&format!(
                    "\\x{token_len:02x}{token}\\x{mapping_len:02x}{escaped}"
                ));
            }
            comment_line.push_str(".\n");
            data_line.push_str("\",\n");
            output.push_str(&comment_line);
            output.push_str(&data_line);
        }

        output.push_str(&format!("{i2}),\n"));
        let small_text = String::from_utf8_lossy(&self.small_words).replace('\0', "\\x00");
        output.push_str(&format!("{i2}\"small_words\" => \"{small_text}\",\n"));
        output.push_str(&format!("{i2}\"small_mappings\" => array(\n"));
        for mapping in &self.small_mappings {
            let ms = String::from_utf8_lossy(mapping);
            output.push_str(&format!("{i3}\"{ms}\",\n"));
        }
        output.push_str(&format!("{i2})\n"));
        output.push_str(&format!("{i1})\n"));
        output.push(')');
        output
    }

    /// `WP_Token_Map::longest_first_then_alphabetical( string $a, string $b )`.
    pub fn longest_first_then_alphabetical(a: &[u8], b: &[u8]) -> Ordering {
        if a == b {
            return Ordering::Equal;
        }
        if a.len() != b.len() {
            return b.len().cmp(&a.len());
        }
        a.cmp(b)
    }
}

fn escape_mapping(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) <= 0x1f => out.push_str(&format!("\\x{:x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn bytes_eq(a: &[u8], b: &[u8], ignore_case: bool) -> bool {
    if ignore_case {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8], ignore_case: bool) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|w| bytes_eq(w, needle, ignore_case))
}
