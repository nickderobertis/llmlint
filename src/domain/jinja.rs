//! Render a template with `true`, `false` and `none` written in lowercase, as the
//! templates people wrote for minijinja 2.21 expect. Since 2.22 it writes them `True`,
//! `False` and `None`.
//!
//! That holds for what `{{ }}`, `string` and `join` write. Whatever else a newer minijinja
//! renders another way, llmlint takes as it is and README.md says so ("The prompt
//! template"): keeping it would need minijinja's internals, whose next change would stop
//! `cargo install llmlint` from compiling.

use std::fmt;
use std::sync::Arc;

use minijinja::value::{Object, ObjectRepr, StringInput, ValueKind};
use minijinja::{escape_formatter, filters, AutoEscape, Environment, Error, State, Value};

/// Render `template` with `context`.
pub fn render(template: &str, context: Value) -> Result<String, Error> {
    let mut env = Environment::new();
    env.set_keep_trailing_newline(true);
    env.set_formatter(|out, state, value| match state.auto_escape() {
        // Written by its type, which a worded value no longer has.
        AutoEscape::Json => escape_formatter(out, state, value),
        _ => escape_formatter(out, state, &worded(value)),
    });
    env.add_filter("string", string);
    env.add_filter("join", join);
    env.render_str(template, context)
}

fn string(state: &State, value: &Value) -> Result<Value, Error> {
    filters::string(state, &worded(value))
}

fn join(state: &State, value: &Value, joiner: Option<Value>) -> Result<Value, Error> {
    let items = match value.try_iter() {
        Ok(items) => items.map(|item| worded(&item)).collect(),
        // `filters::join` refuses it, naming its kind.
        Err(_) => value.clone(),
    };
    let joiner = joiner.map(|joiner| string(state, &joiner)).transpose()?;
    let joiner = joiner.as_ref().map(|text| StringInput::new(state, text));
    filters::join(state, &items, joiner.transpose()?)
}

/// `value`, to be written out with its words in lowercase, however deep they are.
fn worded(value: &Value) -> Value {
    match value.kind() {
        ValueKind::Bool
        | ValueKind::None
        | ValueKind::Seq
        | ValueKind::Iterable
        | ValueKind::Map => Value::from_object(Worded(value.clone())),
        _ => value.clone(),
    }
}

struct Worded(Value);

impl Object for Worded {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

impl fmt::Debug for Worded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Worded(value) = self;
        let object = value.as_object();
        match value.kind() {
            ValueKind::Bool => write!(f, "{}", value.is_true()),
            ValueKind::None => f.write_str("none"),
            // A macro and a loop are maps too, and write a name for themselves.
            ValueKind::Map if value.to_string().starts_with('{') => {
                let pairs = object.and_then(|map| map.try_iter_pairs());
                let pairs = pairs.into_iter().flatten();
                f.debug_map()
                    .entries(pairs.map(|(key, value)| (Worded(key), Worded(value))))
                    .finish()
            }
            // Writing one of unknown length would use it up.
            ValueKind::Seq | ValueKind::Iterable
                if object.is_some_and(|list| list.enumerator_len().is_some()) =>
            {
                let items = object.and_then(|list| list.try_iter());
                let items = items.into_iter().flatten();
                f.debug_list().entries(items.map(Worded)).finish()
            }
            _ => fmt::Debug::fmt(value, f),
        }
    }
}
