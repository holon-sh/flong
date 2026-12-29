use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::{ptr, slice};

use crate::json::{Object, Reader, Value, encode};
use crate::names::Map;
use crate::sha256;
use crate::tools::{Refusal, branches, referenced, refuse, tags};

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
    detail: Detail,
    types: u8,
    digest: OnceCell<[u8; 32]>,
    tags: Vec<String>,
}

/// How much a type says of a value.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Detail {
    Nothing,
    JsonType,
    Contents,
}

pub enum Kind {
    Unknown,
    Never,
    String,
    DateTime,
    Integer,
    Number,
    Boolean,
    Null,
    File(String),
    Literal(Literal),
    Array(Parsed),
    Tuple {
        prefix: Vec<Parsed>,
        min: i64,
        rest: Rest<Parsed>,
    },
    Object {
        fields: Vec<Field<Parsed>>,
        rest: Rest<Parsed>,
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

#[derive(PartialEq)]
pub enum Rest<T> {
    Implicit,
    Closed,
    Open(T),
}

#[derive(PartialEq)]
pub struct Field<T> {
    pub name: String,
    pub value: T,
    pub required: bool,
    pub tags: Vec<String>,
}

#[derive(Clone, Copy)]
pub struct CyclicId(pub usize);

pub struct ParsedShape {
    pub value: Parsed,
    pub named: BTreeMap<String, Parsed>,
}

pub type StructuralKey = (String, [u8; 32]);

impl Parsed {
    fn new(kind: Kind) -> Parsed {
        Parsed {
            definition: String::new(),
            node: Rc::new(Node {
                detail: kind.detail(),
                types: kind.types(),
                kind,
                digest: OnceCell::new(),
                tags: Vec::new(),
            }),
        }
    }

    pub fn kind(&self) -> &Kind {
        &self.node.kind
    }

    /// The JSON types of the values that a schema allows.
    fn allowed(&self) -> u8 {
        match self.node.types {
            types if types & json_type::OTHERS != 0 => json_type::ANY,
            types => types,
        }
    }

    /// A type that has some of the given JSON types, without its alternatives that have none.
    fn narrowed(&self, types: u8) -> Parsed {
        match self.kind() {
            _ if self.node.types & json_type::OTHERS != 0 && types & json_type::OBJECT == 0 => {
                Parsed::new(Kind::Unknown)
            }
            Kind::Number if types & json_type::NUMBER == json_type::INTEGER => {
                Parsed::new(Kind::Integer)
            }
            Kind::Union(items) if self.node.types & json_type::ANY & !types != 0 => {
                let shared = items.iter().filter(|item| item.node.types & types != 0);
                let narrowed = |item: &Parsed| match item.definition.as_str() {
                    "" => item.narrowed(types),
                    _ => item.clone(),
                };
                let mut items: Vec<Parsed> = shared.map(narrowed).collect();
                match items.as_slice() {
                    [_] => items.remove(0),
                    _ => Parsed::new(Kind::Union(items)),
                }
            }
            _ => self.clone(),
        }
    }

    pub fn key(&self) -> StructuralKey {
        let digest = self
            .node
            .digest
            .get()
            .copied()
            .unwrap_or_else(|| hash_partial(self, &mut Map::default()).0.unwrap());
        (self.definition.clone(), digest)
    }

    /// The facts to write where the type is declared.
    pub fn tags(&self) -> &[String] {
        &self.node.tags
    }

    /// Whether a type is another one, or names it as an alternative, a part or an item.
    fn names(&self, other: &Parsed) -> bool {
        let object = matches!(self.kind(), Kind::Object { .. });
        Rc::ptr_eq(&self.node, &other.node) && self.definition == other.definition
            || !object
                && self.definition.is_empty()
                && self.kind().children().any(|item| item.names(other))
    }
}

const DECLARED: u8 = 13;

type PartialKey = (Option<[u8; 32]>, Vec<usize>);

fn append_bytes(encoding: &mut Vec<u8>, text: &[u8]) {
    encoding.extend_from_slice(&(text.len() as u64).to_le_bytes());
    encoding.extend_from_slice(text);
}

fn append_partial(
    encoding: &mut Vec<u8>,
    digest: Option<&[u8; 32]>,
    unkeyed: &[usize],
    numbers: &mut Map<usize, usize>,
    list: &mut Vec<usize>,
) {
    append_bytes(encoding, digest.map_or(&[], |digest| digest.as_slice()));
    encoding.extend_from_slice(&(unkeyed.len() as u64).to_le_bytes());
    for &reference in unkeyed {
        let number = *numbers.entry(reference).or_insert_with(|| {
            list.push(reference);
            list.len() - 1
        });
        encoding.extend_from_slice(&(number as u64).to_le_bytes());
    }
}

fn hash_partial(value: &Parsed, cache: &mut Map<*const Node, PartialKey>) -> PartialKey {
    if let Some(&digest) = value.node.digest.get() {
        return (Some(digest), Vec::new());
    }
    if let Kind::Declared(CyclicId(id)) = *value.kind() {
        return (None, vec![id]);
    }
    let pointer = Rc::as_ptr(&value.node);
    if let Some(cached) = cache.get(&pointer) {
        return cached.clone();
    }
    let kind = value.kind();
    let mut encoding = vec![kind.code()];
    let mut unkeyed = Vec::new();
    let mut numbers = Map::default();
    let mut member = |encoding: &mut Vec<u8>, child: &Parsed| {
        append_bytes(encoding, child.definition.as_bytes());
        let (digest, child_unkeyed) = hash_partial(child, cache);
        append_partial(
            encoding,
            digest.as_ref(),
            &child_unkeyed,
            &mut numbers,
            &mut unkeyed,
        );
    };
    match kind {
        Kind::Literal(literal) => append_bytes(&mut encoding, literal.json.as_bytes()),
        Kind::Tuple { min, .. } => encoding.extend_from_slice(&(*min as u64).to_le_bytes()),
        _ => {}
    }
    let (items, fields, rest) = kind.members();
    encoding.extend_from_slice(&(items.len() as u64).to_le_bytes());
    for item in items {
        member(&mut encoding, item);
    }
    encoding.extend_from_slice(&(fields.len() as u64).to_le_bytes());
    for field in fields {
        append_bytes(&mut encoding, field.name.as_bytes());
        encoding.push(u8::from(field.required));
        encoding.extend_from_slice(&(field.tags.len() as u64).to_le_bytes());
        for tag in &field.tags {
            append_bytes(&mut encoding, tag.as_bytes());
        }
        member(&mut encoding, &field.value);
    }
    encoding.push(match rest {
        None | Some(Rest::Implicit) => 0,
        Some(Rest::Closed) => 1,
        Some(Rest::Open(_)) => 2,
    });
    if let Some(Rest::Open(value)) = rest {
        member(&mut encoding, value);
    }
    for tag in value.tags() {
        append_bytes(&mut encoding, tag.as_bytes());
    }
    let digest = sha256::sum(&encoding);
    if unkeyed.is_empty() {
        let _ = value.node.digest.set(digest);
        return (Some(digest), Vec::new());
    }
    let key = (Some(digest), unkeyed);
    cache.insert(pointer, key.clone());
    key
}

fn collect_deps(
    value: &Parsed,
    base: usize,
    seen: &mut Map<*const Node, ()>,
    deps: &mut Vec<usize>,
) {
    if let Kind::Declared(CyclicId(id)) = *value.kind() {
        if id >= base {
            deps.push(id - base);
        }
    } else if seen.insert(Rc::as_ptr(&value.node), ()).is_none() {
        for child in value.kind().children() {
            collect_deps(child, base, seen, deps);
        }
    }
}

fn sccs(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut state = vec![0; edges.len()];
    let (mut open, mut out) = (Vec::new(), Vec::new());
    for start in 0..edges.len() {
        if state[start] != 0 {
            continue;
        }
        open.push(start);
        state[start] = open.len();
        let mut frames = vec![(start, 0, open.len(), usize::MAX)];
        while let Some((v, next, index, low)) = frames.last_mut() {
            let (v, index) = (*v, *index);
            if let Some(&w) = edges[v].get(*next) {
                *next += 1;
                if state[w] == 0 {
                    open.push(w);
                    let wi = open.len();
                    state[w] = wi;
                    frames.push((w, 0, wi, usize::MAX));
                } else if state[w] != usize::MAX {
                    *low = (*low).min(state[w]);
                }
            } else {
                let low = *low;
                frames.pop();
                if low >= index {
                    let scc: Vec<usize> = open.drain(index - 1..).collect();
                    for &member in &scc {
                        state[member] = usize::MAX;
                    }
                    out.push(scc);
                }
                if let Some(parent) = frames.last_mut() {
                    parent.3 = parent.3.min(low);
                }
            }
        }
    }
    out
}

fn settle_cyclic(cyclic: &[Parsed], base: usize, mentions: &[Parsed]) {
    let edges: Vec<Vec<usize>> = (base..cyclic.len())
        .map(|id| {
            let (mut seen, mut deps) = (Map::default(), Vec::new());
            collect_deps(&cyclic[id], base, &mut seen, &mut deps);
            deps
        })
        .collect();
    for scc in sccs(&edges) {
        let mut cache = Map::default();
        let body_keys: Map<usize, PartialKey> = scc
            .iter()
            .map(|&m| (base + m, hash_partial(&cyclic[base + m], &mut cache)))
            .collect();
        for &m in &scc {
            let root = base + m;
            let mut members = vec![root];
            let mut numbers = Map::from_iter([(root, 0usize)]);
            let mut encoding = vec![DECLARED];
            let mut i = 0;
            while let Some(&id) = members.get(i) {
                append_bytes(&mut encoding, cyclic[id].definition.as_bytes());
                let (digest, unkeyed) = &body_keys[&id];
                append_partial(
                    &mut encoding,
                    digest.as_ref(),
                    unkeyed,
                    &mut numbers,
                    &mut members,
                );
                i += 1;
            }
            let _ = mentions[m].node.digest.set(sha256::sum(&encoding));
        }
    }
}

/// The [types of JSON values](https://json-schema.org/draft/2020-12/json-schema-core#section-4.2.1), a bit for each. Every integer is a number.
mod json_type {
    pub const INTEGER: u8 = 1;
    pub const NUMBER: u8 = 2 | INTEGER;
    pub const STRING: u8 = 4;
    pub const BOOLEAN: u8 = 8;
    pub const NULL: u8 = 16;
    pub const ARRAY: u8 = 32;
    pub const OBJECT: u8 = 64;
    pub const ANY: u8 = 127;
    /// And every type without a bit: `properties` [constrains objects alone](https://json-schema.org/draft/2020-12/json-schema-core#section-7.6.1), though a schema that has it is written as an object type.
    pub const OTHERS: u8 = 128;
}

impl Kind {
    fn types(&self) -> u8 {
        match self {
            Kind::Unknown => json_type::ANY | json_type::OTHERS,
            Kind::Declared(_) => json_type::ANY,
            Kind::Never => 0,
            Kind::String | Kind::DateTime => json_type::STRING,
            Kind::Integer => json_type::INTEGER,
            Kind::Number => json_type::NUMBER,
            Kind::Boolean => json_type::BOOLEAN,
            Kind::Null => json_type::NULL,
            Kind::Literal(literal) => match literal.kind {
                LiteralKind::Null => json_type::NULL,
                LiteralKind::Bool(_) => json_type::BOOLEAN,
                LiteralKind::Number => json_type::NUMBER,
                LiteralKind::String => json_type::STRING,
                LiteralKind::Composite => json_type::ARRAY | json_type::OBJECT,
            },
            Kind::Array(_) | Kind::Tuple { .. } => json_type::ARRAY,
            Kind::Object { .. } | Kind::File(_) => json_type::OBJECT,
            Kind::Union(items) => items.iter().fold(0, |types, item| types | item.node.types),
            Kind::Intersection(items) => items
                .iter()
                .fold(u8::MAX, |types, item| types & item.node.types),
        }
    }

    fn detail(&self) -> Detail {
        let untyped = |value: &Parsed| value.node.detail == Detail::Nothing;
        match self {
            Kind::Unknown => Detail::Nothing,
            Kind::String
            | Kind::DateTime
            | Kind::Integer
            | Kind::Number
            | Kind::Boolean
            | Kind::Null => Detail::JsonType,
            Kind::Array(item) if untyped(item) => Detail::JsonType,
            Kind::Object { fields, rest } if fields.is_empty() => match rest {
                Rest::Open(value) if !untyped(value) => Detail::Contents,
                _ => Detail::JsonType,
            },
            Kind::Union(types) if types.iter().any(untyped) => Detail::Nothing,
            Kind::Union(types) => {
                let details = types.iter().map(|value| value.node.detail);
                details.max().unwrap_or(Detail::Contents)
            }
            _ => Detail::Contents,
        }
    }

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
            Kind::File(_) => 14,
            Kind::DateTime => 15,
        }
    }

    fn members(&self) -> (&[Parsed], &[Field<Parsed>], Option<&Rest<Parsed>>) {
        match self {
            Kind::Array(item) => (std::slice::from_ref(item), &[], None),
            Kind::Tuple { prefix, rest, .. } => (prefix, &[], Some(rest)),
            Kind::Object { fields, rest } => (&[], fields, Some(rest)),
            Kind::Union(items) | Kind::Intersection(items) => (items, &[], None),
            Kind::Unknown
            | Kind::Never
            | Kind::String
            | Kind::DateTime
            | Kind::Integer
            | Kind::Number
            | Kind::Boolean
            | Kind::Null
            | Kind::File(_)
            | Kind::Literal(_)
            | Kind::Declared(_) => (&[], &[], None),
        }
    }

    pub fn children(&self) -> impl Iterator<Item = &Parsed> {
        let (items, fields, rest) = self.members();
        let rest = match rest {
            Some(Rest::Open(value)) => Some(value),
            _ => None,
        };
        items
            .iter()
            .chain(fields.iter().map(|field| &field.value))
            .chain(rest)
    }
}

pub fn parse_shape(
    root: &Value,
    embeds: bool,
    cyclic: &mut Vec<Parsed>,
    tagged: bool,
    file_module: Option<&str>,
) -> Result<ParsedShape, Refusal> {
    let rebased = embeds.then(|| rebased(root));
    let root = rebased.as_ref().unwrap_or(root);
    let base = cyclic.len();
    let mut parser = Parser {
        root,
        tagged,
        file_module,
        located: Map::default(),
        references: Vec::new(),
        deepest: 0,
        mentions: Vec::new(),
        cyclic,
    };
    let whole = parser.place(root, "");
    let mut definitions = Vec::new();
    if let Value::Object(object) = root {
        for section in ["definitions", "$defs"] {
            if let Some(Value::Object(defined)) = object.get(section) {
                for (name, definition) in defined {
                    definitions.push((name, parser.place(definition, name)));
                }
            }
        }
    }
    for name in references(root) {
        parser.resolve(name);
    }
    parser.assign_roles();
    let value = parser.expand(whole, 0)?;
    let mut named = BTreeMap::new();
    for (name, definition) in definitions {
        named.insert(name.clone(), parser.expand(definition, 0)?);
    }
    if !parser.mentions.is_empty() {
        settle_cyclic(parser.cyclic, base, &parser.mentions);
    }
    Ok(ParsedShape { value, named })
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

/// A copy of a schema in which every reference resolves from the root. One in a subschema with [an `$id`](https://json-schema.org/draft/2020-12/json-schema-core#section-8.2.1) resolves from there, but some servers list one there that only resolves from the root, so that one stays as it is.
pub fn rebased(root: &Value) -> Value {
    // In draft 7 an `$id` that is only a fragment names a place, as `$anchor` does now.
    let identified = |object: &Object| matches!(object.get("$id"), Some(Value::String(id)) if !id.starts_with('#'));
    let mut copy = Reader::new(encode(root).as_bytes()).value().unwrap();
    let mut place = String::new();
    let mut pending = vec![(&mut copy, 0, String::new(), 0)];
    while let Some((value, parent, token, mut base)) = pending.pop() {
        place.truncate(parent);
        place.push_str(&token);
        let parent = place.len();
        match value {
            Value::Object(object) => {
                if identified(object) {
                    base = parent;
                }
                if let Some(Value::String(reference)) = object.get_mut("$ref")
                    && let Some(fragment) = reference.strip_prefix('#')
                {
                    let own = &place[..base];
                    let resolves = |(schema, _)| locate(schema, fragment).is_some();
                    if locate(root, own).is_some_and(resolves) {
                        *reference = format!("#{own}{fragment}");
                    }
                }
                for (name, value) in object {
                    let name = name.replace('~', "~0").replace('/', "~1");
                    let token = format!("/{}", name.replace('%', "%25"));
                    pending.push((value, parent, token, base));
                }
            }
            Value::Array(items) => {
                for (i, item) in items.iter_mut().enumerate() {
                    pending.push((item, parent, format!("/{i}"), base));
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }
    copy
}

fn locate<'a>(root: &'a Value, fragment: &str) -> Option<(&'a Value, String)> {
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
                if token.contains(['~', '/']) {
                    token.replace('~', "~0").replace('/', "~1").into()
                } else {
                    token
                }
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

/// What a [reference](https://json-schema.org/draft/2020-12/json-schema-core#section-8.2.3.1)
/// points at in a schema, and the pointer to it.
pub fn follow<'a>(root: &'a Value, name: &str) -> Option<(&'a Value, String)> {
    locate(root, name.strip_prefix('#')?)
}

/// Each `$ref` in a value, in the order of its keys.
fn references(root: &Value) -> Vec<&str> {
    let (mut found, mut pending) = (Vec::new(), vec![root]);
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(object) => {
                if let Some(Value::String(name)) = object.get("$ref") {
                    found.push(name.as_str());
                }
                pending.extend(object.values().rev());
            }
            Value::Array(items) => pending.extend(items.iter().rev()),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }
    found
}

/// Each reference in a schema that points at nothing within it, once.
pub fn unresolved(root: &Value, embeds: bool) -> BTreeSet<String> {
    let rebased = embeds.then(|| rebased(root));
    let root = rebased.as_ref().unwrap_or(root);
    let missing = |name: &&str| follow(root, name).is_none();
    let missing = references(root).into_iter().filter(missing);
    missing.map(String::from).collect()
}

fn members<'v>(object: &'v Object, key: &str) -> &'v Object {
    match object.get(key) {
        Some(Value::Object(members)) => members,
        _ => &NO_PROPERTIES,
    }
}

/// The subschemas a schema applies [conditionally](https://json-schema.org/draft/2020-12/json-schema-core#section-10.2.2).
fn conditional(object: &Object) -> impl Iterator<Item = &Value> {
    let conditions = ["if", "then", "else"].map(|key| object.get(key));
    let dependent = members(object, "dependentSchemas").values();
    conditions.into_iter().flatten().chain(dependent)
}

fn required(object: &Object) -> impl Iterator<Item = &str> {
    let names = match object.get("required") {
        Some(Value::Array(names)) => names.as_slice(),
        _ => &[],
    };
    names.iter().filter_map(|name| match name {
        Value::String(name) => Some(name.as_str()),
        _ => None,
    })
}

fn unknown(name: &str, required: bool) -> Field<Parsed> {
    Field {
        name: name.into(),
        value: Parsed::new(Kind::Unknown),
        required,
        tags: Vec::new(),
    }
}

/// The properties that schemas name, in themselves or in what they apply in place.
fn property_names<'v>(root: &'v Value, mut pending: Vec<&'v Value>) -> BTreeSet<&'v str> {
    let (mut names, mut followed) = (BTreeSet::new(), BTreeSet::new());
    while let Some(schema) = pending.pop() {
        if let Value::Object(object) = schema {
            names.extend(members(object, "properties").keys().map(String::as_str));
            names.extend(required(object));
            pending.extend(referenced(root, object, &mut followed));
            pending.extend(branches(object).chain(conditional(object)));
        }
    }
    names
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
        }
        pending.extend(branches(object));
    }
    names
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Target,
    Alias,
    SelfDefined,
}

enum Cached {
    Empty,
    Expanding,
    Declared(CyclicId, Parsed),
    Inline { value: Parsed, span: usize },
}

struct Reference<'a> {
    target: &'a Value,
    definition: String,
    role: Role,
    cached: Cached,
}

struct Parser<'a, 'c> {
    root: &'a Value,
    tagged: bool,
    file_module: Option<&'a str>,
    located: Map<*const Value, usize>,
    references: Vec<Reference<'a>>,
    deepest: usize,
    mentions: Vec<Parsed>,
    cyclic: &'c mut Vec<Parsed>,
}

impl<'a> Parser<'a, '_> {
    fn place(&mut self, target: &'a Value, definition: &str) -> usize {
        *self.located.entry(target).or_insert_with(|| {
            self.references.push(Reference {
                target,
                definition: definition.to_string(),
                role: Role::Target,
                cached: Cached::Empty,
            });
            self.references.len() - 1
        })
    }

    /// The place a reference points at, unless it points at nothing.
    fn resolve(&mut self, name: &str) -> Option<usize> {
        let (target, pointer) = follow(self.root, name)?;
        let id = self.place(target, "");
        let found = &mut self.references[id];
        if found.definition.is_empty() {
            found.definition = pointer;
        }
        Some(id)
    }

    /// Whether a schema is only another name for what it refers to.
    fn alias(&self, mut schema: &Value) -> bool {
        const TYPING: [&str; 7] = [
            "additionalProperties",
            "const",
            "enum",
            "items",
            "patternProperties",
            "prefixItems",
            "properties",
        ];
        loop {
            let Value::Object(object) = schema else {
                return false;
            };
            if TYPING.iter().any(|key| object.contains_key(*key)) {
                return false;
            }
            let reference = matches!(object.get("$ref"), Some(Value::String(name)) if follow(self.root, name).is_some());
            let mut branches = branches(object);
            match (reference, branches.next(), branches.next()) {
                (true, None, _) => return true,
                (false, Some(only), None) => {
                    if self.located.contains_key(&ptr::from_ref(only)) {
                        return true;
                    }
                    schema = only;
                }
                _ => return false,
            }
        }
    }

    /// Finds the references that say nothing but another reference, or nothing but themselves.
    fn assign_roles(&mut self) {
        let edges: Vec<Vec<usize>> = (0..self.references.len())
            .map(|id| {
                let names = transparent_references(self.references[id].target);
                let places = names.into_iter().map(|name| self.resolve(name));
                places.flatten().collect()
            })
            .collect();
        for scc in sccs(&edges) {
            let cyclic = scc.len() > 1 || edges[scc[0]].contains(&scc[0]);
            for id in scc {
                self.references[id].role = if cyclic {
                    Role::SelfDefined
                } else if self.alias(self.references[id].target) {
                    Role::Alias
                } else {
                    Role::Target
                };
            }
        }
    }

    fn expand(&mut self, id: usize, depth: usize) -> Result<Parsed, Refusal> {
        let Reference { target, role, .. } = self.references[id];
        match &self.references[id].cached {
            Cached::Empty if role == Role::SelfDefined => return Ok(Parsed::new(Kind::Unknown)),
            Cached::Empty => {}
            Cached::Expanding => {
                let cyclic = CyclicId(self.cyclic.len());
                self.cyclic.push(Parsed::new(Kind::Unknown));
                let mention = Parsed::new(Kind::Declared(cyclic));
                self.mentions.push(mention.clone());
                self.references[id].cached = Cached::Declared(cyclic, mention.clone());
                return Ok(mention);
            }
            Cached::Declared(_, mention) => return Ok(mention.clone()),
            Cached::Inline { value, span } => {
                let (value, peak) = (value.clone(), depth + span - 1);
                self.enter(peak)?;
                return Ok(value);
            }
        }
        if role == Role::Target {
            self.references[id].cached = Cached::Expanding;
        }
        let outer = self.deepest;
        self.deepest = depth;
        let mut value = self.read(target, depth)?;
        let peak = self.deepest;
        self.deepest = outer.max(peak);
        if role == Role::Target && !self.references[id].definition.is_empty() {
            let tags = self.tags(target, &value);
            // A second name for a recursive type is a type of its own, and so is any second name with facts of its own.
            if matches!(value.kind(), Kind::Declared(_))
                || !tags.is_empty() && Rc::get_mut(&mut value.node).is_none()
            {
                value = Parsed::new(Kind::Intersection(vec![value]));
            }
            if let Some(node) = Rc::get_mut(&mut value.node) {
                node.tags = tags;
            }
            value.definition = self.references[id].definition.clone();
        }
        let cached = &mut self.references[id].cached;
        if let Cached::Declared(cyclic, mention) = cached {
            self.cyclic[cyclic.0] = value;
            self.deepest = outer;
            return Ok(mention.clone());
        }
        let span = peak - depth + 1;
        *cached = Cached::Inline {
            value: value.clone(),
            span,
        };
        Ok(value)
    }

    fn parse(&mut self, schema: &Value, depth: usize) -> Result<Parsed, Refusal> {
        match self.located.get(&ptr::from_ref(schema)) {
            Some(&place) => self.expand(place, depth),
            None => self.read(schema, depth),
        }
    }

    /// The facts to write beside a schema's type: all but those of the declared types it names.
    fn tags(&self, schema: &Value, value: &Parsed) -> Vec<String> {
        if !self.tagged {
            return Vec::new();
        }
        tags(self.root, schema, &|target| {
            let place = &self.references[self.located[&ptr::from_ref(target)]];
            match &place.cached {
                Cached::Declared(.., found) | Cached::Inline { value: found, .. } => {
                    place.role == Role::Target && value.names(found)
                }
                _ => false,
            }
        })
    }

    fn read(&mut self, schema: &Value, depth: usize) -> Result<Parsed, Refusal> {
        self.enter(depth)?;
        match schema {
            Value::Object(object) => self.object(object, depth),
            Value::Bool(false) => Ok(Parsed::new(Kind::Never)),
            Value::Bool(true) => Ok(Parsed::new(Kind::Unknown)),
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

    /// A schema's type is all of what its keywords say: its own, [its reference](https://json-schema.org/draft/2020-12/json-schema-core#section-8.2.3.1) and [the subschemas it applies in place](https://json-schema.org/draft/2020-12/json-schema-core#section-10.2).
    fn object(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        if self.file(object).is_some() {
            return self.own(object, depth);
        }
        let (mut parts, mut conditions) = (Vec::new(), Vec::new());
        let mut inherits = false;
        for (key, value) in object {
            match (key.as_str(), value) {
                ("$ref", Value::String(reference)) => {
                    if let Some(place) = self.resolve(reference) {
                        let target = slice::from_ref(self.references[place].target);
                        parts.push((target, self.expand(place, depth + 1)?));
                    }
                }
                ("allOf", Value::Array(items)) => {
                    inherits = true;
                    for item in items {
                        parts.push((slice::from_ref(item), self.parse(item, depth + 1)?));
                    }
                }
                ("anyOf" | "oneOf", Value::Array(items)) => {
                    let types = self.parse_all(items, depth)?;
                    let value = match types.as_slice() {
                        [only] => only.clone(),
                        _ => Parsed::new(Kind::Union(types)),
                    };
                    parts.push((items, value));
                }
                ("if" | "then" | "else", schema) => conditions.push(schema),
                ("dependentSchemas", Value::Object(schemas)) => conditions.extend(schemas.values()),
                _ => {}
            }
        }
        let own = self.own(object, depth)?;
        if parts.is_empty() && conditions.is_empty() {
            return Ok(match own.node.detail {
                Detail::Nothing if inherits => Parsed::new(Kind::Intersection(Vec::new())),
                _ => own,
            });
        }
        if object.contains_key("type") {
            for (_, value) in &mut parts {
                if own.node.types & value.allowed() == 0 {
                    return Ok(Parsed::new(Kind::Never));
                }
                *value = value.narrowed(own.node.types);
            }
        }
        let most = |parts: &[(_, Parsed)]| parts.iter().map(|(_, value)| value.node.detail).max();
        let others = besides_objects(parts.iter().map(|(_, value)| value).chain([&own]));
        if let Some((others, false)) = others {
            return Ok(others);
        }
        let detail = Some(own.node.detail);
        if detail == Some(Detail::Contents) || detail > most(&parts) {
            parts.insert(0, (&[][..], own));
        }
        if others.is_some() {
            for (_, value) in &mut parts {
                *value = value.narrowed(json_type::OBJECT);
            }
        }
        let most = most(&parts);
        let further = self.further(object, &parts, conditions);
        let mut all: Vec<Parsed> = parts.into_iter().map(|(_, value)| value).collect();
        // An object type without properties opens the types beside it. Python cannot type a bare JSON type and a fuller one together, so only allOf keeps both.
        all.retain(|value| {
            Some(value.node.detail) == most
                || matches!(value.kind(), Kind::Object { .. })
                || inherits && value.node.detail > Detail::Nothing
        });
        all.extend(further);
        // Python types the fields of an open object only where allOf merges it.
        let value = match all.as_slice() {
            [only] if !inherits || only.definition.is_empty() => all.remove(0),
            _ => Parsed::new(Kind::Intersection(all)),
        };
        Ok(match others {
            Some((others, _)) => Parsed::new(Kind::Union(vec![value, others])),
            None => value,
        })
    }

    /// The properties that a schema names but no type in `parts` has. An object with properties is closed to every other.
    fn further(
        &self,
        object: &Object,
        parts: &[(&[Value], Parsed)],
        conditions: Vec<&Value>,
    ) -> Option<Parsed> {
        let closed = |(_, value): &(_, Parsed)| match value.kind() {
            Kind::Object { rest, .. } => matches!(rest, Rest::Closed),
            Kind::Intersection(_) | Kind::Declared(_) => true,
            _ => false,
        };
        if !parts.iter().any(closed) {
            return None;
        }
        let own = members(object, "properties");
        let (mut typed, mut untyped) = (Vec::new(), conditions);
        for (schemas, value) in parts {
            match value.node.detail {
                Detail::Nothing => untyped.extend(*schemas),
                _ => typed.extend(*schemas),
            }
        }
        let mut names = property_names(self.root, untyped);
        if own.is_empty() {
            names.extend(required(object));
        }
        if names.is_empty() {
            return None;
        }
        let known = property_names(self.root, typed);
        let fields: Vec<Field<Parsed>> = names
            .into_iter()
            .filter(|name| !own.contains_key(*name) && !known.contains(name))
            .map(|name| unknown(name, false))
            .collect();
        let rest = Rest::Closed;
        (!fields.is_empty()).then(|| Parsed::new(Kind::Object { fields, rest }))
    }

    fn own(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        if let Some(value) = object.get("const") {
            return Ok(Parsed::new(Kind::Literal(Literal::of(value))));
        }
        if let Some(Value::Array(values)) = object.get("enum") {
            let literals = values
                .iter()
                .map(|value| Parsed::new(Kind::Literal(Literal::of(value))))
                .collect();
            return Ok(Parsed::new(Kind::Union(literals)));
        }
        let names = match object.get("type") {
            Some(Value::Array(names)) => names,
            name => {
                let mut value = self.named(object, type_name(object, name), depth)?;
                if name.is_none()
                    && let Some(node) = Rc::get_mut(&mut value.node)
                {
                    node.types |= json_type::OTHERS;
                }
                return Ok(value);
            }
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
        Ok(Parsed::new(Kind::Union(types)))
    }

    fn file(&self, object: &Object) -> Option<&'a str> {
        self.file_module
            .filter(|_| object.contains_key("x-mcp-file"))
    }

    fn named(
        &mut self,
        object: &Object,
        name: Option<&str>,
        depth: usize,
    ) -> Result<Parsed, Refusal> {
        Ok(Parsed::new(match name {
            None | Some("object") if let Some(module) = self.file(object) => {
                Kind::File(module.into())
            }
            Some("string") if matches!(object.get("format"), Some(Value::String(f)) if f == "date-time") => {
                Kind::DateTime
            }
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
            let min: f64 = match object.get("minItems") {
                Some(Value::Number(text)) => text.parse().unwrap_or(0.0),
                _ => 0.0,
            };
            let min = if min.fract() > 0.0 {
                0
            } else {
                min.max(0.0) as i64
            };
            return Ok(Parsed::new(Kind::Tuple { prefix, min, rest }));
        }
        let item = self.parse(object.get("items").unwrap_or(&TRUE), depth + 1)?;
        Ok(Parsed::new(Kind::Array(item)))
    }

    fn fields(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        let properties = members(object, "properties");
        let mut fields = Vec::with_capacity(properties.len());
        for (name, schema) in properties {
            let value = self.parse(schema, depth + 1)?;
            fields.push(Field {
                name: name.clone(),
                tags: self.tags(schema, &value),
                value,
                required: false,
            });
        }
        let titled = !fields.is_empty();
        if titled {
            for name in required(object) {
                match fields.binary_search_by(|field| field.name.as_str().cmp(name)) {
                    Ok(i) => fields[i].required = true,
                    Err(i) => fields.insert(i, unknown(name, true)),
                }
            }
        }
        let additional = object.get("additionalProperties");
        let patterns = members(object, "patternProperties");
        let allows = |schema: &&Value| !matches!(schema, Value::Bool(false));
        let rest = if !patterns.values().any(|schema| allows(&schema)) {
            self.rest(additional, depth)?
        } else if additional.is_none() {
            Rest::Open(Parsed::new(Kind::Unknown))
        } else {
            // No target can type the keys that match a pattern apart from the others.
            let schemas = patterns.values().chain(additional).filter(allows);
            let types = schemas.map(|schema| self.parse(schema, depth + 1));
            Rest::Open(Parsed::new(Kind::Union(types.collect::<Result<_, _>>()?)))
        };
        let rest = match rest {
            Rest::Implicit if titled => Rest::Closed,
            rest => rest,
        };
        let mut value = Parsed::new(Kind::Object { fields, rest });
        if let Some(Value::String(title)) = object.get("title")
            && titled
        {
            value.definition = title.clone();
        }
        Ok(value)
    }

    fn rest(&mut self, value: Option<&Value>, depth: usize) -> Result<Rest<Parsed>, Refusal> {
        match value {
            None => Ok(Rest::Implicit),
            Some(Value::Bool(false)) => Ok(Rest::Closed),
            Some(value) => Ok(Rest::Open(self.parse(value, depth + 1)?)),
        }
    }
}

/// What a schema of all these `parts` allows besides objects, where only `properties` makes one of them an object type, and whether it allows objects too.
fn besides_objects<'p>(parts: impl Iterator<Item = &'p Parsed> + Clone) -> Option<(Parsed, bool)> {
    let allowed = parts.clone().map(Parsed::allowed);
    let types = allowed.fold(json_type::ANY, |all, types| all & types);
    let others = types & !json_type::OBJECT;
    let implied = |part: &Parsed| {
        part.node.types & json_type::OTHERS != 0 && part.node.detail > Detail::Nothing
    };
    if types == json_type::ANY || others == 0 || !parts.clone().any(implied) {
        return None;
    }
    let narrowed = parts.map(|part| part.narrowed(others));
    let (mut full, bare): (Vec<Parsed>, Vec<Parsed>) =
        narrowed.partition(|part| part.node.detail == Detail::Contents);
    let others = match full.as_slice() {
        [] => bare.into_iter().max_by_key(|part| part.node.detail)?,
        [_] => full.remove(0),
        _ => Parsed::new(Kind::Intersection(full)),
    };
    Some((others, types & json_type::OBJECT != 0))
}

fn type_name<'a>(object: &Object, name: Option<&'a Value>) -> Option<&'a str> {
    match name {
        Some(Value::String(name)) => Some(name),
        _ if object.contains_key("properties") => Some("object"),
        _ => None,
    }
}
