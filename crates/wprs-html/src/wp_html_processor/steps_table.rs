//! Table-related insertion modes.
use super::*;

impl Processor {
    /// `"{$op_sigil}{$tag_name}"` the way the table modes build it: the sigil
    /// is always present, and the name is `get_tag()`.
    fn tag_op(&self) -> (Vec<u8>, Vec<u8>) {
        let tag_name = self.get_tag().unwrap_or_default();
        let mut op = vec![if self.is_tag_closer() { b'-' } else { b'+' }];
        op.extend_from_slice(&tag_name);
        (op, tag_name)
    }

    pub(super) fn step_in_table(&mut self) -> Step {
        let (op, _) = self.op();
        match &op[..] {
            b"#text" => {
                let current_name = self.state.open.current_node().map(|n| n.node_name.clone());
                if let Some(name) = current_name
                    && matches!(
                        &name[..],
                        b"TABLE" | b"TBODY" | b"TEMPLATE" | b"TFOOT" | b"THEAD" | b"TR"
                    )
                {
                    if self.text_classification() == TextClassification::NullSequence {
                        return self.next_step(ProcessNextNode);
                    }
                    if self.text_classification() == TextClassification::Whitespace {
                        let token = self.current_token();
                        self.insert_html_element(&token);
                        return Ok(true);
                    }
                }
            }
            b"#comment" | b"#funky-comment" | b"#presumptuous-tag" | b"#processing-instruction" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                return Ok(true);
            }
            b"html" => return self.next_step(ProcessNextNode),
            b"+CAPTION" => {
                self.clear_to_table_context();
                self.state.active.insert_marker();
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.insertion_mode = InsertionMode::InCaption;
                return Ok(true);
            }
            b"+COLGROUP" => {
                self.clear_to_table_context();
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.insertion_mode = InsertionMode::InColumnGroup;
                return Ok(true);
            }
            b"+COL" => {
                self.clear_to_table_context();
                self.insert_virtual_node(b"COLGROUP", None)?;
                self.state.insertion_mode = InsertionMode::InColumnGroup;
                return self.next_step(ReprocessCurrentNode);
            }
            b"+TBODY" | b"+TFOOT" | b"+THEAD" => {
                self.clear_to_table_context();
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.insertion_mode = InsertionMode::InTableBody;
                return Ok(true);
            }
            b"+TD" | b"+TH" | b"+TR" => {
                self.clear_to_table_context();
                self.insert_virtual_node(b"TBODY", None)?;
                self.state.insertion_mode = InsertionMode::InTableBody;
                return self.next_step(ReprocessCurrentNode);
            }
            b"+TABLE" => {
                if !self.state.open.has_element_in_table_scope(b"TABLE") {
                    return self.next_step(ProcessNextNode);
                }
                self.stack_pop_until(b"TABLE");
                self.reset_insertion_mode_appropriately();
                return self.next_step(ReprocessCurrentNode);
            }
            b"-TABLE" => {
                if !self.state.open.has_element_in_table_scope(b"TABLE") {
                    return self.next_step(ProcessNextNode);
                }
                self.stack_pop_until(b"TABLE");
                self.reset_insertion_mode_appropriately();
                return Ok(true);
            }
            b"-BODY" | b"-CAPTION" | b"-COL" | b"-COLGROUP" | b"-HTML" | b"-TBODY" | b"-TD"
            | b"-TFOOT" | b"-TH" | b"-THEAD" | b"-TR" => return self.next_step(ProcessNextNode),
            b"+STYLE" | b"+SCRIPT" | b"+TEMPLATE" | b"-TEMPLATE" => return self.step_in_head(),
            b"+INPUT" => {
                let hidden = matches!(
                    self.get_attribute(b"type"),
                    Some(Attribute::Value(v)) if v.eq_ignore_ascii_case(b"hidden")
                );
                if hidden {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    return Ok(true);
                }
            }
            b"+FORM" => {
                if self.state.open.has_element_in_scope(b"TEMPLATE")
                    || self.state.form_element.is_some()
                {
                    return self.next_step(ProcessNextNode);
                }
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.form_element = Some(token);
                self.stack_pop();
                return Ok(true);
            }
            _ => {}
        }
        self.bail("Foster parenting is not supported.")
    }

    pub(super) fn step_in_table_text(&mut self) -> Step {
        self.bail(&format!(
            "No support for parsing in the {} state.",
            InsertionMode::InTableText.name()
        ))
    }

    pub(super) fn step_in_caption(&mut self) -> Step {
        let (op, _) = self.tag_op();
        match &op[..] {
            b"-CAPTION" | b"+CAPTION" | b"+COL" | b"+COLGROUP" | b"+TBODY" | b"+TD" | b"+TFOOT"
            | b"+TH" | b"+THEAD" | b"+TR" | b"-TABLE" => {
                if !self.state.open.has_element_in_table_scope(b"CAPTION") {
                    return self.next_step(ProcessNextNode);
                }
                self.generate_implied_end_tags(None);
                self.stack_pop_until(b"CAPTION");
                self.state.active.clear_up_to_last_marker();
                self.state.insertion_mode = InsertionMode::InTable;
                if op == b"-CAPTION" {
                    return Ok(true);
                }
                self.next_step(ReprocessCurrentNode)
            }
            b"-BODY" | b"-COL" | b"-COLGROUP" | b"-HTML" | b"-TBODY" | b"-TD" | b"-TFOOT"
            | b"-TH" | b"-THEAD" | b"-TR" => self.next_step(ProcessNextNode),
            _ => self.step_in_body(),
        }
    }

    pub(super) fn step_in_column_group(&mut self) -> Step {
        let (op, _) = self.op();
        'anything_else: {
            match &op[..] {
                b"#text" => {
                    if self.text_classification() == TextClassification::Whitespace {
                        let token = self.current_token();
                        self.insert_html_element(&token);
                        return Ok(true);
                    }
                    break 'anything_else;
                }
                b"#comment"
                | b"#funky-comment"
                | b"#presumptuous-tag"
                | b"#processing-instruction" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    return Ok(true);
                }
                b"html" => return self.next_step(ProcessNextNode),
                b"+HTML" => return self.step_in_body(),
                b"+COL" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    self.stack_pop();
                    return Ok(true);
                }
                b"-COLGROUP" => {
                    if !self.state.open.current_node_is(b"COLGROUP") {
                        return self.next_step(ProcessNextNode);
                    }
                    self.stack_pop();
                    self.state.insertion_mode = InsertionMode::InTable;
                    return Ok(true);
                }
                b"-COL" => return self.next_step(ProcessNextNode),
                b"+TEMPLATE" | b"-TEMPLATE" => return self.step_in_head(),
                _ => {}
            }
        }
        if !self.state.open.current_node_is(b"COLGROUP") {
            return self.next_step(ProcessNextNode);
        }
        self.stack_pop();
        self.state.insertion_mode = InsertionMode::InTable;
        self.next_step(ReprocessCurrentNode)
    }

    pub(super) fn step_in_table_body(&mut self) -> Step {
        let (op, tag_name) = self.tag_op();
        match &op[..] {
            b"+TR" => {
                self.clear_to_table_body_context();
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.insertion_mode = InsertionMode::InRow;
                Ok(true)
            }
            b"+TH" | b"+TD" => {
                self.clear_to_table_body_context();
                self.insert_virtual_node(b"TR", None)?;
                self.state.insertion_mode = InsertionMode::InRow;
                self.next_step(ReprocessCurrentNode)
            }
            b"-TBODY" | b"-TFOOT" | b"-THEAD" => {
                if !self.state.open.has_element_in_table_scope(&tag_name) {
                    return self.next_step(ProcessNextNode);
                }
                self.clear_to_table_body_context();
                self.stack_pop();
                self.state.insertion_mode = InsertionMode::InTable;
                Ok(true)
            }
            b"+CAPTION" | b"+COL" | b"+COLGROUP" | b"+TBODY" | b"+TFOOT" | b"+THEAD"
            | b"-TABLE" => {
                if !self.state.open.has_element_in_table_scope(b"TBODY")
                    && !self.state.open.has_element_in_table_scope(b"THEAD")
                    && !self.state.open.has_element_in_table_scope(b"TFOOT")
                {
                    return self.next_step(ProcessNextNode);
                }
                self.clear_to_table_body_context();
                self.stack_pop();
                self.state.insertion_mode = InsertionMode::InTable;
                self.next_step(ReprocessCurrentNode)
            }
            b"-BODY" | b"-CAPTION" | b"-COL" | b"-COLGROUP" | b"-HTML" | b"-TD" | b"-TH"
            | b"-TR" => self.next_step(ProcessNextNode),
            _ => self.step_in_table(),
        }
    }

    pub(super) fn step_in_row(&mut self) -> Step {
        let (op, tag_name) = self.tag_op();
        match &op[..] {
            b"+TH" | b"+TD" => {
                self.clear_to_table_row_context();
                let token = self.current_token();
                self.insert_html_element(&token);
                self.state.insertion_mode = InsertionMode::InCell;
                self.state.active.insert_marker();
                Ok(true)
            }
            b"-TR" => {
                if !self.state.open.has_element_in_table_scope(b"TR") {
                    return self.next_step(ProcessNextNode);
                }
                self.clear_to_table_row_context();
                self.stack_pop();
                self.state.insertion_mode = InsertionMode::InTableBody;
                Ok(true)
            }
            b"+CAPTION" | b"+COL" | b"+COLGROUP" | b"+TBODY" | b"+TFOOT" | b"+THEAD" | b"+TR"
            | b"-TABLE" => {
                if !self.state.open.has_element_in_table_scope(b"TR") {
                    return self.next_step(ProcessNextNode);
                }
                self.clear_to_table_row_context();
                self.stack_pop();
                self.state.insertion_mode = InsertionMode::InTableBody;
                self.next_step(ReprocessCurrentNode)
            }
            b"-TBODY" | b"-TFOOT" | b"-THEAD" => {
                if !self.state.open.has_element_in_table_scope(&tag_name) {
                    return self.next_step(ProcessNextNode);
                }
                if !self.state.open.has_element_in_table_scope(b"TR") {
                    return self.next_step(ProcessNextNode);
                }
                self.clear_to_table_row_context();
                self.stack_pop();
                self.state.insertion_mode = InsertionMode::InTableBody;
                self.next_step(ReprocessCurrentNode)
            }
            b"-BODY" | b"-CAPTION" | b"-COL" | b"-COLGROUP" | b"-HTML" | b"-TD" | b"-TH" => {
                self.next_step(ProcessNextNode)
            }
            _ => self.step_in_table(),
        }
    }

    pub(super) fn step_in_cell(&mut self) -> Step {
        let (op, tag_name) = self.tag_op();
        match &op[..] {
            b"-TD" | b"-TH" => {
                if !self.state.open.has_element_in_table_scope(&tag_name) {
                    return self.next_step(ProcessNextNode);
                }
                self.generate_implied_end_tags(None);
                self.stack_pop_until(&tag_name);
                self.state.active.clear_up_to_last_marker();
                self.state.insertion_mode = InsertionMode::InRow;
                Ok(true)
            }
            b"+CAPTION" | b"+COL" | b"+COLGROUP" | b"+TBODY" | b"+TD" | b"+TFOOT" | b"+TH"
            | b"+THEAD" | b"+TR" => {
                self.close_cell();
                self.next_step(ReprocessCurrentNode)
            }
            b"-BODY" | b"-CAPTION" | b"-COL" | b"-COLGROUP" | b"-HTML" => {
                self.next_step(ProcessNextNode)
            }
            b"-TABLE" | b"-TBODY" | b"-TFOOT" | b"-THEAD" | b"-TR" => {
                if !self.state.open.has_element_in_table_scope(&tag_name) {
                    return self.next_step(ProcessNextNode);
                }
                self.close_cell();
                self.next_step(ReprocessCurrentNode)
            }
            _ => self.step_in_body(),
        }
    }
}
