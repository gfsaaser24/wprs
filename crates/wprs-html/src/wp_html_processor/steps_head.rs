//! Insertion modes "initial" through "after head".
use super::*;

impl Processor {
    pub(super) fn step_initial(&mut self) -> Step {
        let (op, _) = self.op();
        'anything_else: {
            match &op[..] {
                b"#text" => {
                    if self.text_classification() == TextClassification::Whitespace {
                        return self.next_step(ProcessNextNode);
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
                b"html" => {
                    if let Some(doctype) = self.tp.get_doctype_info()
                        && doctype.indicated_compatibility_mode == CompatibilityMode::Quirks
                    {
                        self.tp.set_quirks_mode(true);
                    }
                    self.state.insertion_mode = InsertionMode::BeforeHtml;
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    return Ok(true);
                }
                _ => {}
            }
        }
        self.tp.set_quirks_mode(true);
        self.state.insertion_mode = InsertionMode::BeforeHtml;
        self.next_step(ReprocessCurrentNode)
    }

    pub(super) fn step_before_html(&mut self) -> Step {
        let (op, is_closer) = self.op();
        'anything_else: {
            match &op[..] {
                b"html" => return self.next_step(ProcessNextNode),
                b"#comment"
                | b"#funky-comment"
                | b"#presumptuous-tag"
                | b"#processing-instruction" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    return Ok(true);
                }
                b"#text" => {
                    if self.text_classification() == TextClassification::Whitespace {
                        return self.next_step(ProcessNextNode);
                    }
                    break 'anything_else;
                }
                b"+HTML" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    self.state.insertion_mode = InsertionMode::BeforeHead;
                    return Ok(true);
                }
                b"-HEAD" | b"-BODY" | b"-HTML" => break 'anything_else,
                _ => {}
            }
            if is_closer {
                return self.next_step(ProcessNextNode);
            }
        }
        self.insert_virtual_node(b"HTML", None)?;
        self.state.insertion_mode = InsertionMode::BeforeHead;
        self.next_step(ReprocessCurrentNode)
    }

    pub(super) fn step_before_head(&mut self) -> Step {
        let (op, is_closer) = self.op();
        'anything_else: {
            match &op[..] {
                b"#text" => {
                    if self.text_classification() == TextClassification::Whitespace {
                        return self.next_step(ProcessNextNode);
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
                b"+HEAD" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    self.state.head_element = Some(token);
                    self.state.insertion_mode = InsertionMode::InHead;
                    return Ok(true);
                }
                b"-HEAD" | b"-BODY" | b"-HTML" => break 'anything_else,
                _ => {}
            }
            if is_closer {
                return self.next_step(ProcessNextNode);
            }
        }
        self.state.head_element = Some(self.insert_virtual_node(b"HEAD", None)?);
        self.state.insertion_mode = InsertionMode::InHead;
        self.next_step(ReprocessCurrentNode)
    }

    pub(super) fn step_in_head(&mut self) -> Step {
        let (op, is_closer) = self.op();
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
                b"+BASE" | b"+BASEFONT" | b"+BGSOUND" | b"+LINK" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    return Ok(true);
                }
                b"+META" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    if self.state.encoding_confidence != "tentative" {
                        return Ok(true);
                    }
                    if let Some(Attribute::Value(_)) = self.get_attribute(b"charset") {
                        return self.bail(
                            "Cannot yet process META tags with charset to determine encoding.",
                        );
                    }
                    let http_equiv = self.get_attribute(b"http-equiv");
                    let content = self.get_attribute(b"content");
                    if let (Some(Attribute::Value(http_equiv)), Some(Attribute::Value(_))) =
                        (http_equiv, content)
                        && http_equiv.eq_ignore_ascii_case(b"Content-Type")
                    {
                        return self.bail(
                            "Cannot yet process META tags with http-equiv Content-Type to determine encoding.",
                        );
                    }
                    return Ok(true);
                }
                b"+TITLE" | b"+NOFRAMES" | b"+STYLE" | b"+SCRIPT" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    return Ok(true);
                }
                b"+NOSCRIPT" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    self.state.insertion_mode = InsertionMode::InHeadNoscript;
                    return Ok(true);
                }
                b"-HEAD" => {
                    self.stack_pop();
                    self.state.insertion_mode = InsertionMode::AfterHead;
                    return Ok(true);
                }
                b"-BODY" | b"-HTML" => break 'anything_else,
                b"+TEMPLATE" => {
                    self.state.active.insert_marker();
                    self.state.frameset_ok = false;
                    self.state.insertion_mode = InsertionMode::InTemplate;
                    self.state
                        .stack_of_template_insertion_modes
                        .push(InsertionMode::InTemplate);
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    return Ok(true);
                }
                b"-TEMPLATE" => {
                    if !self.state.open.contains(b"TEMPLATE") {
                        return self.next_step(ProcessNextNode);
                    }
                    self.generate_implied_end_tags_thoroughly();
                    self.stack_pop_until(b"TEMPLATE");
                    self.state.active.clear_up_to_last_marker();
                    self.state.stack_of_template_insertion_modes.pop();
                    self.reset_insertion_mode_appropriately();
                    return Ok(true);
                }
                _ => {}
            }
            if op == b"+HEAD" || is_closer {
                return self.next_step(ProcessNextNode);
            }
        }
        self.stack_pop();
        self.state.insertion_mode = InsertionMode::AfterHead;
        self.next_step(ReprocessCurrentNode)
    }

    pub(super) fn step_in_head_noscript(&mut self) -> Step {
        let (op, is_closer) = self.op();
        'anything_else: {
            match &op[..] {
                b"#text" => {
                    if self.text_classification() == TextClassification::Whitespace {
                        return self.step_in_head();
                    }
                    break 'anything_else;
                }
                b"html" => return self.next_step(ProcessNextNode),
                b"+HTML" => return self.step_in_body(),
                b"-NOSCRIPT" => {
                    self.stack_pop();
                    self.state.insertion_mode = InsertionMode::InHead;
                    return Ok(true);
                }
                b"#comment"
                | b"#funky-comment"
                | b"#presumptuous-tag"
                | b"#processing-instruction"
                | b"+BASEFONT"
                | b"+BGSOUND"
                | b"+LINK"
                | b"+META"
                | b"+NOFRAMES"
                | b"+STYLE" => return self.step_in_head(),
                _ => {}
            }
            if op == b"+HEAD" || op == b"+NOSCRIPT" || is_closer {
                return self.next_step(ProcessNextNode);
            }
        }
        self.stack_pop();
        self.state.insertion_mode = InsertionMode::InHead;
        self.next_step(ReprocessCurrentNode)
    }

    pub(super) fn step_after_head(&mut self) -> Step {
        let (op, is_closer) = self.op();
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
                b"+BODY" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    self.state.frameset_ok = false;
                    self.state.insertion_mode = InsertionMode::InBody;
                    return Ok(true);
                }
                b"+FRAMESET" => {
                    let token = self.current_token();
                    self.insert_html_element(&token);
                    self.state.insertion_mode = InsertionMode::InFrameset;
                    return Ok(true);
                }
                b"+BASE" | b"+BASEFONT" | b"+BGSOUND" | b"+LINK" | b"+META" | b"+NOFRAMES"
                | b"+SCRIPT" | b"+STYLE" | b"+TEMPLATE" | b"+TITLE" => {
                    return self
                        .bail("Cannot process elements after HEAD which reopen the HEAD element.");
                }
                b"-TEMPLATE" => return self.step_in_head(),
                b"-BODY" | b"-HTML" => break 'anything_else,
                _ => {}
            }
            if op == b"+HEAD" || is_closer {
                return self.next_step(ProcessNextNode);
            }
        }
        self.insert_virtual_node(b"BODY", None)?;
        self.state.insertion_mode = InsertionMode::InBody;
        self.next_step(ReprocessCurrentNode)
    }
}
