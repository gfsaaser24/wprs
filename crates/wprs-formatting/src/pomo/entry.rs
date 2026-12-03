//! Port of `wp-includes/pomo/entry.php` (`Translation_Entry`).

/// Encapsulates a translatable string (`Translation_Entry`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TranslationEntry {
    pub is_plural: bool,
    pub context: Option<String>,
    pub singular: Option<String>,
    pub plural: Option<String>,
    pub translations: Vec<String>,
    pub translator_comments: String,
    pub extracted_comments: String,
    pub references: Vec<String>,
    pub flags: Vec<String>,
}

/// Optional constructor arguments matching `Translation_Entry::__construct( $args = array() )`.
#[derive(Debug, Clone, Default)]
pub struct TranslationEntryArgs {
    pub is_plural: Option<bool>,
    pub context: Option<String>,
    pub singular: Option<String>,
    pub plural: Option<String>,
    pub translations: Option<Vec<String>>,
    pub translator_comments: Option<String>,
    pub extracted_comments: Option<String>,
    pub references: Option<Vec<String>>,
    pub flags: Option<Vec<String>>,
}

pub(crate) fn php_truthy(s: &str) -> bool {
    !s.is_empty() && s != "0"
}

impl TranslationEntry {
    /// `Translation_Entry::__construct( $args = array() )`.
    pub fn new(args: TranslationEntryArgs) -> Self {
        let mut entry = Self::default();
        if args.singular.is_none() {
            return entry;
        }
        entry.singular = args.singular;
        if let Some(v) = args.is_plural {
            entry.is_plural = v;
        }
        if let Some(v) = args.context {
            entry.context = Some(v);
        }
        if let Some(v) = args.plural {
            if php_truthy(&v) {
                entry.is_plural = true;
            }
            entry.plural = Some(v);
        }
        if let Some(v) = args.translations {
            entry.translations = v;
        }
        if let Some(v) = args.translator_comments {
            entry.translator_comments = v;
        }
        if let Some(v) = args.extracted_comments {
            entry.extracted_comments = v;
        }
        if let Some(v) = args.references {
            entry.references = v;
        }
        if let Some(v) = args.flags {
            entry.flags = v;
        }
        entry
    }

    /// PHP4 constructor `Translation_Entry::Translation_Entry( $args = array() )`.
    pub fn translation_entry_php4(args: TranslationEntryArgs) -> Self {
        Self::new(args)
    }

    /// `Translation_Entry::key()`.
    pub fn key(&self) -> Option<String> {
        let singular = self.singular.as_deref()?;
        let raw = match self.context.as_deref() {
            Some(ctx) if php_truthy(ctx) => format!("{ctx}\x04{singular}"),
            _ => singular.to_string(),
        };
        Some(raw.replace("\r\n", "\n").replace('\r', "\n"))
    }

    /// `Translation_Entry::merge_with( &$other )`.
    pub fn merge_with(&mut self, other: &Self) {
        self.flags = unique_merge(&self.flags, &other.flags);
        self.references = unique_merge(&self.references, &other.references);
        if self.extracted_comments != other.extracted_comments {
            self.extracted_comments.push_str(&other.extracted_comments);
        }
    }
}

fn unique_merge(a: &[String], b: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    for item in a.iter().chain(b.iter()) {
        if !out.contains(item) {
            out.push(item.clone());
        }
    }
    out
}
