#![forbid(unsafe_code)]
//! `html!`: markup for classic-style theme templates (SPEC §8.3).
//!
//! ```ignore
//! html!(ctx,
//!     <article id={ format!("post-{id}") } class={ classes }>
//!         <h1>{ title }</h1>
//!         { raw(content) }
//!         "<!-- static markup is written as it is -->"
//!     </article>
//! );
//! ```
//!
//! String literals are template source and are written unchanged, like the
//! static text of a PHP template. `{ expr }` children are escaped with
//! `esc_html()` unless wrapped in `raw(...)`; a child that evaluates to `()`
//! (a `the_*` tag that echoes) writes nothing more. `name={ expr }`
//! attributes are escaped with `esc_attr()`; `Option` and `bool` values omit
//! the attribute when `None`/`false`. The expansion uses `?`, so it belongs
//! in a function returning `Result<_, ThemeError>`.
use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as Tokens};
use quote::quote;
use syn::{
    Expr, Ident, LitStr, Token, braced,
    ext::IdentExt,
    parse::{Parse, ParseStream},
    parse_macro_input,
};

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

enum Part {
    Static(String),
    Child(Expr),
    Attr(String, Expr),
}

struct Html {
    ctx: Expr,
    parts: Vec<Part>,
}

/// An element or attribute name: identifiers (keywords allowed) joined by
/// `-`, `:` or `.`.
fn name(input: ParseStream) -> syn::Result<String> {
    let mut out = Ident::parse_any(input)?.to_string();
    loop {
        if input.peek(Token![-]) {
            input.parse::<Token![-]>()?;
            out.push('-');
        } else if input.peek(Token![:]) && !input.peek(Token![::]) {
            input.parse::<Token![:]>()?;
            out.push(':');
        } else {
            break;
        }
        out.push_str(&Ident::parse_any(input)?.to_string());
    }
    Ok(out)
}

fn braced_expr(input: ParseStream) -> syn::Result<Expr> {
    let content;
    braced!(content in input);
    content.parse::<Expr>()
}

fn nodes(input: ParseStream, parts: &mut Vec<Part>, until: Option<&str>) -> syn::Result<()> {
    loop {
        if input.is_empty() {
            if let Some(tag) = until {
                return Err(input.error(format!("missing </{tag}>")));
            }
            return Ok(());
        }
        if input.peek(Token![<]) && input.peek2(Token![/]) {
            let Some(tag) = until else {
                return Err(input.error("unexpected closing tag"));
            };
            input.parse::<Token![<]>()?;
            input.parse::<Token![/]>()?;
            let span = input.span();
            let closing = name(input)?;
            if closing != tag {
                return Err(syn::Error::new(
                    span,
                    format!("expected </{tag}>, found </{closing}>"),
                ));
            }
            input.parse::<Token![>]>()?;
            parts.push(Part::Static(format!("</{tag}>")));
            return Ok(());
        }
        if input.peek(Token![<]) && input.peek2(Token![!]) {
            // <!DOCTYPE html>
            input.parse::<Token![<]>()?;
            input.parse::<Token![!]>()?;
            let mut text = String::from("<!");
            text.push_str(&Ident::parse_any(input)?.to_string());
            while !input.peek(Token![>]) {
                text.push(' ');
                text.push_str(&Ident::parse_any(input)?.to_string());
            }
            input.parse::<Token![>]>()?;
            text.push('>');
            parts.push(Part::Static(text));
            continue;
        }
        if input.peek(Token![<]) {
            element(input, parts)?;
            continue;
        }
        if input.peek(LitStr) {
            parts.push(Part::Static(input.parse::<LitStr>()?.value()));
            continue;
        }
        if input.peek(syn::token::Brace) {
            parts.push(Part::Child(braced_expr(input)?));
            continue;
        }
        return Err(input.error("expected an element, a string literal or { expression }"));
    }
}

fn element(input: ParseStream, parts: &mut Vec<Part>) -> syn::Result<()> {
    input.parse::<Token![<]>()?;
    let tag = name(input)?;
    parts.push(Part::Static(format!("<{tag}")));
    loop {
        if input.peek(Token![/]) {
            input.parse::<Token![/]>()?;
            input.parse::<Token![>]>()?;
            parts.push(Part::Static(" />".into()));
            return Ok(());
        }
        if input.peek(Token![>]) {
            input.parse::<Token![>]>()?;
            parts.push(Part::Static(">".into()));
            if VOID.contains(&tag.to_ascii_lowercase().as_str()) {
                return Ok(());
            }
            return nodes(input, parts, Some(&tag));
        }
        let attr = name(input)?;
        if input.peek(Token![=]) {
            input.parse::<Token![=]>()?;
            if input.peek(LitStr) {
                let value = input.parse::<LitStr>()?.value();
                parts.push(Part::Static(format!(" {attr}=\"{value}\"")));
            } else {
                parts.push(Part::Attr(attr, braced_expr(input)?));
            }
        } else {
            parts.push(Part::Static(format!(" {attr}")));
        }
    }
}

impl Parse for Html {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let ctx = input.parse::<Expr>()?;
        let mut parts = Vec::new();
        if input.parse::<Option<Token![,]>>()?.is_some() {
            nodes(input, &mut parts, None)?;
        }
        Ok(Self { ctx, parts })
    }
}

/// See the crate documentation.
#[proc_macro]
pub fn html(input: TokenStream) -> TokenStream {
    let Html { ctx, parts } = parse_macro_input!(input as Html);
    let root = quote!(::wprs_theme::classic::html);
    let mut statements = Vec::new();
    let mut pending = String::new();
    let flush = |pending: &mut String, statements: &mut Vec<Tokens>| {
        if !pending.is_empty() {
            let text = LitStr::new(pending, Span::call_site());
            statements.push(quote!(#root::write(#ctx, #text);));
            pending.clear();
        }
    };
    for part in parts {
        match part {
            Part::Static(text) => pending.push_str(&text),
            Part::Child(expr) => {
                flush(&mut pending, &mut statements);
                statements.push(quote! {{
                    let __wprs_value = #expr;
                    #root::Render::render(__wprs_value, #ctx)?;
                }});
            }
            Part::Attr(attr, expr) => {
                flush(&mut pending, &mut statements);
                let attr = LitStr::new(&attr, Span::call_site());
                statements.push(quote! {{
                    let __wprs_value = #expr;
                    #root::Attribute::attribute(__wprs_value, #ctx, #attr)?;
                }});
            }
        }
    }
    flush(&mut pending, &mut statements);
    quote!({ #(#statements)* }).into()
}
