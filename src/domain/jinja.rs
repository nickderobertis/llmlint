//! Render a template with minijinja 2.24 as minijinja 2.21 rendered it, so that no
//! prompt changes: a user's `prompt_template` says what it has always said.
//!
//! What came between that a template can meet, and how each is kept:
//!
//! - `true`, `false` and `none` are written `True`, `False` and `None`: every place
//!   that turns a value into text (the formatter, the filters, tests and `debug` that
//!   do so, `~`, and `in` over a string) is given [`worded`] first.
//! - What a loop's body sets is forgotten at its next turn: a loop that sets anything
//!   gets a frame of its own, which lasts as long as the loop ([`adjusted`]).
//! - String filters keep a string marked safe, which shows under `{% autoescape %}`:
//!   they are handed it unmarked.
//! - `split` gives a sequence: it gives an iterable again.
//! - `%.3s` of `format` counts characters: it counts bytes again.
//!
//! One is not kept: text repeated (`"x" * n`) past 100,000,000 bytes is refused, by a
//! limit minijinja gives no setting for. No prompt of that size could be sent.
//!
//! `~`, `in` and loops have no public hook, so this reads minijinja's
//! `unstable_machinery`; `tests/e2e/prompt_bytes.rs` holds the whole to the released
//! 0.4.29's bytes.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write};
use std::sync::Arc;

use minijinja::machinery::{
    make_string_output, tokenize, CompiledTemplate, Instruction, Instructions, TemplateConfig,
    Token, Vm, WhitespaceConfig,
};
use minijinja::value::{
    from_args, Enumerator, Kwargs, Object, ObjectRepr, Rest, StringInput, ValueKind,
};
use minijinja::{
    escape_formatter, filters, tests as checks, AutoEscape, Environment, Error, State, Value,
};

/// Render `template` with `context`.
pub fn render(template: &str, context: Value) -> Result<String, Error> {
    let env = environment();
    let config = TemplateConfig {
        syntax_config: Default::default(),
        ws_config: WhitespaceConfig {
            keep_trailing_newline: true,
            ..Default::default()
        },
        default_auto_escape: Arc::new(|_: &str| AutoEscape::None),
    };
    let source = unfolded(template, &config);
    let compiled = CompiledTemplate::new("<string>", &source, &config)?;
    let instructions = adjusted(compiled.instructions);
    let blocks: BTreeMap<_, _> = compiled
        .blocks
        .into_iter()
        .map(|(name, block)| (name, adjusted(block)))
        .collect();
    let mut rendered = String::new();
    Vm::new(&env).eval(
        &instructions,
        context,
        &blocks,
        &mut make_string_output(&mut rendered),
        compiled.initial_auto_escape,
    )?;
    Ok(rendered)
}

fn environment() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_formatter(|out, state, value| escape_formatter(out, state, &worded(value)));
    env.add_filter("capitalize", capitalize);
    env.add_filter("e", escape);
    env.add_filter("escape", escape);
    env.add_filter("format", format_printf);
    env.add_filter("indent", indent);
    env.add_filter("join", join);
    env.add_filter("last", last);
    env.add_filter("lines", lines);
    env.add_filter("lower", lower);
    env.add_filter("pprint", pprint);
    env.add_filter("replace", replace);
    env.add_filter("reverse", reverse);
    env.add_filter("safe", safe);
    env.add_filter("split", split);
    env.add_filter("string", string);
    env.add_filter("title", title);
    env.add_filter("trim", trim);
    env.add_filter("upper", upper);
    env.add_test("endingwith", is_endingwith);
    env.add_test("in", is_in);
    env.add_test("startingwith", is_startingwith);
    env.add_global("debug", Value::from_object(Debug));
    env
}

/// A word written bare, inside a list or a map as on its own.
#[derive(Debug)]
struct Word(&'static str);

impl Object for Word {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// A list or a map whose members are [`worded`], only ever written out.
#[derive(Debug)]
enum Worded {
    List(Vec<Value>),
    Map(Vec<(Value, Value)>),
}

impl Object for Worded {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &**self {
            Worded::List(items) => f.debug_list().entries(items).finish(),
            Worded::Map(pairs) => f
                .debug_map()
                .entries(pairs.iter().map(|(key, value)| (key, value)))
                .finish(),
        }
    }
}

/// `value`, to be written out: a boolean as `true` or `false` and none as `none`,
/// however deep they are.
fn worded(value: &Value) -> Value {
    let object = match value.kind() {
        ValueKind::Bool if value.is_true() => return Value::from_object(Word("true")),
        ValueKind::Bool => return Value::from_object(Word("false")),
        ValueKind::None => return Value::from_object(Word("none")),
        ValueKind::Seq | ValueKind::Iterable | ValueKind::Map => value.as_object(),
        _ => None,
    };
    let Some(object) = object else {
        return value.clone();
    };
    if object.repr() == ObjectRepr::Map {
        // A macro and a loop are maps too, and write a name for themselves.
        if !written_as_map(value) {
            return value.clone();
        }
        let pairs = object.try_iter_pairs().into_iter().flatten();
        let pairs = pairs.map(|(key, value)| (worded(&key), worded(&value)));
        return Value::from_object(Worded::Map(pairs.collect()));
    }
    // One of unknown length is never iterated to be written.
    if object.enumerator_len().is_none() {
        return value.clone();
    }
    let items = object.try_iter().into_iter().flatten();
    Value::from_object(Worded::List(items.map(|item| worded(&item)).collect()))
}

/// Whether `value` writes itself as `{…}`, asked of its first character alone.
fn written_as_map(value: &Value) -> bool {
    struct First(Option<char>);
    impl Write for First {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            self.0 = text.chars().next();
            self.0.map_or(Ok(()), |_| Err(fmt::Error))
        }
    }
    let mut first = First(None);
    let _ = write!(first, "{value}");
    first.0 == Some('{')
}

/// What 2.21's `to_string` gave: minijinja's own would say `True`, `False` and `None`.
fn text(value: &Value) -> String {
    match value.as_str() {
        Some(text) => text.to_string(),
        None => worded(value).to_string(),
    }
}

/// `value` as a filter that reads strings is to be given it: in words, and not marked
/// safe.
fn plain(value: &Value) -> Value {
    match value.kind() {
        ValueKind::Undefined | ValueKind::Number => value.clone(),
        // Refused by the filter, as an argument it does not take.
        _ if value.is_kwargs() => value.clone(),
        _ => Value::from(text(value)),
    }
}

/// `value`, not marked safe where it is a string.
fn unmarked(value: &Value) -> Value {
    match value.as_str() {
        Some(text) if value.is_safe() => Value::from(text),
        _ => value.clone(),
    }
}

fn capitalize(state: &State, value: &Value) -> Result<Value, Error> {
    Ok(filters::capitalize(StringInput::new(state, &plain(value))?))
}

fn escape(state: &State, value: &Value) -> Result<Value, Error> {
    filters::escape(state, &worded(value))
}

fn indent(state: &State, value: &Value, args: Rest<Value>) -> Result<Value, Error> {
    let (width, first_line, blank_lines, kwargs): (_, _, _, Kwargs) = from_args(&args)?;
    let value = plain(value);
    let value = StringInput::new(state, &value)?;
    filters::indent(value, width, first_line, blank_lines, kwargs)
}

fn join(state: &State, value: &Value, joiner: Option<Value>) -> Result<Value, Error> {
    let items = match value.try_iter() {
        Ok(items) => Value::from(items.map(|item| plain(&item)).collect::<Vec<_>>()),
        // Refused there, by its kind.
        Err(_) => value.clone(),
    };
    let joiner = joiner.as_ref().map(plain);
    let joiner = joiner
        .as_ref()
        .map(|joiner| StringInput::new(state, joiner));
    filters::join(state, &items, joiner.transpose()?)
}

fn last(value: &Value) -> Result<Value, Error> {
    filters::last(unmarked(value))
}

fn lines(value: &Value) -> Result<Value, Error> {
    filters::lines(&unmarked(value))
}

fn lower(state: &State, value: &Value) -> Result<Value, Error> {
    Ok(filters::lower(StringInput::new(state, &plain(value))?))
}

fn pprint(value: &Value) -> String {
    format!("{:#?}", worded(value))
}

fn replace(state: &State, value: &Value, from: &Value, to: &Value) -> Result<Value, Error> {
    let (value, from, to) = (plain(value), plain(from), plain(to));
    let input = |value| StringInput::new(state, value);
    filters::replace(state, input(&value)?, input(&from)?, input(&to)?)
}

fn reverse(value: &Value) -> Result<Value, Error> {
    filters::reverse(&unmarked(value))
}

fn safe(value: &Value) -> Value {
    Value::from_safe_string(text(value))
}

fn split(value: &Value, by: Option<Arc<str>>, most: Option<i64>) -> Result<Value, Error> {
    let parts = filters::split(&unmarked(value), by, most)?;
    Ok(Value::make_object_iterable(parts, |parts| {
        let mut parts = parts.try_iter().into_iter().flatten();
        // Of a length nothing knows beforehand.
        Box::new(std::iter::from_fn(move || parts.next()))
    }))
}

fn string(value: &Value) -> Value {
    match value.kind() {
        ValueKind::String => value.clone(),
        _ => Value::from(text(value)),
    }
}

fn title(state: &State, value: &Value) -> Result<String, Error> {
    let value = plain(value);
    let value = StringInput::new(state, &value)?;
    Ok(filters::title(Cow::Borrowed(value.as_str())))
}

fn trim(state: &State, value: &Value, chars: Option<Value>) -> Result<Value, Error> {
    let value = plain(value);
    let chars = chars.map(|chars| Cow::Owned(text(&chars)));
    Ok(filters::trim(StringInput::new(state, &value)?, chars))
}

fn upper(state: &State, value: &Value) -> Result<Value, Error> {
    Ok(filters::upper(StringInput::new(state, &plain(value))?))
}

fn is_endingwith(value: &Value, end: &Value) -> bool {
    checks::is_endingwith(text(value).into(), text(end).into())
}

fn is_in(state: &State, value: &Value, container: &Value) -> Result<bool, Error> {
    checks::is_in(state, &sought(value, container), container)
}

fn is_startingwith(value: &Value, start: &Value) -> bool {
    checks::is_startingwith(text(value).into(), text(start).into())
}

/// `value` as `in` looks for it in `container`: as text, in a string.
fn sought(value: &Value, container: &Value) -> Value {
    match (container.as_str(), value.as_str()) {
        (Some(_), None) => Value::from(text(value)),
        _ => value.clone(),
    }
}

fn format_printf(state: &State, format: &Value, args: Rest<Value>) -> Result<Value, Error> {
    let written = format.as_str().and_then(|text| format_words(text, &args));
    match written {
        Some((format, args)) => filters::format(state, &Value::from(format), Rest(args)),
        None => filters::format(state, &unmarked(format), args),
    }
}

/// A printf-style `format` and its `args`, with what each `%s` writes already cut to
/// its precision in bytes, or `None` for one minijinja is to refuse.
fn format_words(format: &str, args: &[Value]) -> Option<(String, Vec<Value>)> {
    let (mut written, mut given) = (String::new(), Vec::new());
    let mut positional = args.iter();
    let mut rest = format;
    while let Some((literal, spec)) = rest.split_once('%') {
        written.push_str(literal);
        written.push('%');
        if let Some(after) = spec.strip_prefix('%') {
            written.push('%');
            rest = after;
            continue;
        }
        let (arg, spec) = match spec.strip_prefix('(') {
            Some(keyed) => {
                let (key, spec) = keyed.split_once(')')?;
                let map = args.first().filter(|map| map.kind() == ValueKind::Map)?;
                let arg = map.get_attr(key).ok().filter(|arg| !arg.is_undefined())?;
                (arg, spec)
            }
            None => (positional.next()?.clone(), spec),
        };
        let digits =
            |text: &str| text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let flags = spec.len() - spec.trim_start_matches(['#', '0', '-', ' ', '+']).len();
        let width = flags + digits(&spec[flags..]);
        let precision = match spec[width..].strip_prefix('.') {
            Some(precision) => width + 1 + digits(precision),
            None => width,
        };
        let kind = spec[precision..].trim_start_matches(['h', 'l', 'L']);
        let kind = spec.len() - kind.len() + kind.chars().next()?.len_utf8();
        let is_text = spec[..kind].ends_with('s') && arg.kind() != ValueKind::Number;
        let said = is_text.then(|| text(&arg));
        // A boolean was never cut, nor a cut made inside a character.
        let bytes = spec[width..precision].trim_start_matches('.').parse().ok();
        let cut = match (&said, bytes) {
            (Some(_), _) if arg.kind() == ValueKind::Bool => None,
            (Some(said), Some(bytes)) if bytes < said.len() => said.get(..bytes),
            _ => None,
        };
        let whole = said.is_some() && (cut.is_some() || arg.kind() == ValueKind::Bool);
        written.push_str(&spec[..if whole { width } else { precision }]);
        written.push_str(&spec[precision..kind]);
        given.push(match (cut, &said) {
            (Some(cut), _) => Value::from(cut),
            (None, Some(said)) => Value::from(said.as_str()),
            (None, None) => arg,
        });
        rest = &spec[kind..];
    }
    written.push_str(rest);
    Some((written, given))
}

/// `debug`, which writes its arguments, or without any what the template can see.
#[derive(Debug)]
struct Debug;

impl Object for Debug {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::NonEnumerable
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("minijinja::functions::builtins::debug")
    }

    fn call(self: &Arc<Self>, state: &State<'_, '_>, args: &[Value]) -> Result<Value, Error> {
        Ok(Value::from(match args {
            [] => debug_state(state),
            [value] => pprint(value),
            values => format!("{:#?}", values.iter().map(worded).collect::<Vec<_>>()),
        }))
    }
}

/// Everything `state` holds, its variables in words.
fn debug_state(state: &State) -> String {
    struct Variables(Vec<(String, Value)>);
    impl fmt::Debug for Variables {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let pairs = self.0.iter().map(|(name, value)| (name, value));
            f.debug_map().entries(pairs).finish()
        }
    }
    struct Held(Variables);
    impl fmt::Debug for Held {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("State").field("ctx", &self.0).finish()
        }
    }
    let whole = format!("{state:#?}");
    // A string is written with its newlines escaped, so each of these is a field.
    let (Some(ctx), Some(env)) = (whole.find("\n    ctx: "), whole.rfind("\n    env: ")) else {
        return whole;
    };
    // Those it names: `known_variables` has the globals too.
    let mut names = Vec::from_iter(state.known_variables());
    names.retain(|name| whole[ctx..env].contains(&format!("\n        {name:?}: ")));
    names.sort();
    let variables = names.into_iter().map(|name| {
        let value = state.lookup(&name).unwrap_or_default();
        (name.into_owned(), worded(&value))
    });
    let held = format!("{:#?}", Held(Variables(variables.collect())));
    let held = held.trim_start_matches("State {").trim_end_matches("\n}");
    format!("{}{held}{}", &whole[..ctx], &whole[env..])
}

/// An expression that writes nothing, and that minijinja works out only as it runs. It
/// names no variable, since a template can set one of any name.
const NOTHING: &str = "(''|string)";

/// `template` with [`NOTHING`] beside each `~`, and before each string `in` looks through,
/// so that minijinja leaves them to run rather than working out one made of literals
/// alone, in its own words, as it compiles.
fn unfolded<'a>(template: &'a str, config: &TemplateConfig) -> Cow<'a, str> {
    let mut source = String::new();
    let mut copied = 0;
    let mut insert = |at: usize, text: &str| {
        source.push_str(&template[copied..at]);
        source.push_str(text);
        copied = at;
    };
    let (mut after_in, mut strings_end) = (false, None);
    let tokens = tokenize(
        template,
        false,
        config.syntax_config.clone(),
        config.ws_config,
    );
    for token in tokens {
        // Refused again, with its place, by the compiler.
        let Ok((token, span)) = token else {
            return Cow::Borrowed(template);
        };
        let is_string = matches!(token, Token::Str(_) | Token::String(_));
        if is_string && (after_in || strings_end.is_some()) {
            if strings_end.is_none() {
                insert(span.start_offset as usize, &format!("({NOTHING}~"));
            }
            strings_end = Some(span.end_offset as usize);
            after_in = false;
            continue;
        }
        if let Some(end) = strings_end.take() {
            insert(end, ")");
        }
        if matches!(token, Token::Tilde) {
            insert(span.end_offset as usize, &format!("{NOTHING}~"));
        }
        after_in =
            matches!(token, Token::Ident("in")) || (after_in && matches!(token, Token::ParenOpen));
    }
    if copied == 0 {
        return Cow::Borrowed(template);
    }
    source.push_str(&template[copied..]);
    Cow::Owned(source)
}

/// `instructions`, with `~` and `in` given their operands in words, and each loop that
/// sets a variable keeping what it set from one turn to the next.
fn adjusted(instructions: Instructions<'_>) -> Instructions<'_> {
    let all: Vec<&Instruction> = (0..).map_while(|at| instructions.get(at)).collect();
    let (starts, ends) = setting_loops(&all);
    let concat = Value::from_function(|both: Vec<Value>| both.iter().map(text).collect::<String>());
    // `UnpackList` puts the first of its list on top.
    let seek = Value::from_function(|both: Vec<Value>| match both.as_slice() {
        [value, container] => vec![container.clone(), sought(value, container)],
        _ => both,
    });
    // `function` of the two values on top, as a list.
    let call = |function: &Value| {
        [
            Instruction::BuildList(Some(2)),
            Instruction::LoadConst(function.clone()),
            Instruction::Swap,
            Instruction::CallObject(Some(2)),
        ]
    };
    // What replaces each instruction, and which of it a jump there lands on.
    let replaced: Vec<(Vec<Instruction>, usize)> = all
        .iter()
        .enumerate()
        .map(|(at, &instruction)| match instruction {
            Instruction::StringConcat => (call(&concat).to_vec(), 0),
            Instruction::In => (sought_first(call(&seek), instruction), 0),
            Instruction::CompareAndPreserve(op)
                if matches!(format!("{op:?}").as_str(), "In" | "NotIn") =>
            {
                (sought_first(call(&seek), instruction), 0)
            }
            _ if starts.contains(&at) => (vec![Instruction::PushWith, instruction.clone()], 1),
            _ if ends.contains(&at) => (vec![Instruction::PopFrame, instruction.clone()], 0),
            _ => (vec![instruction.clone()], 0),
        })
        .collect();
    if replaced.iter().all(|(with, _)| with.len() == 1) {
        return instructions;
    }

    let mut length = 0;
    let mut landings: Vec<u32> = Vec::with_capacity(replaced.len() + 1);
    for (with, landing) in &replaced {
        landings.push((length + landing) as u32);
        length += with.len();
    }
    landings.push(length as u32);

    let mut rewritten = Instructions::new(instructions.name(), instructions.source());
    for (at, (with, _)) in (0u32..).zip(replaced) {
        for mut instruction in with {
            match &mut instruction {
                Instruction::Iterate(to)
                | Instruction::Jump(to)
                | Instruction::JumpIfFalse(to)
                | Instruction::JumpIfFalseOrPop(to)
                | Instruction::JumpIfTrueOrPop(to)
                | Instruction::BuildMacro(_, to, _) => *to = landings[*to as usize],
                _ => {}
            }
            match (instructions.get_span(at), instructions.get_line(at)) {
                (Some(span), _) => rewritten.add_with_span(instruction, span),
                (None, Some(line)) => rewritten.add_with_line(instruction, line as u16),
                (None, None) => rewritten.add(instruction),
            };
        }
    }
    rewritten
}

fn sought_first<'s>(
    seek: [Instruction<'s>; 4],
    instruction: &Instruction<'s>,
) -> Vec<Instruction<'s>> {
    let then = [Instruction::UnpackList(2), instruction.clone()];
    seek.into_iter().chain(then).collect()
}

/// Where each loop whose body sets a variable takes its next item, and where it ends.
fn setting_loops(all: &[&Instruction]) -> (BTreeSet<usize>, BTreeSet<usize>) {
    let (mut starts, mut ends) = (BTreeSet::new(), BTreeSet::new());
    for (at, instruction) in all.iter().enumerate() {
        let Instruction::Iterate(end) = instruction else {
            continue;
        };
        let end = *end as usize;
        // The loop's own variables come first, and are set anew at every turn.
        let own = |one: &&&Instruction| {
            matches!(one, Instruction::StoreLocal(_) | Instruction::UnpackList(_))
        };
        let mut body = all[at + 1..end].iter().skip_while(own);
        if body.any(|one| matches!(one, Instruction::StoreLocal(_))) {
            starts.insert(at);
            ends.insert(end);
        }
    }
    (starts, ends)
}
