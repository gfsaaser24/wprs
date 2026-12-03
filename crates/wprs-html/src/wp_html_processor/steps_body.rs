//! Insertion mode "in body", "any other end tag" and the adoption agency.
use super::*;

impl Processor {
    pub(super) fn step_in_body(&mut self) -> Step {
        let (op, is_closer_parent) = self.op();
        let token_name = self.get_token_name().unwrap_or_default();
        match &op[..] {
            b"#text" => {
                if self.text_classification() == TextClassification::NullSequence {
                    return self.next_step(ProcessNextNode);
                }
                self.reconstruct_active_formatting_elements()?;
                if self.text_classification() == TextClassification::Generic {
                    self.state.frameset_ok = false;
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"#comment" | b"#funky-comment" | b"#presumptuous-tag" | b"#processing-instruction" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"html" => self.next_step(ProcessNextNode),
            b"+HTML" => self.next_step(ProcessNextNode),
            b"+BASE" | b"+BASEFONT" | b"+BGSOUND" | b"+LINK" | b"+META" | b"+NOFRAMES"
            | b"+SCRIPT" | b"+STYLE" | b"+TEMPLATE" | b"+TITLE" | b"-TEMPLATE" => {
                self.step_in_head()
            }
            b"+BODY" => {
                if self.state.open.count() == 1
                    || self
                        .state
                        .open
                        .at(2)
                        .map(|n| n.node_name.clone())
                        .as_deref()
                        != Some(b"BODY")
                    || self.state.open.contains(b"TEMPLATE")
                {
                    return self.next_step(ProcessNextNode);
                }
                self.state.frameset_ok = false;
                self.next_step(ProcessNextNode)
            }
            b"+FRAMESET" => {
                if self.state.open.count() == 1
                    || self
                        .state
                        .open
                        .at(2)
                        .map(|n| n.node_name.clone())
                        .as_deref()
                        != Some(b"BODY")
                    || !self.state.frameset_ok
                {
                    return self.next_step(ProcessNextNode);
                }
                self.bail("Cannot process non-ignored FRAMESET tags.")
            }
            b"-BODY" => {
                if !self.state.open.has_element_in_scope(b"BODY") {
                    return self.next_step(ProcessNextNode);
                }
                self.state.insertion_mode = InsertionMode::AfterBody;
                self.next_step(ProcessNextNode)
            }
            b"-HTML" => {
                if !self.state.open.has_element_in_scope(b"BODY") {
                    return self.next_step(ProcessNextNode);
                }
                self.state.insertion_mode = InsertionMode::AfterBody;
                self.next_step(ReprocessCurrentNode)
            }
            b"+ADDRESS" | b"+ARTICLE" | b"+ASIDE" | b"+BLOCKQUOTE" | b"+CENTER" | b"+DETAILS"
            | b"+DIALOG" | b"+DIR" | b"+DIV" | b"+DL" | b"+FIELDSET" | b"+FIGCAPTION"
            | b"+FIGURE" | b"+FOOTER" | b"+HEADER" | b"+HGROUP" | b"+MAIN" | b"+MENU" | b"+NAV"
            | b"+OL" | b"+P" | b"+SEARCH" | b"+SECTION" | b"+SUMMARY" | b"+UL" => {
                if self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+H1" | b"+H2" | b"+H3" | b"+H4" | b"+H5" | b"+H6" => {
                if self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                if self
                    .state
                    .open
                    .current_node()
                    .is_some_and(|n| is_h1_to_h6(&n.node_name))
                {
                    self.stack_pop();
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+PRE" | b"+LISTING" => {
                if self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.frameset_ok = false;
                Ok(true)
            }
            b"+FORM" => {
                let stack_contains_template = self.state.open.contains(b"TEMPLATE");
                if self.state.form_element.is_some() && !stack_contains_template {
                    return self.next_step(ProcessNextNode);
                }
                if self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                if !stack_contains_template {
                    self.state.form_element = Some(token);
                }
                Ok(true)
            }
            b"+DD" | b"+DT" | b"+LI" => {
                self.state.frameset_ok = false;
                let is_li = token_name == b"LI";
                let mut node = self.state.open.current_node();
                loop {
                    let Some(current) = node.clone() else { break };
                    let matches_list_item = if is_li {
                        current.node_name == b"LI"
                    } else {
                        current.node_name == b"DD" || current.node_name == b"DT"
                    };
                    if matches_list_item {
                        let node_name = if is_li {
                            b"LI".to_vec()
                        } else {
                            current.node_name.clone()
                        };
                        self.generate_implied_end_tags(Some(&node_name));
                        self.stack_pop_until(&node_name);
                        break;
                    }
                    if current.node_name != b"ADDRESS"
                        && current.node_name != b"DIV"
                        && current.node_name != b"P"
                        && Self::is_special_token(&current)
                    {
                        break;
                    }
                    match self.walk_up_above(&current).into_iter().next() {
                        Some(next) => node = Some(next),
                        // PHP would loop forever on the same node.
                        None => break,
                    }
                }
                if self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+PLAINTEXT" => {
                if self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                self.bail("Cannot process PLAINTEXT elements.")
            }
            b"+BUTTON" => {
                if self.state.open.has_element_in_scope(b"BUTTON") {
                    self.generate_implied_end_tags(None);
                    self.stack_pop_until(b"BUTTON");
                }
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.frameset_ok = false;
                Ok(true)
            }
            b"-ADDRESS" | b"-ARTICLE" | b"-ASIDE" | b"-BLOCKQUOTE" | b"-BUTTON" | b"-CENTER"
            | b"-DETAILS" | b"-DIALOG" | b"-DIR" | b"-DIV" | b"-DL" | b"-FIELDSET"
            | b"-FIGCAPTION" | b"-FIGURE" | b"-FOOTER" | b"-HEADER" | b"-HGROUP" | b"-LISTING"
            | b"-MAIN" | b"-MENU" | b"-NAV" | b"-OL" | b"-PRE" | b"-SEARCH" | b"-SECTION"
            | b"-SELECT" | b"-SUMMARY" | b"-UL" => {
                if !self.state.open.has_element_in_scope(&token_name) {
                    return self.next_step(ProcessNextNode);
                }
                self.generate_implied_end_tags(None);
                self.stack_pop_until(&token_name);
                Ok(true)
            }
            b"-FORM" => {
                if !self.state.open.contains(b"TEMPLATE") {
                    let node = self.state.form_element.clone();
                    let Some(node) = node else {
                        return self.next_step(ProcessNextNode);
                    };
                    if !self.state.open.has_element_in_scope(b"FORM") {
                        return self.next_step(ProcessNextNode);
                    }
                    self.state.form_element = None;
                    self.generate_implied_end_tags(None);
                    let is_current = self
                        .state
                        .open
                        .current_node()
                        .is_some_and(|c| Rc::ptr_eq(&c, &node));
                    if !is_current {
                        return self.bail(
                            "Cannot close a FORM when other elements remain open as this would throw off the breadcrumbs for the following tokens.",
                        );
                    }
                    self.stack_remove_node(&node);
                    Ok(true)
                } else {
                    if !self.state.open.has_element_in_scope(b"FORM") {
                        return self.next_step(ProcessNextNode);
                    }
                    self.generate_implied_end_tags(None);
                    self.stack_pop_until(b"FORM");
                    Ok(true)
                }
            }
            b"-P" => {
                if !self.state.open.has_p_in_button_scope() {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                }
                self.close_a_p_element();
                Ok(true)
            }
            b"-DD" | b"-DT" | b"-LI" => {
                if (token_name == b"LI" && !self.state.open.has_element_in_list_item_scope(b"LI"))
                    || (token_name != b"LI" && !self.state.open.has_element_in_scope(&token_name))
                {
                    return self.next_step(ProcessNextNode);
                }
                self.generate_implied_end_tags(Some(&token_name));
                self.stack_pop_until(&token_name);
                Ok(true)
            }
            b"-H1" | b"-H2" | b"-H3" | b"-H4" | b"-H5" | b"-H6" => {
                if !self.state.open.has_element_in_scope(H1_THROUGH_H6) {
                    return self.next_step(ProcessNextNode);
                }
                self.generate_implied_end_tags(None);
                self.stack_pop_until(H1_THROUGH_H6);
                Ok(true)
            }
            b"+A" => {
                let found = self
                    .state
                    .active
                    .stack
                    .iter()
                    .rev()
                    .find(|item| item.node_name == b"marker" || item.node_name == b"A")
                    .cloned();
                if let Some(item) = found
                    && item.node_name == b"A"
                {
                    self.run_adoption_agency_algorithm()?;
                    self.state.active.remove_node(&item);
                    self.stack_remove_node(&item);
                }
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.active.push(token);
                Ok(true)
            }
            b"+B" | b"+BIG" | b"+CODE" | b"+EM" | b"+FONT" | b"+I" | b"+S" | b"+SMALL"
            | b"+STRIKE" | b"+STRONG" | b"+TT" | b"+U" => {
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.active.push(token);
                Ok(true)
            }
            b"+NOBR" => {
                self.reconstruct_active_formatting_elements()?;
                if self.state.open.has_element_in_scope(b"NOBR") {
                    self.run_adoption_agency_algorithm()?;
                    self.reconstruct_active_formatting_elements()?;
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.active.push(token);
                Ok(true)
            }
            b"-A" | b"-B" | b"-BIG" | b"-CODE" | b"-EM" | b"-FONT" | b"-I" | b"-NOBR" | b"-S"
            | b"-SMALL" | b"-STRIKE" | b"-STRONG" | b"-TT" | b"-U" => {
                self.run_adoption_agency_algorithm()?;
                Ok(true)
            }
            b"+APPLET" | b"+MARQUEE" | b"+OBJECT" => {
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.active.insert_marker();
                self.state.frameset_ok = false;
                Ok(true)
            }
            b"-APPLET" | b"-MARQUEE" | b"-OBJECT" => {
                if !self.state.open.has_element_in_scope(&token_name) {
                    return self.next_step(ProcessNextNode);
                }
                self.generate_implied_end_tags(None);
                self.stack_pop_until(&token_name);
                self.state.active.clear_up_to_last_marker();
                Ok(true)
            }
            b"+TABLE" => {
                if !self.tp.quirks_mode() && self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.frameset_ok = false;
                self.state.insertion_mode = InsertionMode::InTable;
                Ok(true)
            }
            b"+AREA" | b"+BR" | b"+EMBED" | b"+IMG" | b"+KEYGEN" | b"+WBR" => {
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.frameset_ok = false;
                Ok(true)
            }
            b"+INPUT" => {
                if self
                    .context_node
                    .as_ref()
                    .is_some_and(|c| c.node_name == b"SELECT")
                {
                    return self.next_step(ProcessNextNode);
                }
                if self.state.open.has_element_in_scope(b"SELECT") {
                    self.stack_pop_until(b"SELECT");
                }
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                let hidden = matches!(
                    self.get_attribute(b"type"),
                    Some(Attribute::Value(v)) if v.eq_ignore_ascii_case(b"hidden")
                );
                if !hidden {
                    self.state.frameset_ok = false;
                }
                Ok(true)
            }
            b"+PARAM" | b"+SOURCE" | b"+TRACK" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+HR" => {
                if self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                if self.state.open.has_element_in_scope(b"SELECT") {
                    self.generate_implied_end_tags(None);
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.frameset_ok = false;
                Ok(true)
            }
            b"+IMAGE" => self.bail("Cannot process an IMAGE tag. (Don't ask.)"),
            b"+TEXTAREA" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.frameset_ok = false;
                Ok(true)
            }
            b"+XMP" => {
                if self.state.open.has_p_in_button_scope() {
                    self.close_a_p_element();
                }
                self.reconstruct_active_formatting_elements()?;
                self.state.frameset_ok = false;
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+IFRAME" => {
                self.state.frameset_ok = false;
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+NOEMBED" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+SELECT" => {
                if self
                    .context_node
                    .as_ref()
                    .is_some_and(|c| c.node_name == b"SELECT")
                {
                    return self.next_step(ProcessNextNode);
                }
                if self.state.open.has_element_in_scope(b"SELECT") {
                    self.stack_pop_until(b"SELECT");
                    return self.next_step(ProcessNextNode);
                }
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.frameset_ok = false;
                Ok(true)
            }
            b"+OPTION" => {
                if self.state.open.has_element_in_scope(b"SELECT") {
                    self.generate_implied_end_tags(Some(b"OPTGROUP"));
                } else if self.state.open.current_node_is(b"OPTION") {
                    self.stack_pop();
                }
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+OPTGROUP" => {
                if self.state.open.has_element_in_scope(b"SELECT") {
                    self.generate_implied_end_tags(None);
                } else if self.state.open.current_node_is(b"OPTION") {
                    self.stack_pop();
                }
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+RB" | b"+RTC" => {
                if self.state.open.has_element_in_scope(b"RUBY") {
                    self.generate_implied_end_tags(None);
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+RP" | b"+RT" => {
                if self.state.open.has_element_in_scope(b"RUBY") {
                    self.generate_implied_end_tags(Some(b"RTC"));
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"+MATH" | b"+SVG" => {
                self.reconstruct_active_formatting_elements()?;
                let token = self.current_token();
                token.set_namespace(if op == b"+MATH" { "math" } else { "svg" });
                self.insert_html_element(&token);
                if token.has_self_closing_flag {
                    self.stack_pop();
                }
                Ok(true)
            }
            b"+CAPTION" | b"+COL" | b"+COLGROUP" | b"+FRAME" | b"+HEAD" | b"+TBODY" | b"+TD"
            | b"+TFOOT" | b"+TH" | b"+THEAD" | b"+TR" => self.next_step(ProcessNextNode),
            _ => {
                if !is_closer_parent {
                    self.reconstruct_active_formatting_elements()?;
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    Ok(true)
                } else {
                    self.in_body_any_other_end_tag()
                }
            }
        }
    }

    pub(super) fn in_body_any_other_end_tag(&mut self) -> Step {
        let token_name = self.get_token_name().unwrap_or_default();
        // PHP's `$node` keeps the last item visited after the loop.
        let mut node: Option<Tok> = None;
        let nodes: Vec<Tok> = self.state.open.stack.iter().rev().cloned().collect();
        for item in nodes {
            node = Some(item.clone());
            if item.namespace() == "html" && token_name == item.node_name {
                break;
            }
            if Self::is_special_token(&item) {
                return self.next_step(ProcessNextNode);
            }
        }
        self.generate_implied_end_tags(Some(&token_name));
        while let Some(item) = self.state.open.stack.last().cloned() {
            self.stack_pop();
            if node.as_ref().is_some_and(|n| Rc::ptr_eq(n, &item)) {
                return Ok(true);
            }
        }
        self.bail("Should not have been able to reach end of \"any other end tag\" IN BODY processing. Check HTML API code.")
    }

    /// WP_HTML_Processor::run_adoption_agency_algorithm
    ///
    /// PHP wraps the steps in a loop of at most eight rounds (budget of 1000),
    /// but with its bailouts for the cases that would need a second round
    /// every path of the first round returns or bails, so the loop body runs
    /// once. The "looping required" bailout after the loop is unreachable.
    pub(super) fn run_adoption_agency_algorithm(&mut self) -> Result<(), Halt> {
        let subject = self.get_tag();
        let current_node = self.state.open.current_node();
        if let Some(current) = current_node
            && subject.as_ref() == Some(&current.node_name)
            && !self.state.active.contains_node(&current)
        {
            self.stack_pop();
            return Ok(());
        }

        let mut formatting_element: Option<Tok> = None;
        for item in self.state.active.stack.iter().rev() {
            if item.node_name == b"marker" {
                break;
            }
            if subject.as_ref() == Some(&item.node_name) {
                formatting_element = Some(item.clone());
                break;
            }
        }
        let Some(formatting_element) = formatting_element else {
            return self.bail("Cannot run adoption agency when \"any other end tag\" is required.");
        };
        if !self.state.open.contains_node(&formatting_element) {
            self.state.active.remove_node(&formatting_element);
            return Ok(());
        }
        if !self
            .state
            .open
            .has_element_in_scope(&formatting_element.node_name)
        {
            return Ok(());
        }
        let mut is_above_formatting_element = true;
        let mut furthest_block: Option<Tok> = None;
        for item in &self.state.open.stack {
            if is_above_formatting_element && formatting_element.bookmark_name != item.bookmark_name
            {
                continue;
            }
            if is_above_formatting_element {
                is_above_formatting_element = false;
                continue;
            }
            if Self::is_special_token(item) {
                furthest_block = Some(item.clone());
                break;
            }
        }
        if furthest_block.is_none() {
            while let Some(item) = self.state.open.stack.last().cloned() {
                self.stack_pop();
                if formatting_element.bookmark_name == item.bookmark_name {
                    self.state.active.remove_node(&formatting_element);
                    return Ok(());
                }
            }
        }
        self.bail("Cannot extract common ancestor in adoption agency algorithm.")
    }
}
