use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ptr;
use std::rc::Rc;

use crate::json::{Object, Value, encode};
use crate::names::Map;
use crate::sha256;
use crate::tools::{Refusal, refuse, tags};

pub const DEPTH_LIMIT: usize = 128;

static TRUE: Value = Value::Bool(true);
static NO_PROPERTIES: Object = Object::new();

#[derive(Clone)]
pub struct Parsed {
    pub definition: String,
    node: Rc<Node>,
}

struct Node {
    kind: Kind,
    key: RefCell<Key>,
}

struct Key {
    digest: Option<[u8; 32]>,
    unkeyed: Vec<usize>,
    recursive: bool,
}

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
}

#[derive(Clone, PartialEq)]
pub enum LiteralKind {
    Null,
    Bool(bool),
    Number,
    String,
    Composite,
}

#[derive(Clone, PartialEq)]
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

pub enum Rest {
    Implicit,
    Closed,
    Open(Parsed),
}

pub struct Field {
    pub name: String,
    pub value: Parsed,
    pub required: bool,
    pub tags: Vec<String>,
}

#[derive(Clone, Copy)]
pub struct CyclicId(pub usize);

pub struct Cyclic {
    pub definition: String,
    pub value: Parsed,
}

pub struct ParsedShape {
    pub value: Parsed,
    pub named: BTreeMap<String, Parsed>,
    pub declared: Vec<Parsed>,
}

impl Parsed {
    fn new(kind: Kind) -> Parsed {
        let key = key_of(&kind);
        Parsed::keyed(kind, key)
    }

    fn keyed(kind: Kind, key: Key) -> Parsed {
        Parsed {
            definition: String::new(),
            node: Rc::new(Node {
                kind,
                key: RefCell::new(key),
            }),
        }
    }

    pub fn kind(&self) -> &Kind {
        &self.node.kind
    }

    pub fn key(&self) -> Vec<u8> {
        let mut key = self.definition.clone().into_bytes();
        key.extend_from_slice(digest(&self.node.key.borrow()));
        key
    }

    pub fn recursive(&self) -> bool {
        self.node.key.borrow().recursive
    }

    fn unkeyed(&self) -> bool {
        !self.node.key.borrow().unkeyed.is_empty()
    }
}

fn digest(key: &Key) -> &[u8] {
    key.digest.as_ref().map_or(&[], |digest| digest.as_slice())
}

const DECLARED: u8 = 13;

fn key_of(kind: &Kind) -> Key {
    let mut encoding = vec![kind.code()];
    let (mut unkeyed, mut recursive) = (Vec::new(), false);
    let mut numbers = Map::default();
    let mut member = |encoding: &mut Vec<u8>, member: &Parsed| {
        let key = member.node.key.borrow();
        recursive |= key.recursive;
        append_string(encoding, member.definition.as_bytes());
        append_key(encoding, &key, &mut |reference| {
            *numbers.entry(reference).or_insert_with(|| {
                unkeyed.push(reference);
                unkeyed.len() - 1
            })
        });
    };
    match kind {
        Kind::Literal(literal) => append_string(&mut encoding, literal.json.as_bytes()),
        Kind::Tuple { min, .. } => append_uvarint(&mut encoding, *min as u64),
        _ => {}
    }
    let (items, fields, rest) = kind.members();
    append_uvarint(&mut encoding, items.len() as u64);
    for item in items {
        member(&mut encoding, item);
    }
    append_uvarint(&mut encoding, fields.len() as u64);
    for field in fields {
        append_string(&mut encoding, field.name.as_bytes());
        encoding.extend_from_slice(if field.required { b"true" } else { b"false" });
        append_uvarint(&mut encoding, field.tags.len() as u64);
        for tag in &field.tags {
            append_string(&mut encoding, tag.as_bytes());
        }
        member(&mut encoding, &field.value);
    }
    encoding.push(rest.map_or(0, Rest::code));
    if let Some(Rest::Open(value)) = rest {
        member(&mut encoding, value);
    }
    Key {
        digest: Some(sha256::sum(&encoding)),
        unkeyed,
        recursive,
    }
}

fn append_key(encoding: &mut Vec<u8>, key: &Key, number: &mut dyn FnMut(usize) -> usize) {
    append_string(encoding, digest(key));
    append_uvarint(encoding, key.unkeyed.len() as u64);
    for &reference in &key.unkeyed {
        append_uvarint(encoding, number(reference) as u64);
    }
}

fn append_string(encoding: &mut Vec<u8>, text: &[u8]) {
    append_uvarint(encoding, text.len() as u64);
    encoding.extend_from_slice(text);
}

fn append_uvarint(encoding: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        encoding.push(value as u8 | 0x80);
        value >>= 7;
    }
    encoding.push(value as u8);
}

impl Kind {
    fn code(&self) -> u8 {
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
            Kind::Declared(_) => DECLARED,
        }
    }

    pub fn members(&self) -> (&[Parsed], &[Field], Option<&Rest>) {
        match self {
            Kind::Array(item) => (std::slice::from_ref(item), &[], None),
            Kind::Tuple { prefix, rest, .. } => (prefix, &[], Some(rest)),
            Kind::Object { fields, rest } => (&[], fields, Some(rest)),
            Kind::Union(items) | Kind::Intersection(items) => (items, &[], None),
            Kind::Unknown
            | Kind::Never
            | Kind::String
            | Kind::Integer
            | Kind::Number
            | Kind::Boolean
            | Kind::Null
            | Kind::Literal(_)
            | Kind::Declared(_) => (&[], &[], None),
        }
    }
}

impl Rest {
    fn code(&self) -> u8 {
        match self {
            Rest::Implicit => 0,
            Rest::Closed => 1,
            Rest::Open(_) => 2,
        }
    }
}

pub fn parse_shape(
    root: &Value,
    cyclic: &mut Vec<Cyclic>,
    tagged: bool,
) -> Result<ParsedShape, Refusal> {
    let mut parser = Parser {
        root,
        tagged,
        located: Map::default(),
        references: Vec::new(),
        open: Vec::new(),
        deepest: 0,
        waiting: Vec::new(),
        recursive: Vec::new(),
        cyclic,
    };
    let whole = parser.place(root, "", "#".into());
    let mut definitions = Vec::new();
    if let Value::Object(object) = root {
        for section in ["definitions", "$defs"] {
            if let Some(Value::Object(defined)) = object.get(section) {
                for (name, definition) in defined {
                    let pointer = format!("#/{section}/{}", escape_pointer_token(name));
                    definitions.push((name, parser.place(definition, name, pointer)));
                }
            }
        }
    }
    let mut pending = vec![root];
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(object) => {
                if let Some(Value::String(name)) = object.get("$ref") {
                    let _ = parser.resolve(name);
                }
                pending.extend(object.values());
            }
            Value::Array(items) => pending.extend(items),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }
    let value = parser.expand(whole, 0)?;
    let mut named = BTreeMap::new();
    for (name, definition) in definitions {
        named.insert(name.clone(), parser.expand(definition, 0)?);
    }
    let mut recursive: Vec<(&str, usize)> = parser
        .references
        .iter()
        .filter_map(|reference| match reference.cached {
            Cached::Declared(recursive) => Some((&*reference.pointer, recursive)),
            Cached::Empty | Cached::Inline { .. } => None,
        })
        .collect();
    recursive.sort_unstable();
    let declared = recursive
        .into_iter()
        .map(|(_, recursive)| parser.recursive[recursive].mention.clone())
        .collect();
    Ok(ParsedShape {
        value,
        named,
        declared,
    })
}

fn escape_pointer_token(token: &str) -> Cow<'_, str> {
    if !token.bytes().any(|byte| matches!(byte, b'~' | b'/')) {
        return token.into();
    }
    token.replace('~', "~0").replace('/', "~1").into()
}

fn decode_fragment(fragment: &str) -> Option<Cow<'_, str>> {
    if !fragment.as_bytes().contains(&b'%') {
        return Some(fragment.into());
    }
    let mut pieces = fragment.split('%');
    let mut decoded = pieces.next()?.as_bytes().to_vec();
    for piece in pieces {
        let hex = |digit: &u8| (*digit as char).to_digit(16);
        let escape = match piece.as_bytes() {
            [high, low, rest @ ..] => hex(high)
                .zip(hex(low))
                .map(|(high, low)| ((high << 4 | low) as u8, rest)),
            _ => None,
        };
        let (byte, rest) = escape.unwrap_or((b'%', piece.as_bytes()));
        decoded.push(byte);
        decoded.extend_from_slice(rest);
    }
    String::from_utf8(decoded).ok().map(Cow::Owned)
}

fn unescape_pointer_token(token: &str) -> Cow<'_, str> {
    if !token.as_bytes().contains(&b'~') {
        return token.into();
    }
    token.replace("~1", "/").replace("~0", "~").into()
}

pub fn locate<'a>(root: &'a Value, fragment: &str) -> Option<(&'a Value, String)> {
    let path = decode_fragment(fragment)?;
    let (mut target, mut pointer) = (root, String::with_capacity(path.len() + 1));
    pointer.push('#');
    if path.is_empty() {
        return Some((target, pointer));
    }
    for token in path.strip_prefix('/')?.split('/') {
        let token = unescape_pointer_token(token);
        let step = match target {
            Value::Object(object) => {
                target = object.get(&*token)?;
                escape_pointer_token(&token)
            }
            Value::Array(items) => {
                if token.starts_with('+') || (token.starts_with('0') && token.len() != 1) {
                    return None;
                }
                let index = usize::try_from(token.parse::<i64>().ok()?).ok()?;
                target = items.get(index)?;
                index.to_string().into()
            }
            _ => return None,
        };
        pointer.push('/');
        pointer.push_str(&step);
    }
    Some((target, pointer))
}

/// Keywords whose value is a schema, an array of schemas or an object of
/// schemas, in [JSON Schema 2020-12](https://json-schema.org/draft/2020-12/json-schema-core#section-10)
/// and the drafts MCP servers still write.
const SUBSCHEMA: [&str; 11] = [
    "additionalItems",
    "additionalProperties",
    "contains",
    "else",
    "if",
    "items",
    "not",
    "propertyNames",
    "then",
    "unevaluatedItems",
    "unevaluatedProperties",
];
const SUBSCHEMAS: [&str; 5] = ["allOf", "anyOf", "items", "oneOf", "prefixItems"];
const NAMED_SUBSCHEMAS: [&str; 6] = [
    "$defs",
    "definitions",
    "dependentSchemas",
    "dependencies",
    "patternProperties",
    "properties",
];

/// Each [reference](https://json-schema.org/draft/2020-12/json-schema-core#section-8.2.3.1)
/// in a schema that points at nothing within it, once, in the order it is
/// met. Every place the schema's references lead is searched, so this names
/// each reference that parsing the schema leaves out.
pub fn unresolved(root: &Value) -> Vec<&str> {
    let (mut found, mut seen, mut pending) = (Vec::new(), BTreeSet::new(), vec![root]);
    while let Some(schema) = pending.pop() {
        let Value::Object(object) = schema else {
            continue;
        };
        if !seen.insert(ptr::from_ref(schema)) {
            continue;
        }
        if let Some(Value::String(name)) = object.get("$ref") {
            match name.strip_prefix('#').and_then(|at| locate(root, at)) {
                Some((target, _)) => pending.push(target),
                None if !found.contains(&name.as_str()) => found.push(name.as_str()),
                None => {}
            }
        }
        let mut within = Vec::new();
        for (key, value) in object {
            match value {
                Value::Array(items) if SUBSCHEMAS.contains(&key.as_str()) => within.extend(items),
                Value::Object(named) if NAMED_SUBSCHEMAS.contains(&key.as_str()) => {
                    within.extend(named.values());
                }
                _ if SUBSCHEMA.contains(&key.as_str()) => within.push(value),
                _ => {}
            }
        }
        pending.extend(within.into_iter().rev());
    }
    found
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

fn count(text: &str) -> i64 {
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let digits = digits.trim_start_matches('0');
    let shift = match exponent.parse::<i64>() {
        Ok(exponent) => exponent.saturating_sub(fraction.len() as i64),
        Err(_) if exponent.starts_with('-') => i64::MIN,
        Err(_) => i64::MAX,
    };
    let kept = (digits.len() as i64).saturating_add(shift);
    if text.starts_with('-') || digits.is_empty() || kept <= 0 {
        return 0;
    }
    if kept > 19 {
        return i64::MAX;
    }
    let kept = kept as usize;
    if digits.bytes().skip(kept).any(|b| b != b'0') {
        return 0;
    }
    format!("{:0<kept$}", &digits[..kept.min(digits.len())])
        .parse()
        .unwrap_or(i64::MAX)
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
    Declared(usize),
    Inline { value: Parsed, span: usize },
}

struct Recursive {
    cyclic: CyclicId,
    mention: Parsed,
    open: bool,
    awaits: usize,
}

enum Waiting {
    Value(Parsed),
    Recursive { root: usize, inside: Vec<Waiting> },
}

struct Reference<'a> {
    target: &'a Value,
    definition: String,
    pointer: Box<str>,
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
    tagged: bool,
    located: Map<*const Value, usize>,
    references: Vec<Reference<'a>>,
    open: Vec<usize>,
    deepest: usize,
    waiting: Vec<Waiting>,
    recursive: Vec<Recursive>,
    cyclic: &'c mut Vec<Cyclic>,
}

impl<'a> Parser<'a, '_> {
    fn place(&mut self, target: &'a Value, definition: &str, pointer: String) -> usize {
        *self.located.entry(target).or_insert_with(|| {
            self.references.push(Reference {
                target,
                definition: definition.to_string(),
                pointer: pointer.into_boxed_str(),
                state: State::Unchecked,
                stack_index: 0,
                cached: Cached::Empty,
            });
            self.references.len() - 1
        })
    }

    fn resolve(&mut self, name: &str) -> Option<usize> {
        let (target, pointer) = locate(self.root, name.strip_prefix('#')?)?;
        let id = self.place(target, "", pointer);
        let found = &mut self.references[id];
        if found.definition.is_empty() {
            found.definition = found.pointer.to_string();
        }
        Some(id)
    }

    fn alias(&self, mut schema: &Value) -> bool {
        loop {
            let Value::Object(object) = schema else {
                return false;
            };
            if let Some(Value::String(_)) = object.get("$ref") {
                return true;
            }
            match combinator(object) {
                Some((_, [only])) if !object.contains_key("properties") => {
                    if self.located.contains_key(&ptr::from_ref(only)) {
                        return true;
                    }
                    schema = only;
                }
                _ => return false,
            }
        }
    }

    fn expand(&mut self, id: usize, depth: usize) -> Result<Parsed, Refusal> {
        let target = self.references[id].target;
        if self.references[id].state == State::Expanding
            && !matches!(self.references[id].cached, Cached::Declared(_))
        {
            let cyclic = CyclicId(self.cyclic.len());
            self.cyclic.push(Cyclic {
                definition: String::new(),
                value: Parsed::new(Kind::Unknown),
            });
            let recursive = self.recursive.len();
            self.recursive.push(Recursive {
                cyclic,
                mention: Parsed::keyed(
                    Kind::Declared(cyclic),
                    Key {
                        digest: None,
                        unkeyed: vec![recursive],
                        recursive: true,
                    },
                ),
                open: true,
                awaits: recursive,
            });
            self.references[id].cached = Cached::Declared(recursive);
        }
        if let Cached::Declared(recursive) = self.references[id].cached {
            return Ok(self.recursive[recursive].mention.clone());
        }
        if self.references[id].state == State::Unchecked {
            self.connect(id, target);
        }
        if self.references[id].state == State::SelfDefined {
            return Ok(self.fresh(Kind::Unknown));
        }
        if let Cached::Inline { value, span } = &self.references[id].cached {
            let (value, peak) = (value.clone(), depth + span - 1);
            self.enter(peak)?;
            return Ok(value);
        }
        let state = self.references[id].state;
        let mark = self.waiting.len();
        if state == State::Target {
            self.references[id].state = State::Expanding;
        }
        let outer = self.deepest;
        self.deepest = depth;
        let parsed = self.read(target, depth);
        let peak = self.deepest;
        self.deepest = outer.max(peak);
        self.references[id].state = state;
        let mut value = parsed?;
        let definition = &self.references[id].definition;
        if state == State::Target && !definition.is_empty() {
            value.definition = definition.clone();
        }
        if let Cached::Declared(recursive) = self.references[id].cached {
            let definition = std::mem::take(&mut value.definition);
            self.cyclic[self.recursive[recursive].cyclic.0] = Cyclic { definition, value };
            self.deepest = outer;
            self.settle(recursive, mark);
            return Ok(self.recursive[recursive].mention.clone());
        }
        self.references[id].cached = Cached::Inline {
            value: value.clone(),
            span: peak - depth + 1,
        };
        Ok(value)
    }

    fn settle(&mut self, root: usize, mark: usize) {
        self.recursive[root].open = false;
        let inside = self.waiting.split_off(mark);
        if let Some(open) = self.awaited(root) {
            self.recursive[root].awaits = open;
            self.waiting.push(Waiting::Recursive { root, inside });
            return;
        }
        let (digest, members) = self.declaration_key(root);
        for (i, &member) in members.iter().enumerate() {
            let digest = if i == 0 {
                digest
            } else {
                self.declaration_key(member).0
            };
            *self.recursive[member].mention.node.key.borrow_mut() = Key {
                digest: Some(digest),
                unkeyed: Vec::new(),
                recursive: true,
            };
        }
        self.settle_inside(inside);
    }

    fn settle_inside(&mut self, inside: Vec<Waiting>) {
        for waiting in inside {
            match waiting {
                Waiting::Value(value) => {
                    let key = key_of(value.kind());
                    *value.node.key.borrow_mut() = key;
                    self.wait(value);
                }
                Waiting::Recursive { root, inside } => {
                    let mark = self.waiting.len();
                    let recursive = &mut self.recursive[root];
                    let open = recursive.mention.unkeyed();
                    if open {
                        recursive.open = true;
                        recursive.awaits = root;
                    }
                    self.settle_inside(inside);
                    if open {
                        self.settle(root, mark);
                    }
                }
            }
        }
    }

    fn awaited(&self, root: usize) -> Option<usize> {
        let mut reached = vec![root];
        let mut known = BTreeSet::from([root]);
        while let Some(member) = reached.pop() {
            let body = &self.cyclic[self.recursive[member].cyclic.0].value;
            for &next in &body.node.key.borrow().unkeyed {
                let mut awaits = self.recursive[next].awaits;
                while awaits != self.recursive[awaits].awaits {
                    awaits = self.recursive[awaits].awaits;
                }
                if self.recursive[awaits].open {
                    return Some(awaits);
                }
                if known.insert(next) {
                    reached.push(next);
                }
            }
        }
        None
    }

    fn wait(&mut self, value: Parsed) {
        if value.unkeyed() {
            self.waiting.push(Waiting::Value(value));
        }
    }

    fn declaration_key(&self, root: usize) -> ([u8; 32], Vec<usize>) {
        let mut members = vec![root];
        let mut numbers: Map<usize, usize> = Map::default();
        numbers.insert(root, 0);
        let mut encoding = vec![DECLARED];
        let mut i = 0;
        while let Some(&member) = members.get(i) {
            let declared = &self.cyclic[self.recursive[member].cyclic.0];
            append_string(&mut encoding, declared.definition.as_bytes());
            append_key(
                &mut encoding,
                &declared.value.node.key.borrow(),
                &mut |reference| {
                    *numbers.entry(reference).or_insert_with(|| {
                        members.push(reference);
                        members.len() - 1
                    })
                },
            );
            i += 1;
        }
        (sha256::sum(&encoding), members)
    }

    fn fresh(&mut self, kind: Kind) -> Parsed {
        let value = Parsed::new(kind);
        self.wait(value.clone());
        value
    }

    fn frame(&mut self, reference: usize, target: &'a Value) -> Frame<'a> {
        self.open.push(reference);
        let index = self.open.len();
        self.references[reference].stack_index = index;
        Frame {
            index,
            names: transparent_references(target),
            next: 0,
            low: usize::MAX,
            alias: self.alias(target),
        }
    }

    fn connect(&mut self, reference: usize, target: &'a Value) {
        let mut frames = vec![self.frame(reference, target)];
        while let Some(frame) = frames.last_mut() {
            if let Some(&name) = frame.names.get(frame.next) {
                frame.next += 1;
                if let Some(next) = self.resolve(name) {
                    let found = &self.references[next];
                    if found.stack_index != 0 {
                        frame.low = frame.low.min(found.stack_index);
                    } else if found.state == State::Unchecked {
                        let child = self.frame(next, found.target);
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
        match self.located.get(&ptr::from_ref(schema)) {
            Some(&place) => self.expand(place, depth),
            None => self.read(schema, depth),
        }
    }

    fn read(&mut self, schema: &Value, depth: usize) -> Result<Parsed, Refusal> {
        self.enter(depth)?;
        match schema {
            Value::Object(object) => self.object(object, depth),
            Value::Bool(false) => Ok(self.fresh(Kind::Never)),
            Value::Bool(true) => Ok(self.fresh(Kind::Unknown)),
            _ => refuse!("schema must be an object or boolean"),
        }
    }

    fn enter(&mut self, depth: usize) -> Result<(), Refusal> {
        self.deepest = self.deepest.max(depth);
        if depth > DEPTH_LIMIT {
            refuse!("schema nests deeper than {DEPTH_LIMIT} levels");
        }
        Ok(())
    }

    fn parse_all(&mut self, items: &[Value], depth: usize) -> Result<Vec<Parsed>, Refusal> {
        items
            .iter()
            .map(|item| self.parse(item, depth + 1))
            .collect()
    }

    // A reference to nothing in the schema is left out, so the value is as
    // loose as the keywords beside it say; `unresolved` names each one.
    fn object(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        if let Some(Value::String(reference)) = object.get("$ref")
            && let Some(place) = self.resolve(reference)
        {
            return self.expand(place, depth + 1);
        }
        let Some((union, items)) = combinator(object) else {
            return self.own(object, depth);
        };
        let types = self.parse_all(items, depth)?;
        if !object.contains_key("properties") {
            if let [only] = types.as_slice()
                && matches!(only.kind(), Kind::Declared(_))
            {
                return Ok(only.clone());
            }
            return Ok(self.fresh(if union {
                Kind::Union(types)
            } else {
                Kind::Intersection(types)
            }));
        }
        let unknown = |value: &Parsed| matches!(value.kind(), Kind::Unknown);
        let mut all = vec![self.own(object, depth)?];
        if !union {
            all.extend(types.into_iter().filter(|value| !unknown(value)));
        } else if !types.iter().any(unknown) {
            all.push(self.fresh(Kind::Union(types)));
        }
        if all.len() == 1 {
            return Ok(all.remove(0));
        }
        Ok(self.fresh(Kind::Intersection(all)))
    }

    fn own(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        if let Some(value) = object.get("const") {
            return Ok(self.fresh(Kind::Literal(Literal::of(value))));
        }
        if let Some(Value::Array(values)) = object.get("enum") {
            let literals = values
                .iter()
                .map(|value| Parsed::new(Kind::Literal(Literal::of(value))))
                .collect();
            return Ok(self.fresh(Kind::Union(literals)));
        }
        let names = match object.get("type") {
            Some(Value::Array(names)) => names,
            name => return self.named(object, type_name(object, name), depth),
        };
        let mut seen = BTreeSet::new();
        let mut types = Vec::new();
        for name in names {
            let name = type_name(object, Some(name));
            if seen.insert(name) {
                self.enter(depth + 1)?;
                types.push(self.named(object, name, depth + 1)?);
            }
        }
        Ok(self.fresh(Kind::Union(types)))
    }

    fn named(
        &mut self,
        object: &Object,
        name: Option<&str>,
        depth: usize,
    ) -> Result<Parsed, Refusal> {
        Ok(self.fresh(match name {
            Some("string") => Kind::String,
            Some("integer") => Kind::Integer,
            Some("number") => Kind::Number,
            Some("boolean") => Kind::Boolean,
            Some("null") => Kind::Null,
            Some("array") => return self.array(object, depth),
            Some("object") => return self.fields(object, depth),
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
                Some(Value::Number(text)) => count(text),
                _ => 0,
            };
            return Ok(self.fresh(Kind::Tuple { prefix, min, rest }));
        }
        let item = self.parse(object.get("items").unwrap_or(&TRUE), depth + 1)?;
        Ok(self.fresh(Kind::Array(item)))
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
                tags: if self.tagged {
                    tags(self.root, schema)
                } else {
                    Vec::new()
                },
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
        let rest = match rest {
            Rest::Implicit if titled => Rest::Closed,
            rest => rest,
        };
        let mut value = self.fresh(Kind::Object { fields, rest });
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
            Some(value) => Ok(Rest::Open(self.parse(value, depth + 1)?)),
        }
    }
}

fn type_name<'a>(object: &Object, name: Option<&'a Value>) -> Option<&'a str> {
    match name {
        Some(Value::String(name)) => Some(name),
        _ if object.contains_key("properties") => Some("object"),
        _ => None,
    }
}
