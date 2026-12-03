//! WP_HTML_Token, WP_HTML_Stack_Event, WP_HTML_Open_Elements,
//! WP_HTML_Active_Formatting_Elements and WP_HTML_Processor_State.
//!
//! Tokens are shared (`Rc`) the way PHP shares objects. PHP releases a
//! token's bookmark in `__destruct`; here `Drop` queues the bookmark name and
//! the processor flushes the queue before it observes bookmarks.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub type ReleaseQueue = Rc<RefCell<Vec<Vec<u8>>>>;
pub type Tok = Rc<Token>;

#[derive(Debug)]
pub struct Token {
    pub bookmark_name: Option<Vec<u8>>,
    pub node_name: Vec<u8>,
    pub has_self_closing_flag: bool,
    namespace: Cell<&'static str>,
    integration_node_type: Cell<Option<&'static str>>,
    on_destroy: Option<ReleaseQueue>,
}

impl Token {
    pub fn new(
        bookmark_name: Option<&[u8]>,
        node_name: &[u8],
        has_self_closing_flag: bool,
        on_destroy: Option<ReleaseQueue>,
    ) -> Tok {
        Rc::new(Self {
            bookmark_name: bookmark_name.map(<[u8]>::to_vec),
            node_name: node_name.to_vec(),
            has_self_closing_flag,
            namespace: Cell::new("html"),
            integration_node_type: Cell::new(None),
            on_destroy,
        })
    }

    /// `clone $token` followed by resetting `bookmark_name` and `on_destroy`.
    pub fn detached_clone(&self, bookmark_name: Option<&[u8]>) -> Tok {
        let token = Self::new(
            bookmark_name,
            &self.node_name,
            self.has_self_closing_flag,
            None,
        );
        token.namespace.set(self.namespace.get());
        token
            .integration_node_type
            .set(self.integration_node_type.get());
        token
    }

    pub fn namespace(&self) -> &'static str {
        self.namespace.get()
    }
    pub fn set_namespace(&self, namespace: &'static str) {
        self.namespace.set(namespace);
    }

    /// `WP_HTML_Token::__wakeup()`
    pub fn wakeup() -> Result<(), (&'static str, &'static str)> {
        Err((
            "LogicException",
            "WP_HTML_Token should never be unserialized",
        ))
    }
    pub fn integration_node_type(&self) -> Option<&'static str> {
        self.integration_node_type.get()
    }
    pub fn set_integration_node_type(&self, kind: Option<&'static str>) {
        self.integration_node_type.set(kind);
    }
    /// `"{$namespace} {$node_name}"` for foreign elements, the bare name for HTML.
    pub fn namespaced_eq(&self, name: &[u8]) -> bool {
        let ns = self.namespace.get();
        if ns == "html" {
            self.node_name == name
        } else {
            name.len() == ns.len() + 1 + self.node_name.len()
                && name.starts_with(ns.as_bytes())
                && name[ns.len()] == b' '
                && name[ns.len() + 1..] == self.node_name[..]
        }
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        if let (Some(queue), Some(name)) = (&self.on_destroy, &self.bookmark_name) {
            queue.borrow_mut().push(name.clone());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Push,
    Pop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    Real,
    Virtual,
}

#[derive(Debug, Clone)]
pub struct StackEvent {
    pub token: Tok,
    pub operation: Operation,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertionMode {
    Initial,
    BeforeHtml,
    BeforeHead,
    InHead,
    InHeadNoscript,
    AfterHead,
    InBody,
    InTable,
    InTableText,
    InCaption,
    InColumnGroup,
    InTableBody,
    InRow,
    InCell,
    InSelect,
    InSelectInTable,
    InTemplate,
    AfterBody,
    InFrameset,
    AfterFrameset,
    AfterAfterBody,
    AfterAfterFrameset,
}

impl InsertionMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Initial => "insertion-mode-initial",
            Self::BeforeHtml => "insertion-mode-before-html",
            Self::BeforeHead => "insertion-mode-before-head",
            Self::InHead => "insertion-mode-in-head",
            Self::InHeadNoscript => "insertion-mode-in-head-noscript",
            Self::AfterHead => "insertion-mode-after-head",
            Self::InBody => "insertion-mode-in-body",
            Self::InTable => "insertion-mode-in-table",
            Self::InTableText => "insertion-mode-in-table-text",
            Self::InCaption => "insertion-mode-in-caption",
            Self::InColumnGroup => "insertion-mode-in-column-group",
            Self::InTableBody => "insertion-mode-in-table-body",
            Self::InRow => "insertion-mode-in-row",
            Self::InCell => "insertion-mode-in-cell",
            Self::InSelect => "insertion-mode-in-select",
            Self::InSelectInTable => "insertion-mode-in-select-in-table",
            Self::InTemplate => "insertion-mode-in-template",
            Self::AfterBody => "insertion-mode-after-body",
            Self::InFrameset => "insertion-mode-in-frameset",
            Self::AfterFrameset => "insertion-mode-after-frameset",
            Self::AfterAfterBody => "insertion-mode-after-after-body",
            Self::AfterAfterFrameset => "insertion-mode-after-after-frameset",
        }
    }
}

pub const H1_THROUGH_H6: &[u8] = b"(internal: H1 through H6 - do not use)";

const SCOPE_BASE: &[&[u8]] = &[
    b"APPLET",
    b"CAPTION",
    b"HTML",
    b"TABLE",
    b"TD",
    b"TH",
    b"MARQUEE",
    b"OBJECT",
    b"SELECT",
    b"TEMPLATE",
    b"math MI",
    b"math MO",
    b"math MN",
    b"math MS",
    b"math MTEXT",
    b"math ANNOTATION-XML",
    b"svg FOREIGNOBJECT",
    b"svg DESC",
    b"svg TITLE",
];
const SCOPE_LIST_ITEM: &[&[u8]] = &[
    b"APPLET",
    b"BUTTON",
    b"CAPTION",
    b"HTML",
    b"TABLE",
    b"TD",
    b"TH",
    b"MARQUEE",
    b"OBJECT",
    b"OL",
    b"SELECT",
    b"TEMPLATE",
    b"UL",
    b"math MI",
    b"math MO",
    b"math MN",
    b"math MS",
    b"math MTEXT",
    b"math ANNOTATION-XML",
    b"svg FOREIGNOBJECT",
    b"svg DESC",
    b"svg TITLE",
];
const SCOPE_BUTTON: &[&[u8]] = &[
    b"APPLET",
    b"BUTTON",
    b"CAPTION",
    b"HTML",
    b"TABLE",
    b"TD",
    b"TH",
    b"MARQUEE",
    b"OBJECT",
    b"SELECT",
    b"TEMPLATE",
    b"math MI",
    b"math MO",
    b"math MN",
    b"math MS",
    b"math MTEXT",
    b"math ANNOTATION-XML",
    b"svg FOREIGNOBJECT",
    b"svg DESC",
    b"svg TITLE",
];
const SCOPE_TABLE: &[&[u8]] = &[b"HTML", b"TABLE", b"TEMPLATE"];

/// The names for which push and pop reset `has_p_in_button_scope`.
const BUTTON_SCOPE_RESET: &[&[u8]] = &[
    b"APPLET",
    b"BUTTON",
    b"CAPTION",
    b"HTML",
    b"TABLE",
    b"TD",
    b"TH",
    b"MARQUEE",
    b"OBJECT",
    b"SELECT",
    b"TEMPLATE",
    b"math MI",
    b"math MO",
    b"math MN",
    b"math MS",
    b"math MTEXT",
    b"math ANNOTATION-XML",
    b"svg FOREIGNOBJECT",
    b"svg DESC",
    b"svg TITLE",
];

pub fn is_h1_to_h6(name: &[u8]) -> bool {
    matches!(name, b"H1" | b"H2" | b"H3" | b"H4" | b"H5" | b"H6")
}

/// WP_HTML_Open_Elements without the push/pop handlers, which the processor
/// runs around [`OpenElements::push`] and [`OpenElements::pop_raw`].
#[derive(Debug, Default)]
pub struct OpenElements {
    pub stack: Vec<Tok>,
    has_p_in_button_scope: bool,
}

impl OpenElements {
    /// `WP_HTML_Open_Elements::has_element_in_select_scope( string $tag_name )` (deprecated 7.1.0).
    pub fn has_element_in_select_scope(&self, _tag_name: &[u8]) -> bool {
        false
    }

    /// `WP_HTML_Open_Elements::__wakeup()`
    pub fn wakeup() -> Result<(), (&'static str, &'static str)> {
        Err((
            "LogicException",
            "WP_HTML_Open_Elements should never be unserialized",
        ))
    }

    /// 1-based, from the bottom of the stack.
    pub fn at(&self, nth: usize) -> Option<Tok> {
        if nth == 0 {
            return None;
        }
        self.stack.get(nth - 1).cloned()
    }

    pub fn contains(&self, node_name: &[u8]) -> bool {
        self.stack
            .iter()
            .rev()
            .any(|item| item.namespace() == "html" && item.node_name == node_name)
    }

    pub fn contains_node(&self, token: &Tok) -> bool {
        self.stack.iter().rev().any(|item| Rc::ptr_eq(item, token))
    }

    pub fn count(&self) -> usize {
        self.stack.len()
    }

    pub fn current_node(&self) -> Option<Tok> {
        self.stack.last().cloned()
    }

    pub fn current_node_is(&self, identity: &[u8]) -> bool {
        let Some(current) = self.stack.last() else {
            return false;
        };
        let name = &current.node_name;
        name == identity
            || (identity == b"#doctype" && name == b"html")
            || (identity == b"#tag" && !name.is_empty() && name.iter().all(u8::is_ascii_uppercase))
    }

    pub fn has_element_in_specific_scope(
        &self,
        tag_name: &[u8],
        termination_list: &[&[u8]],
    ) -> bool {
        for node in self.stack.iter().rev() {
            if node.namespaced_eq(tag_name) {
                return true;
            }
            if tag_name == H1_THROUGH_H6
                && [&b"H1"[..], b"H2", b"H3", b"H4", b"H5", b"H6"]
                    .iter()
                    .any(|n| node.namespaced_eq(n))
            {
                return true;
            }
            if termination_list.iter().any(|n| node.namespaced_eq(n)) {
                return false;
            }
        }
        false
    }

    pub fn has_element_in_scope(&self, tag_name: &[u8]) -> bool {
        self.has_element_in_specific_scope(tag_name, SCOPE_BASE)
    }
    pub fn has_element_in_list_item_scope(&self, tag_name: &[u8]) -> bool {
        self.has_element_in_specific_scope(tag_name, SCOPE_LIST_ITEM)
    }
    pub fn has_element_in_button_scope(&self, tag_name: &[u8]) -> bool {
        self.has_element_in_specific_scope(tag_name, SCOPE_BUTTON)
    }
    pub fn has_element_in_table_scope(&self, tag_name: &[u8]) -> bool {
        self.has_element_in_specific_scope(tag_name, SCOPE_TABLE)
    }
    pub fn has_p_in_button_scope(&self) -> bool {
        self.has_p_in_button_scope
    }

    pub fn after_element_push(&mut self, item: &Token) {
        if BUTTON_SCOPE_RESET.iter().any(|n| item.namespaced_eq(n)) {
            self.has_p_in_button_scope = false;
        } else if item.namespaced_eq(b"P") {
            self.has_p_in_button_scope = true;
        }
    }

    pub fn after_element_pop(&mut self, item: &Token) {
        if item.namespaced_eq(b"P") || BUTTON_SCOPE_RESET.iter().any(|n| item.namespaced_eq(n)) {
            self.has_p_in_button_scope = self.has_element_in_button_scope(b"P");
        }
    }
}

/// WP_HTML_Active_Formatting_Elements
#[derive(Debug, Default)]
pub struct ActiveFormattingElements {
    pub stack: Vec<Tok>,
}

impl ActiveFormattingElements {
    pub fn contains_node(&self, token: &Token) -> bool {
        self.stack
            .iter()
            .rev()
            .any(|item| token.bookmark_name == item.bookmark_name)
    }
    pub fn count(&self) -> usize {
        self.stack.len()
    }
    pub fn current_node(&self) -> Option<Tok> {
        self.stack.last().cloned()
    }
    pub fn insert_marker(&mut self) {
        self.stack.push(Token::new(None, b"marker", false, None));
    }
    pub fn push(&mut self, token: Tok) {
        self.stack.push(token);
    }
    pub fn remove_node(&mut self, token: &Token) -> bool {
        if let Some(position) = self
            .stack
            .iter()
            .rposition(|item| token.bookmark_name == item.bookmark_name)
        {
            self.stack.remove(position);
            return true;
        }
        false
    }
    pub fn clear_up_to_last_marker(&mut self) {
        while let Some(item) = self.stack.pop() {
            if item.node_name == b"marker" {
                break;
            }
        }
    }
}

#[derive(Debug)]
pub struct ProcessorState {
    pub stack_of_template_insertion_modes: Vec<InsertionMode>,
    pub open: OpenElements,
    pub active: ActiveFormattingElements,
    pub current_token: Option<Tok>,
    pub insertion_mode: InsertionMode,
    pub encoding: Option<&'static str>,
    pub encoding_confidence: &'static str,
    pub head_element: Option<Tok>,
    pub form_element: Option<Tok>,
    pub frameset_ok: bool,
}

impl Default for ProcessorState {
    fn default() -> Self {
        Self {
            stack_of_template_insertion_modes: Vec::new(),
            open: OpenElements::default(),
            active: ActiveFormattingElements::default(),
            current_token: None,
            insertion_mode: InsertionMode::Initial,
            encoding: None,
            encoding_confidence: "tentative",
            head_element: None,
            form_element: None,
            frameset_ok: true,
        }
    }
}
