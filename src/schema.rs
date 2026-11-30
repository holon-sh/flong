use std::collections::BTreeMap;
use std::rc::Rc;

use crate::contract::{Refusal, Schema, refuse};
use crate::json::{Object, Value, encode};
use crate::names::Map;

const DEPTH_LIMIT: usize = 128;

static TRUE: Value = Value::Bool(true);
static NO_PROPERTIES: Object = Object::new();

#[derive(Clone, Debug)]
pub struct Parsed {
    pub definition: String,
    pub kind: Rc<Kind>,
}

#[derive(Debug)]
pub enum Kind {
    Unknown,
    Never,
    String,
    Integer,
    Number,
    Boolean,
    Null,
    Literal(Literal),
    Array(Parsed),
    Tuple {
        prefix: Vec<Parsed>,
        min: i64,
        rest: Rest,
    },
    Object {
        fields: Vec<Field>,
        rest: Rest,
    },
    Union(Vec<Parsed>),
    Intersection(Vec<Parsed>),
    Declared(CyclicId),
    File,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LiteralKind {
    Null,
    Bool(bool),
    Number,
    String,
    Composite,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Literal {
    pub kind: LiteralKind,
    pub json: String,
}

impl Literal {
    fn of(value: &Value) -> Literal {
        let kind = match value {
            Value::Null => LiteralKind::Null,
            Value::Bool(value) => LiteralKind::Bool(*value),
            Value::Number(_) => LiteralKind::Number,
            Value::String(_) => LiteralKind::String,
            Value::Array(_) | Value::Object(_) => LiteralKind::Composite,
        };
        Literal {
            kind,
            json: encode(value),
        }
    }
}

#[derive(Debug)]
pub enum Rest {
    Implicit,
    Closed,
    Open { value: Parsed, recursive: bool },
}

#[derive(Debug)]
pub struct Field {
    pub name: String,
    pub value: Parsed,
    pub required: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CyclicId(pub usize);

pub struct Cyclic {
    pub definition: String,
    pub value: Parsed,
}

pub struct ParsedShape {
    pub value: Parsed,
    pub named: Vec<(String, Parsed)>,
    pub declared: Vec<CyclicId>,
}

impl Parsed {
    pub fn of(kind: Kind) -> Parsed {
        Parsed {
            definition: String::new(),
            kind: Rc::new(kind),
        }
    }
}

impl Kind {
    pub fn code(&self) -> u8 {
        match self {
            Kind::Unknown => 0,
            Kind::Never => 1,
            Kind::String => 2,
            Kind::Integer => 3,
            Kind::Number => 4,
            Kind::Boolean => 5,
            Kind::Null => 6,
            Kind::Literal(_) => 7,
            Kind::Array(_) => 8,
            Kind::Tuple { .. } => 9,
            Kind::Object { .. } => 10,
            Kind::Union(_) => 11,
            Kind::Intersection(_) => 12,
            Kind::Declared(_) => 13,
            Kind::File => 14,
        }
    }

    fn object(fields: Vec<Field>, rest: Rest) -> Kind {
        let rest = match rest {
            Rest::Implicit if !fields.is_empty() => Rest::Closed,
            rest => rest,
        };
        Kind::Object { fields, rest }
    }
}

impl Rest {
    pub fn code(&self) -> u8 {
        match self {
            Rest::Implicit => 0,
            Rest::Closed => 1,
            Rest::Open { .. } => 2,
        }
    }

    pub fn recursive(&self) -> bool {
        matches!(
            self,
            Rest::Open {
                recursive: true,
                ..
            }
        )
    }
}

impl ParsedShape {
    pub fn unknown() -> ParsedShape {
        ParsedShape {
            value: Parsed::of(Kind::Unknown),
            named: Vec::new(),
            declared: Vec::new(),
        }
    }
}

pub fn parse_shape(
    schema: Option<&Schema>,
    files: bool,
    cyclic: &mut Vec<Cyclic>,
) -> Result<ParsedShape, Refusal> {
    let Some(schema) = schema else {
        return Ok(ParsedShape::unknown());
    };
    let root = schema.value();
    let mut parser = Parser {
        root,
        files,
        names: Map::default(),
        references: Vec::new(),
        open: Vec::new(),
        deepest: 0,
        mentions: 0,
        cyclic,
    };
    let value = parser.reference("#", 0)?;
    let mut named = BTreeMap::new();
    if let Value::Object(object) = root {
        for section in ["definitions", "$defs"] {
            if let Some(Value::Object(definitions)) = object.get(section) {
                for name in definitions.keys() {
                    let pointer = format!("#/{section}/{}", escape_pointer_token(name));
                    named.insert(name.clone(), parser.reference(&pointer, 0)?);
                }
            }
        }
    }
    let mut recursive: Vec<(&String, CyclicId)> = parser
        .names
        .iter()
        .filter_map(|(name, &id)| match parser.references[id].cached {
            Cached::Declared(cyclic) => Some((name, cyclic)),
            _ => None,
        })
        .collect();
    recursive.sort_by(|a, b| a.0.cmp(b.0));
    let declared = recursive.into_iter().map(|(_, cyclic)| cyclic).collect();
    Ok(ParsedShape {
        value,
        named: named.into_iter().collect(),
        declared,
    })
}

fn escape_pointer_token(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

fn unescape_pointer_token(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}

fn pointer<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    if path.is_empty() {
        return Some(root);
    }
    let mut target = root;
    for token in path.strip_prefix('/')?.split('/') {
        let token = unescape_pointer_token(token);
        target = match target {
            Value::Object(object) => object.get(&token)?,
            Value::Array(items) => {
                if token.starts_with('+') || (token.starts_with('0') && token.len() != 1) {
                    return None;
                }
                items.get(usize::try_from(token.parse::<i64>().ok()?).ok()?)?
            }
            _ => return None,
        };
    }
    Some(target)
}

fn definition_name(reference: &str) -> Option<String> {
    ["#/definitions/", "#/$defs/"]
        .into_iter()
        .find_map(|section| {
            reference
                .strip_prefix(section)
                .filter(|name| !name.contains('/'))
        })
        .map(unescape_pointer_token)
        .filter(|name| !name.is_empty())
}

fn combinator(object: &Object) -> Option<(bool, &[Value])> {
    [("anyOf", true), ("oneOf", true), ("allOf", false)]
        .into_iter()
        .find_map(|(key, union)| match object.get(key) {
            Some(Value::Array(items)) => Some((union, items.as_slice())),
            _ => None,
        })
}

fn transparent_references(schema: &Value) -> Vec<&str> {
    let mut names = Vec::new();
    let mut pending = vec![schema];
    while let Some(schema) = pending.pop() {
        let Value::Object(object) = schema else {
            continue;
        };
        if let Some(Value::String(next)) = object.get("$ref") {
            names.push(next.as_str());
        } else if let Some((_, items)) = combinator(object) {
            pending.extend(items.iter().rev());
        }
    }
    names
}

fn alias(mut schema: &Value) -> bool {
    loop {
        let Value::Object(object) = schema else {
            return false;
        };
        if let Some(Value::String(_)) = object.get("$ref") {
            return true;
        }
        match combinator(object) {
            Some((_, [only])) => schema = only,
            _ => return false,
        }
    }
}

fn int64(text: &str) -> i64 {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    text.parse().unwrap_or(if text.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    })
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Unchecked,
    Target,
    Alias,
    SelfDefined,
    Expanding,
}

enum Cached {
    Empty,
    Declared(CyclicId),
    Inline { value: Parsed, span: usize },
}

struct Reference<'a> {
    target: Result<&'a Value, String>,
    state: State,
    stack_index: usize,
    cached: Cached,
}

struct Frame<'a> {
    index: usize,
    names: Vec<&'a str>,
    next: usize,
    low: usize,
    alias: bool,
}

struct Parser<'a, 'c> {
    root: &'a Value,
    files: bool,
    names: Map<String, usize>,
    references: Vec<Reference<'a>>,
    open: Vec<usize>,
    deepest: usize,
    mentions: usize,
    cyclic: &'c mut Vec<Cyclic>,
}

impl<'a> Parser<'a, '_> {
    fn resolve(&mut self, name: &str) -> usize {
        if let Some(&id) = self.names.get(name) {
            return id;
        }
        let target = match name.strip_prefix('#') {
            None => Err(format!("external schema reference is unsupported: {name}")),
            Some(path) => pointer(self.root, path)
                .ok_or_else(|| format!("unresolved schema reference: {name}")),
        };
        self.references.push(Reference {
            target,
            state: State::Unchecked,
            stack_index: 0,
            cached: Cached::Empty,
        });
        self.names
            .insert(name.to_string(), self.references.len() - 1);
        self.references.len() - 1
    }

    fn reference(&mut self, name: &str, depth: usize) -> Result<Parsed, Refusal> {
        let id = self.resolve(name);
        let target = match &self.references[id].target {
            Ok(target) => *target,
            Err(error) => return Err(Refusal(error.clone())),
        };
        if self.references[id].state == State::Expanding
            && !matches!(self.references[id].cached, Cached::Declared(_))
        {
            self.cyclic.push(Cyclic {
                definition: String::new(),
                value: Parsed::of(Kind::Unknown),
            });
            self.references[id].cached = Cached::Declared(CyclicId(self.cyclic.len() - 1));
        }
        if let Cached::Declared(cyclic) = self.references[id].cached {
            self.mentions += 1;
            return Ok(Parsed::of(Kind::Declared(cyclic)));
        }
        if self.references[id].state == State::Unchecked {
            self.connect(id);
        }
        if self.references[id].state == State::SelfDefined {
            return Ok(Parsed::of(Kind::Unknown));
        }
        if let Cached::Inline { value, span } = &self.references[id].cached {
            let peak = depth + span - 1;
            if peak <= DEPTH_LIMIT {
                self.deepest = self.deepest.max(peak);
                return Ok(value.clone());
            }
        }
        let state = self.references[id].state;
        if state == State::Target {
            self.references[id].state = State::Expanding;
        }
        let (before, outer) = (self.mentions, self.deepest);
        self.deepest = depth;
        let parsed = self.parse(target, depth);
        let peak = self.deepest;
        self.deepest = outer.max(peak);
        self.references[id].state = state;
        let mut value = parsed?;
        if state == State::Target
            && let Some(definition) = definition_name(name)
        {
            value.definition = definition;
        }
        if let Cached::Declared(cyclic) = self.references[id].cached {
            let definition = std::mem::take(&mut value.definition);
            self.cyclic[cyclic.0] = Cyclic { definition, value };
            return Ok(Parsed::of(Kind::Declared(cyclic)));
        }
        if self.mentions == before && peak <= DEPTH_LIMIT {
            self.references[id].cached = Cached::Inline {
                value: value.clone(),
                span: peak - depth + 1,
            };
        }
        Ok(value)
    }

    fn frame(&mut self, reference: usize) -> Frame<'a> {
        self.open.push(reference);
        let index = self.open.len();
        self.references[reference].stack_index = index;
        let (names, alias) = match self.references[reference].target {
            Ok(target) => (transparent_references(target), alias(target)),
            Err(_) => (Vec::new(), false),
        };
        Frame {
            index,
            names,
            next: 0,
            low: usize::MAX,
            alias,
        }
    }

    fn connect(&mut self, reference: usize) {
        let mut frames = vec![self.frame(reference)];
        while let Some(frame) = frames.last_mut() {
            if let Some(&name) = frame.names.get(frame.next) {
                frame.next += 1;
                let next = self.resolve(name);
                let found = &self.references[next];
                if found.target.is_ok() {
                    if found.stack_index != 0 {
                        frame.low = frame.low.min(found.stack_index);
                    } else if found.state == State::Unchecked {
                        let child = self.frame(next);
                        frames.push(child);
                    }
                }
                continue;
            }
            let Frame {
                index, low, alias, ..
            } = *frame;
            frames.pop();
            if low >= index {
                let state = match (low == index, alias) {
                    (true, _) => State::SelfDefined,
                    (false, true) => State::Alias,
                    (false, false) => State::Target,
                };
                for member in self.open.drain(index - 1..) {
                    self.references[member].state = state;
                    self.references[member].stack_index = 0;
                }
            }
            if let Some(parent) = frames.last_mut() {
                parent.low = parent.low.min(low);
            }
        }
    }

    fn parse(&mut self, schema: &Value, depth: usize) -> Result<Parsed, Refusal> {
        self.parse_as(schema, None, depth)
    }

    fn parse_as(
        &mut self,
        schema: &Value,
        kind: Option<&Value>,
        depth: usize,
    ) -> Result<Parsed, Refusal> {
        self.deepest = self.deepest.max(depth);
        if depth > DEPTH_LIMIT {
            return Ok(Parsed::of(Kind::Unknown));
        }
        match schema {
            Value::Object(object) => {
                self.object(schema, object, kind.or(object.get("type")), depth)
            }
            Value::Bool(false) => Ok(Parsed::of(Kind::Never)),
            Value::Bool(true) => Ok(Parsed::of(Kind::Unknown)),
            _ => refuse!("schema must be an object or boolean"),
        }
    }

    fn parse_all(&mut self, items: &[Value], depth: usize) -> Result<Vec<Parsed>, Refusal> {
        items
            .iter()
            .map(|item| self.parse(item, depth + 1))
            .collect()
    }

    fn object(
        &mut self,
        schema: &Value,
        object: &Object,
        kind: Option<&Value>,
        depth: usize,
    ) -> Result<Parsed, Refusal> {
        if self.files && object.contains_key("x-mcp-file") {
            return Ok(Parsed::of(Kind::File));
        }
        if let Some(Value::String(reference)) = object.get("$ref") {
            return self.reference(reference, depth + 1);
        }
        if let Some((union, items)) = combinator(object) {
            let types = self.parse_all(items, depth)?;
            if let [only] = types.as_slice()
                && matches!(*only.kind, Kind::Declared(_))
            {
                return Ok(only.clone());
            }
            return Ok(Parsed::of(if union {
                Kind::Union(types)
            } else {
                Kind::Intersection(types)
            }));
        }
        if let Some(value) = object.get("const") {
            return Ok(Parsed::of(Kind::Literal(Literal::of(value))));
        }
        if let Some(Value::Array(values)) = object.get("enum") {
            return Ok(Parsed::of(Kind::Union(
                values
                    .iter()
                    .map(|value| Parsed::of(Kind::Literal(Literal::of(value))))
                    .collect(),
            )));
        }
        if let Some(Value::Array(kinds)) = kind {
            let types = kinds
                .iter()
                .map(|kind| self.parse_as(schema, Some(kind), depth + 1))
                .collect::<Result<_, _>>()?;
            return Ok(Parsed::of(Kind::Union(types)));
        }
        let name = match kind {
            Some(Value::String(name)) => Some(name.as_str()),
            _ => None,
        };
        Ok(Parsed::of(match name {
            Some("string") => Kind::String,
            Some("integer") => Kind::Integer,
            Some("number") => Kind::Number,
            Some("boolean") => Kind::Boolean,
            Some("null") => Kind::Null,
            Some("array") => return self.array(object, depth),
            Some("object") => return self.fields(object, depth),
            None if object.contains_key("properties") => return self.fields(object, depth),
            _ => Kind::Unknown,
        }))
    }

    fn array(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        let declared = object.contains_key("prefixItems");
        if let Some(Value::Array(prefix)) =
            object.get(if declared { "prefixItems" } else { "items" })
        {
            let prefix = self.parse_all(prefix, depth)?;
            let rest = self.rest(
                object.get(if declared { "items" } else { "additionalItems" }),
                depth,
            )?;
            let min = match object.get("minItems") {
                Some(Value::Number(count)) => int64(count).max(0),
                _ => 0,
            };
            return Ok(Parsed::of(Kind::Tuple { prefix, min, rest }));
        }
        let item = self.parse(object.get("items").unwrap_or(&TRUE), depth + 1)?;
        Ok(Parsed::of(Kind::Array(item)))
    }

    fn fields(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        let properties = match object.get("properties") {
            Some(Value::Object(properties)) => properties,
            _ => &NO_PROPERTIES,
        };
        let mut fields = Vec::with_capacity(properties.len());
        for (name, schema) in properties {
            fields.push(Field {
                name: name.clone(),
                value: self.parse(schema, depth + 1)?,
                required: false,
            });
        }
        if !fields.is_empty()
            && let Some(Value::Array(required)) = object.get("required")
        {
            for entry in required {
                if let Value::String(name) = entry
                    && let Ok(i) = fields.binary_search_by(|field| field.name.as_str().cmp(name))
                {
                    fields[i].required = true;
                }
            }
        }
        let rest = self.rest(object.get("additionalProperties"), depth)?;
        let titled = !fields.is_empty();
        let mut value = Parsed::of(Kind::object(fields, rest));
        if let Some(Value::String(title)) = object.get("title")
            && titled
        {
            value.definition = title.clone();
        }
        Ok(value)
    }

    fn rest(&mut self, value: Option<&Value>, depth: usize) -> Result<Rest, Refusal> {
        match value {
            None => Ok(Rest::Implicit),
            Some(Value::Bool(false)) => Ok(Rest::Closed),
            Some(value) => {
                let before = self.mentions;
                let value = self.parse(value, depth + 1)?;
                Ok(Rest::Open {
                    value,
                    recursive: self.mentions > before,
                })
            }
        }
    }
}
