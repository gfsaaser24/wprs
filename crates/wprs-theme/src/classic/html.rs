//! Runtime support for the `html!` macro: escaping-by-default output of
//! template values. Text children go through `esc_html()`, attribute values
//! through `esc_attr()`; `raw()` writes a value unchanged.
use crate::{ThemeContext, ThemeError};

/// Static template markup, written unchanged.
pub fn write<C: ThemeContext>(ctx: &mut C, text: &str) {
    super::echo(ctx, text.as_bytes());
}

/// A value written without escaping (the PHP template's `echo $html`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Raw<T>(pub T);

/// Marks a value as already-safe markup.
pub fn raw<T: AsRef<[u8]>>(value: T) -> Raw<T> {
    Raw(value)
}

/// A child value of an element.
pub trait Render<C> {
    fn render(self, ctx: &mut C) -> Result<(), ThemeError>;
}

/// An attribute value. `name` is the attribute name.
pub trait Attribute<C> {
    fn attribute(self, ctx: &mut C, name: &str) -> Result<(), ThemeError>;
}

fn text<C: ThemeContext>(ctx: &mut C, value: &[u8]) -> Result<(), ThemeError> {
    let escaped = crate::comments::esc_html(ctx, value)?;
    super::echo(ctx, escaped);
    Ok(())
}

fn attribute<C: ThemeContext>(ctx: &mut C, name: &str, value: &[u8]) -> Result<(), ThemeError> {
    let escaped = wprs_feeds::content::esc_attr(ctx, value)?;
    super::echo(ctx, format!(" {name}=\"").as_bytes());
    super::echo(ctx, escaped);
    super::echo(ctx, b"\"");
    Ok(())
}

impl<C: ThemeContext> Render<C> for () {
    fn render(self, _: &mut C) -> Result<(), ThemeError> {
        Ok(())
    }
}

impl<C: ThemeContext, T: AsRef<[u8]>> Render<C> for Raw<T> {
    fn render(self, ctx: &mut C) -> Result<(), ThemeError> {
        super::echo(ctx, self.0.as_ref());
        Ok(())
    }
}

impl<C: ThemeContext, T: AsRef<[u8]>> Attribute<C> for Raw<T> {
    fn attribute(self, ctx: &mut C, name: &str) -> Result<(), ThemeError> {
        super::echo(ctx, format!(" {name}=\"").as_bytes());
        super::echo(ctx, self.0.as_ref());
        super::echo(ctx, b"\"");
        Ok(())
    }
}

impl<C: ThemeContext, T: Render<C>> Render<C> for Option<T> {
    fn render(self, ctx: &mut C) -> Result<(), ThemeError> {
        match self {
            Some(value) => value.render(ctx),
            None => Ok(()),
        }
    }
}

impl<C: ThemeContext, T: Attribute<C>> Attribute<C> for Option<T> {
    fn attribute(self, ctx: &mut C, name: &str) -> Result<(), ThemeError> {
        match self {
            Some(value) => value.attribute(ctx, name),
            None => Ok(()),
        }
    }
}

impl<C: ThemeContext> Attribute<C> for bool {
    fn attribute(self, ctx: &mut C, name: &str) -> Result<(), ThemeError> {
        if self {
            super::echo(ctx, format!(" {name}").as_bytes());
        }
        Ok(())
    }
}

macro_rules! bytes_like {
    ($($ty:ty),*) => {$(
        impl<C: ThemeContext> Render<C> for $ty {
            fn render(self, ctx: &mut C) -> Result<(), ThemeError> {
                text(ctx, AsRef::<[u8]>::as_ref(&self))
            }
        }
        impl<C: ThemeContext> Attribute<C> for $ty {
            fn attribute(self, ctx: &mut C, name: &str) -> Result<(), ThemeError> {
                attribute(ctx, name, AsRef::<[u8]>::as_ref(&self))
            }
        }
    )*};
}
bytes_like!(&str, String, &String, &[u8], Vec<u8>, &Vec<u8>);

macro_rules! number {
    ($($ty:ty),*) => {$(
        impl<C: ThemeContext> Render<C> for $ty {
            fn render(self, ctx: &mut C) -> Result<(), ThemeError> {
                super::echo(ctx, self.to_string().as_bytes());
                Ok(())
            }
        }
        impl<C: ThemeContext> Attribute<C> for $ty {
            fn attribute(self, ctx: &mut C, name: &str) -> Result<(), ThemeError> {
                super::echo(ctx, format!(" {name}=\"{self}\"").as_bytes());
                Ok(())
            }
        }
    )*};
}
number!(i32, i64, u32, u64, usize);

#[cfg(test)]
mod tests {
    use super::raw;
    use crate::{ThemeContext, ThemeError, html};

    /// The macro expands to escaping calls for any theme context.
    #[allow(dead_code)]
    fn expands<C: ThemeContext>(ctx: &mut C, title: &str, id: i64) -> Result<(), ThemeError> {
        let class: Option<&str> = None;
        html!(ctx,
            <!DOCTYPE html>
            <article id={ format!("post-{id}") } class={ class } data-x="1" hidden>
                <h1 aria-label={ title }>{ title }</h1>
                <br>
                <img src="a.png" alt="" />
                { raw("<b>ok</b>") }
                { () }
                "\n"
                <label for="s" type="x">{ id }</label>
            </article>
        );
        Ok(())
    }
}
