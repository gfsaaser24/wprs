//! Template, after body, frameset and foreign content insertion modes.
use super::*;

impl Processor {
    pub(super) fn step_in_template(&mut self) -> Step {
        let (op, is_closer) = self.op();
        let replace_mode = |this: &mut Self, mode: InsertionMode| {
            this.state.stack_of_template_insertion_modes.pop();
            this.state.stack_of_template_insertion_modes.push(mode);
            this.state.insertion_mode = mode;
        };
        match &op[..] {
            b"#text"
            | b"#comment"
            | b"#funky-comment"
            | b"#presumptuous-tag"
            | b"#processing-instruction"
            | b"html" => return self.step_in_body(),
            b"+BASE" | b"+BASEFONT" | b"+BGSOUND" | b"+LINK" | b"+META" | b"+NOFRAMES"
            | b"+SCRIPT" | b"+STYLE" | b"+TEMPLATE" | b"+TITLE" | b"-TEMPLATE" => {
                return self.step_in_head();
            }
            b"+CAPTION" | b"+COLGROUP" | b"+TBODY" | b"+TFOOT" | b"+THEAD" => {
                replace_mode(self, InsertionMode::InTable);
                return self.next_step(ReprocessCurrentNode);
            }
            b"+COL" => {
                replace_mode(self, InsertionMode::InColumnGroup);
                return self.next_step(ReprocessCurrentNode);
            }
            b"+TR" => {
                replace_mode(self, InsertionMode::InTableBody);
                return self.next_step(ReprocessCurrentNode);
            }
            b"+TD" | b"+TH" => {
                replace_mode(self, InsertionMode::InRow);
                return self.next_step(ReprocessCurrentNode);
            }
            _ => {}
        }
        if !is_closer {
            replace_mode(self, InsertionMode::InBody);
            return self.next_step(ReprocessCurrentNode);
        }
        self.next_step(ProcessNextNode)
    }

    pub(super) fn step_after_body(&mut self) -> Step {
        let (op, _) = self.op();
        match &op[..] {
            b"#text" if self.text_classification() == TextClassification::Whitespace => {
                return self.step_in_body();
            }
            b"#comment" | b"#funky-comment" | b"#presumptuous-tag" | b"#processing-instruction" => {
                return self.bail("Content outside of BODY is unsupported.");
            }
            b"html" => return self.next_step(ProcessNextNode),
            b"+HTML" => return self.step_in_body(),
            b"-HTML" => {
                if self.context_node.is_some() {
                    return self.next_step(ProcessNextNode);
                }
                self.state.insertion_mode = InsertionMode::AfterAfterBody;
                return self.next_step(ProcessNextNode);
            }
            _ => {}
        }
        self.state.insertion_mode = InsertionMode::InBody;
        self.next_step(ReprocessCurrentNode)
    }

    pub(super) fn step_in_frameset(&mut self) -> Step {
        let (op, _) = self.op();
        match &op[..] {
            b"#text" => {
                if self.text_classification() == TextClassification::Whitespace {
                    return self.step_in_body();
                }
                self.bail("Non-whitespace characters cannot be handled in frameset.")
            }
            b"#comment" | b"#funky-comment" | b"#presumptuous-tag" | b"#processing-instruction" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"html" => self.next_step(ProcessNextNode),
            b"+HTML" => self.step_in_body(),
            b"+FRAMESET" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"-FRAMESET" => {
                if self.state.open.current_node_is(b"HTML") {
                    return self.next_step(ProcessNextNode);
                }
                self.stack_pop();
                if self.context_node.is_none() && !self.state.open.current_node_is(b"FRAMESET") {
                    self.state.insertion_mode = InsertionMode::AfterFrameset;
                }
                Ok(true)
            }
            b"+FRAME" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                self.stack_pop();
                Ok(true)
            }
            b"+NOFRAMES" => self.step_in_head(),
            _ => self.next_step(ProcessNextNode),
        }
    }

    pub(super) fn step_after_frameset(&mut self) -> Step {
        let (op, _) = self.op();
        match &op[..] {
            b"#text" => {
                if self.text_classification() == TextClassification::Whitespace {
                    return self.step_in_body();
                }
                self.bail("Non-whitespace characters cannot be handled in after frameset")
            }
            b"#comment" | b"#funky-comment" | b"#presumptuous-tag" | b"#processing-instruction" => {
                let token = self.current_token();
                self.insert_html_element(&token);
                Ok(true)
            }
            b"html" => self.next_step(ProcessNextNode),
            b"+HTML" => self.step_in_body(),
            b"-HTML" => {
                self.state.insertion_mode = InsertionMode::AfterAfterFrameset;
                self.next_step(ProcessNextNode)
            }
            b"+NOFRAMES" => self.step_in_head(),
            _ => self.next_step(ProcessNextNode),
        }
    }

    pub(super) fn step_after_after_body(&mut self) -> Step {
        let (op, _) = self.op();
        match &op[..] {
            b"#comment" | b"#funky-comment" | b"#presumptuous-tag" | b"#processing-instruction" => {
                return self.bail("Content outside of HTML is unsupported.");
            }
            b"html" | b"+HTML" => return self.step_in_body(),
            b"#text" if self.text_classification() == TextClassification::Whitespace => {
                return self.step_in_body();
            }
            _ => {}
        }
        self.state.insertion_mode = InsertionMode::InBody;
        self.next_step(ReprocessCurrentNode)
    }

    pub(super) fn step_after_after_frameset(&mut self) -> Step {
        let (op, _) = self.op();
        match &op[..] {
            b"#comment" | b"#funky-comment" | b"#presumptuous-tag" | b"#processing-instruction" => {
                self.bail("Content outside of HTML is unsupported.")
            }
            b"html" | b"+HTML" => self.step_in_body(),
            b"#text" => {
                if self.text_classification() == TextClassification::Whitespace {
                    return self.step_in_body();
                }
                self.bail("Non-whitespace characters cannot be handled in after after frameset.")
            }
            b"+NOFRAMES" => self.step_in_head(),
            _ => self.next_step(ProcessNextNode),
        }
    }

    /// The `in_foreign_content_process_in_current_insertion_mode` label.
    fn process_in_current_insertion_mode(&mut self) -> Step {
        match self.state.insertion_mode {
            InsertionMode::Initial => self.step_initial(),
            InsertionMode::BeforeHtml => self.step_before_html(),
            InsertionMode::BeforeHead => self.step_before_head(),
            InsertionMode::InHead => self.step_in_head(),
            InsertionMode::InHeadNoscript => self.step_in_head_noscript(),
            InsertionMode::AfterHead => self.step_after_head(),
            InsertionMode::InBody => self.step_in_body(),
            InsertionMode::InTable => self.step_in_table(),
            InsertionMode::InTableText => self.step_in_table_text(),
            InsertionMode::InCaption => self.step_in_caption(),
            InsertionMode::InColumnGroup => self.step_in_column_group(),
            InsertionMode::InTableBody => self.step_in_table_body(),
            InsertionMode::InRow => self.step_in_row(),
            InsertionMode::InCell => self.step_in_cell(),
            InsertionMode::InTemplate => self.step_in_template(),
            InsertionMode::AfterBody => self.step_after_body(),
            InsertionMode::InFrameset => self.step_in_frameset(),
            InsertionMode::AfterFrameset => self.step_after_frameset(),
            InsertionMode::AfterAfterBody => self.step_after_after_body(),
            InsertionMode::AfterAfterFrameset => self.step_after_after_frameset(),
            mode @ (InsertionMode::InSelect | InsertionMode::InSelectInTable) => self.bail(
                &format!("Unaware of the requested parsing mode: '{}'.", mode.name()),
            ),
        }
    }

    pub(super) fn step_in_foreign_content(&mut self) -> Step {
        let tag_name = self.get_token_name().unwrap_or_default();
        let (mut op, _) = self.op();
        if op == b"+FONT"
            && (self.get_attribute(b"color").is_some()
                || self.get_attribute(b"face").is_some()
                || self.get_attribute(b"size").is_some())
        {
            op = b"+FONT with attributes".to_vec();
        }
        match &op[..] {
            b"#text" => {
                if self.text_classification() == TextClassification::Generic {
                    self.state.frameset_ok = false;
                }
                let token = self.current_token();
                self.insert_foreign_element(&token, false);
                return Ok(true);
            }
            b"#cdata-section" => {
                let (start, length) = self
                    .state
                    .current_token
                    .as_ref()
                    .and_then(|t| t.bookmark_name.as_ref())
                    .and_then(|b| self.tp.bookmark_span(b))
                    .unwrap_or((0, 0));
                // strspn( $this->html, "\0 \t\n\f\r", $start + 9, $length - 12 )
                let content_start = start + 9;
                let content_length = length as i64 - 12;
                let html = self.tp.raw_html();
                let all_whitespace = if content_length < 0 {
                    // A negative length counts back from the end of the string.
                    let end = (html.len() as i64 + content_length).max(0) as usize;
                    let span = html
                        .get(content_start..end.max(content_start))
                        .unwrap_or(&[]);
                    let spn = span
                        .iter()
                        .take_while(|c| b"\0 \t\n\x0c\r".contains(c))
                        .count();
                    spn as i64 == content_length
                } else {
                    let span = html
                        .get(
                            content_start
                                ..(content_start + content_length as usize).min(html.len()),
                        )
                        .unwrap_or(&[]);
                    let spn = span
                        .iter()
                        .take_while(|c| b"\0 \t\n\x0c\r".contains(c))
                        .count();
                    spn as i64 == content_length
                };
                if !all_whitespace {
                    self.state.frameset_ok = false;
                }
                let token = self.current_token();
                self.insert_foreign_element(&token, false);
                return Ok(true);
            }
            b"#comment" | b"#funky-comment" | b"#presumptuous-tag" | b"#processing-instruction" => {
                let token = self.current_token();
                self.insert_foreign_element(&token, false);
                return Ok(true);
            }
            b"html" => return self.next_step(ProcessNextNode),
            b"+B"
            | b"+BIG"
            | b"+BLOCKQUOTE"
            | b"+BODY"
            | b"+BR"
            | b"+CENTER"
            | b"+CODE"
            | b"+DD"
            | b"+DIV"
            | b"+DL"
            | b"+DT"
            | b"+EM"
            | b"+EMBED"
            | b"+H1"
            | b"+H2"
            | b"+H3"
            | b"+H4"
            | b"+H5"
            | b"+H6"
            | b"+HEAD"
            | b"+HR"
            | b"+I"
            | b"+IMG"
            | b"+LI"
            | b"+LISTING"
            | b"+MENU"
            | b"+META"
            | b"+NOBR"
            | b"+OL"
            | b"+P"
            | b"+PRE"
            | b"+RUBY"
            | b"+S"
            | b"+SMALL"
            | b"+SPAN"
            | b"+STRONG"
            | b"+STRIKE"
            | b"+SUB"
            | b"+SUP"
            | b"+TABLE"
            | b"+TT"
            | b"+U"
            | b"+UL"
            | b"+VAR"
            | b"+FONT with attributes"
            | b"-BR"
            | b"-P" => {
                while let Some(current_node) = self.state.open.stack.last().cloned() {
                    if current_node.integration_node_type() == Some("math")
                        || current_node.integration_node_type() == Some("html")
                        || current_node.namespace() == "html"
                    {
                        break;
                    }
                    self.stack_pop();
                }
                return self.process_in_current_insertion_mode();
            }
            _ => {}
        }
        if !self.is_tag_closer() {
            let token = self.current_token();
            self.insert_foreign_element(&token, false);
            if token.has_self_closing_flag {
                self.stack_pop();
            }
            return Ok(true);
        }
        let current = self.current_token();
        if self.is_tag_closer() && current.node_name == b"SCRIPT" && current.namespace() == "svg" {
            self.stack_pop();
            return Ok(true);
        }
        if self.is_tag_closer() {
            let mut node = self.state.open.current_node();
            loop {
                let Some(current_node) = node.clone() else {
                    break;
                };
                if self
                    .state
                    .open
                    .at(1)
                    .is_some_and(|first| Rc::ptr_eq(&first, &current_node))
                {
                    return Ok(true);
                }
                if current_node.node_name.eq_ignore_ascii_case(&tag_name) {
                    while let Some(item) = self.state.open.stack.last().cloned() {
                        self.stack_pop();
                        if Rc::ptr_eq(&current_node, &item) {
                            return Ok(true);
                        }
                    }
                }
                if let Some(next) = self.walk_up_above(&current_node).into_iter().next() {
                    node = Some(next);
                }
                let namespace = node.as_ref().map_or("html", |n| n.namespace());
                if namespace != "html" {
                    continue;
                }
                return self.process_in_current_insertion_mode();
            }
        }
        self.bail("Should not have been able to reach end of IN FOREIGN CONTENT processing. Check HTML API code.")
    }
}
