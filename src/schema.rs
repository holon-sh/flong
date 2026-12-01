use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ptr;
use std::rc::Rc;

use crate::contract::{Refusal, refuse};
use crate::json::{Object, Value, encode};
use crate::names::{Map, sort};
use crate::sha256;

const DEPTH_LIMIT: usize = 128;
const DECLARED: u8 = 13;

static TRUE: Value = Value::Bool(true);
static NO_PROPERTIES: Object = Object::new();

#[derive(PartialEq)]
pub enum Kind<T> {
    Basic(Basic),
    Literal(String),
    Array(Box<T>),

    Tuple {
        prefix: Vec<T>,
        min: Box<i64>,
        rest: Rest<T>,
    },
    Object {
        fields: Vec<Field<T>>,
        rest: Rest<T>,
    },
    Union(Vec<T>),
    Intersection(Vec<T>),
    Declared(usize),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Basic {
    Unknown,
    Never,
    String,
    Integer,
    Number,
    Boolean,
    Null,
    File = 14,
}

#[derive(PartialEq)]
pub enum Rest<T> {
    Implicit,
    Closed,
    Open(Box<T>),
}

#[derive(PartialEq)]
pub struct Field<T> {
    pub name: String,
    pub value: T,
    pub required: bool,
}

impl<T> Kind<T> {
    pub fn members(&self) -> (&[T], &[Field<T>], Option<&Rest<T>>) {
        match self {
            Kind::Basic(_) | Kind::Literal(_) | Kind::Declared(_) => (&[], &[], None),
            Kind::Array(item) => (std::slice::from_ref(&**item), &[], None),
            Kind::Tuple { prefix, rest, .. } => (prefix, &[], Some(rest)),
            Kind::Object { fields, rest } => (&[], fields, Some(rest)),
            Kind::Union(items) | Kind::Intersection(items) => (items, &[], None),
        }
    }

    pub fn map<U>(&self, mut each: impl FnMut(&T) -> U) -> Kind<U> {
        match self {
            Kind::Basic(basic) => Kind::Basic(*basic),
            Kind::Literal(literal) => Kind::Literal(literal.clone()),
            Kind::Declared(id) => Kind::Declared(*id),
            Kind::Array(item) => Kind::Array(Box::new(each(item))),
            Kind::Tuple { prefix, min, rest } => {
                let prefix = prefix.iter().map(&mut each).collect();
                Kind::Tuple {
                    prefix,
                    min: min.clone(),
                    rest: rest.map(each),
                }
            }
            Kind::Object { fields, rest } => {
                let mut mapped = Vec::with_capacity(fields.len());
                for Field {
                    name,
                    value,
                    required,
                } in fields
                {
                    let (value, name) = (each(value), name.clone());
                    mapped.push(Field {
                        name,
                        value,
                        required: *required,
                    });
                }
                Kind::Object {
                    fields: mapped,
                    rest: rest.map(each),
                }
            }
            Kind::Union(items) => Kind::Union(items.iter().map(each).collect()),
            Kind::Intersection(items) => Kind::Intersection(items.iter().map(each).collect()),
        }
    }
}

impl<T> Rest<T> {
    fn map<U>(&self, each: impl FnOnce(&T) -> U) -> Rest<U> {
        match self {
            Rest::Implicit => Rest::Implicit,
            Rest::Closed => Rest::Closed,
            Rest::Open(value) => Rest::Open(Box::new(each(value))),
        }
    }
}

#[derive(Clone)]
pub struct Parsed {
    pub definition: String,
    node: Rc<(Kind<Parsed>, RefCell<Key>)>,
}

struct Key {
    digest: Option<[u8; 32]>,
    unkeyed: Vec<usize>,
    recursive: bool,
}

impl Parsed {
    fn new(kind: Kind<Parsed>) -> Parsed {
        let key = key_of(&kind);
        Parsed::keyed(kind, key)
    }

    fn keyed(kind: Kind<Parsed>, key: Key) -> Parsed {
        let node = Rc::new((kind, RefCell::new(key)));
        Parsed {
            definition: String::new(),
            node,
        }
    }

    fn literal(value: &Value) -> Parsed {
        Parsed::new(Kind::Literal(encode(value)))
    }

    pub fn kind(&self) -> &Kind<Parsed> {
        &self.node.0
    }

    pub fn key(&self) -> Vec<u8> {
        let digest = self.node.1.borrow().digest;
        [self.definition.as_bytes(), digest.as_slice().as_flattened()].concat()
    }

    pub fn recursive(&self) -> bool {
        self.node.1.borrow().recursive
    }
}

struct Encoding {
    bytes: Vec<u8>,
    recursive: bool,
}

impl Encoding {
    fn number(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.bytes.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.bytes.push(value as u8);
    }

    fn text(&mut self, text: &[u8]) {
        self.number(text.len() as u64);
        self.bytes.extend_from_slice(text);
    }

    fn member(&mut self, name: &str, value: &Parsed, number: &mut impl FnMut(usize) -> usize) {
        let key = value.node.1.borrow();
        self.recursive |= key.recursive;
        self.text(name.as_bytes());
        self.text(key.digest.as_slice().as_flattened());
        self.number(key.unkeyed.len() as u64);
        for &reference in &key.unkeyed {
            self.number(number(reference) as u64);
        }
    }

    fn key(self, unkeyed: Vec<usize>) -> Key {
        let digest = Some(sha256::sum(self.bytes));
        Key {
            digest,
            unkeyed,
            recursive: self.recursive,
        }
    }
}

fn key_of(kind: &Kind<Parsed>) -> Key {
    let mut encoding = Encoding {
        bytes: Vec::with_capacity(128),
        recursive: false,
    };
    encoding.bytes.push(match kind {
        Kind::Basic(basic) => *basic as u8,
        Kind::Literal(_) => 7,
        Kind::Array(_) => 8,
        Kind::Tuple { .. } => 9,
        Kind::Object { .. } => 10,
        Kind::Union(_) => 11,
        Kind::Intersection(_) => 12,
        Kind::Declared(_) => DECLARED,
    });
    match kind {
        Kind::Literal(json) => encoding.text(json.as_bytes()),
        Kind::Tuple { min, .. } => encoding.number(**min as u64),
        _ => {}
    }
    let mut unkeyed = Vec::new();
    let mut number = |reference| {
        let known = unkeyed.iter().position(|&known| known == reference);
        known.unwrap_or_else(|| {
            unkeyed.push(reference);
            unkeyed.len() - 1
        })
    };
    let (items, fields, rest) = kind.members();
    encoding.number(items.len() as u64);
    for item in items {
        encoding.member(&item.definition, item, &mut number);
    }
    encoding.number(fields.len() as u64);
    for Field {
        name,
        value,
        required,
    } in fields
    {
        encoding.text(name.as_bytes());
        encoding
            .bytes
            .extend_from_slice(if *required { b"true" } else { b"false" });
        encoding.member(&value.definition, value, &mut number);
    }
    match rest {
        None | Some(Rest::Implicit) => encoding.bytes.push(0),
        Some(Rest::Closed) => encoding.bytes.push(1),
        Some(Rest::Open(value)) => {
            encoding.bytes.push(2);
            encoding.member(&value.definition, value, &mut number);
        }
    }
    encoding.key(unkeyed)
}

pub struct Cyclic {
    pub definition: String,
    pub value: Parsed,
    mention: Parsed,
    low: usize,
}

pub struct Shape<T, D> {
    pub value: T,
    pub named: Vec<(String, T)>,
    pub declared: Vec<D>,
}

pub fn parse_shape(
    schema: Option<&Value>,
    files: bool,
    cyclic: &mut Vec<Cyclic>,
) -> Result<Shape<Parsed, Parsed>, Refusal> {
    let root = schema.unwrap_or(&TRUE);

    let mut parser = Parser {
        root,
        files,
        located: Map::default(),
        places: Map::default(),
        references: Vec::new(),
        open: Vec::new(),
        deepest: 0,
        expansions: 0,
        waiting: Vec::new(),
        cyclic,
    };
    let whole = parser.place(root, "", "#".into());
    let mut definitions = Vec::new();
    for section in ["definitions", "$defs"] {
        if let Value::Object(object) = root
            && let Some(Value::Object(defined)) = object.get(section)
        {
            for (name, definition) in defined {
                let pointer = format!("#/{section}/{}", escape_pointer_token(name));
                definitions.push((name, parser.place(definition, name, pointer)));
            }
        }
    }
    let mut pending = vec![root];
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(object) => {
                if let Some(reference @ Value::String(name)) = object.get("$ref")
                    && let Ok(place) = parser.resolve(name)
                {
                    parser.places.insert(reference, place);
                }
                pending.extend(object.values());
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    for reference in 0..parser.references.len() {
        if let State::Unconnected = parser.references[reference].state {
            parser.connect(reference);
        }
    }
    let value = parser.expand(whole, 0)?;
    let mut named = BTreeMap::new();
    for (name, definition) in definitions {
        named.insert(name.clone(), parser.expand(definition, 0)?);
    }
    let references = &parser.references;
    let mut declared = Vec::from_iter(0..references.len());
    declared.retain(|&id| matches!(references[id].state, State::Declared(_)));
    sort(&mut declared, &|a, b| {
        references[a].pointer.cmp(&references[b].pointer)
    });
    let mention = |id: usize| match references[id].state {
        State::Declared(cyclic) => Some(parser.cyclic[cyclic].mention.clone()),
        _ => None,
    };
    let declared = declared.into_iter().filter_map(mention).collect();
    let named = named.into_iter().collect();
    Ok(Shape {
        value,
        named,
        declared,
    })
}

fn escape_pointer_token(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

fn decode_fragment(fragment: &str) -> Option<String> {
    let (mut bytes, mut decoded) = (fragment.as_bytes(), Vec::new());
    while let [byte, rest @ ..] = bytes {
        let hex = |at: usize| char::from(*rest.get(at)?).to_digit(16);
        let escape = hex(0).zip(hex(1)).filter(|_| *byte == b'%');
        decoded.push(escape.map_or(*byte, |(high, low)| (high << 4 | low) as u8));
        bytes = if escape.is_some() { &rest[2..] } else { rest };
    }
    String::from_utf8(decoded).ok()
}

fn locate<'a>(root: &'a Value, fragment: &str) -> Option<(&'a Value, String)> {
    let path = decode_fragment(fragment)?;
    let (mut target, mut pointer) = (root, String::from("#"));
    if path.is_empty() {
        return Some((target, pointer));
    }
    for token in path.strip_prefix('/')?.split('/') {
        let token = token.replace("~1", "/").replace("~0", "~");
        let (found, step) = match target {
            Value::Object(object) => (object.get(&token)?, escape_pointer_token(&token)),
            Value::Array(items) => {
                if token.starts_with('+') || (token.starts_with('0') && token.len() != 1) {
                    return None;
                }
                let index = usize::try_from(token.parse::<i64>().ok()?).ok()?;
                (items.get(index)?, index.to_string())
            }
            _ => return None,
        };
        target = found;
        pointer = pointer + "/" + &step;
    }
    Some((target, pointer))
}

type Combined = fn(Vec<Parsed>) -> Kind<Parsed>;

fn combinator(object: &Object) -> Option<(Combined, &[Value])> {
    let combinators: [(&str, Combined); 3] = [
        ("anyOf", Kind::Union),
        ("oneOf", Kind::Union),
        ("allOf", Kind::Intersection),
    ];
    combinators
        .into_iter()
        .find_map(|(key, combined)| match object.get(key) {
            Some(Value::Array(items)) => Some((combined, items.as_slice())),
            _ => None,
        })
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
    let whole = format!("{:0<kept$}", &digits[..kept.min(digits.len())]);
    whole.parse().unwrap_or(i64::MAX)
}

#[derive(Clone)]
enum State {
    Unconnected,
    Open(usize),
    SelfDefined,
    Alias,
    Target,
    Expanding(usize),
    Declared(usize),
    Inline(Parsed, usize),
}

struct Reference<'a> {
    target: &'a Value,
    definition: String,
    pointer: String,
    state: State,
}

struct Parser<'a, 'c> {
    root: &'a Value,
    files: bool,
    located: Map<*const Value, usize>,
    places: Map<*const Value, usize>,
    references: Vec<Reference<'a>>,
    open: Vec<usize>,
    deepest: usize,
    expansions: usize,
    waiting: Vec<Parsed>,
    cyclic: &'c mut Vec<Cyclic>,
}

impl<'a> Parser<'a, '_> {
    fn place(&mut self, target: &'a Value, definition: &str, pointer: String) -> usize {
        *self.located.entry(target).or_insert_with(|| {
            let (definition, state) = (definition.to_string(), State::Unconnected);
            self.references.push(Reference {
                target,
                definition,
                pointer,
                state,
            });
            self.references.len() - 1
        })
    }

    fn resolve(&mut self, name: &str) -> Result<usize, Refusal> {
        let Some(fragment) = name.strip_prefix('#') else {
            refuse!("external schema reference is unsupported: {name}");
        };
        let Some((target, pointer)) = locate(self.root, fragment) else {
            refuse!("unresolved schema reference: {name}");
        };
        let id = self.place(target, "", pointer);
        let found = &mut self.references[id];
        if found.definition.is_empty() {
            found.definition.clone_from(&found.pointer);
        }
        Ok(id)
    }

    fn alias(&self, mut schema: &Value) -> bool {
        while let Value::Object(object) = schema {
            match (object.get("$ref"), combinator(object)) {
                (Some(Value::String(_)), _) => return true,
                (_, Some((_, [only]))) if self.located.contains_key(&ptr::from_ref(only)) => {
                    return true;
                }
                (_, Some((_, [only]))) => schema = only,
                _ => return false,
            }
        }
        false
    }

    fn transparent(&self, schema: &'a Value) -> Vec<usize> {
        let (mut pending, mut found) = (vec![schema], Vec::new());
        while let Some(schema) = pending.pop() {
            let Value::Object(object) = schema else {
                continue;
            };
            if let Some(reference @ Value::String(_)) = object.get("$ref") {
                found.extend(self.places.get(&ptr::from_ref(reference)));
            } else if let Some((_, items)) = combinator(object) {
                pending.extend(items);
            }
        }
        found
    }

    fn frame(&mut self, id: usize) -> (usize, usize, usize, Vec<usize>) {
        self.open.push(id);
        self.references[id].state = State::Open(self.open.len());
        (
            id,
            self.open.len(),
            usize::MAX,
            self.transparent(self.references[id].target),
        )
    }

    fn connect(&mut self, first: usize) {
        let mut frames = vec![self.frame(first)];
        while let Some((id, index, low, references)) = frames.last_mut() {
            if let Some(next) = references.pop() {
                match self.references[next].state {
                    State::Unconnected => frames.push(self.frame(next)),
                    State::Open(index) => *low = index.min(*low),
                    _ => {}
                }
                continue;
            }
            let (id, index, low) = (*id, *index, *low);
            frames.pop();
            if low >= index {
                let state = if low == index {
                    State::SelfDefined
                } else if self.alias(self.references[id].target) {
                    State::Alias
                } else {
                    State::Target
                };
                for member in self.open.split_off(index - 1) {
                    self.references[member].state = state.clone();
                }
            }
            if let Some((_, _, parent, _)) = frames.last_mut() {
                *parent = low.min(*parent);
            }
        }
    }

    fn expand(&mut self, id: usize, depth: usize) -> Result<Parsed, Refusal> {
        let reference = &mut self.references[id];
        match reference.state {
            State::Declared(cyclic) => return Ok(self.cyclic[cyclic].mention.clone()),
            State::Inline(ref value, span) => {
                let value = value.clone();
                self.enter(depth + span - 1)?;
                return Ok(value);
            }
            State::SelfDefined => return Ok(self.fresh(Kind::Basic(Basic::Unknown))),
            State::Expanding(low) => {
                let cyclic = self.cyclic.len();
                reference.state = State::Declared(cyclic);
                let key = Key {
                    digest: None,
                    unkeyed: vec![cyclic],
                    recursive: true,
                };
                let mention = Parsed::keyed(Kind::Declared(cyclic), key);
                let value = Parsed::new(Kind::Basic(Basic::Unknown));
                let definition = String::new();
                self.cyclic.push(Cyclic {
                    definition,
                    value,
                    mention: mention.clone(),
                    low,
                });
                return Ok(mention);
            }
            State::Unconnected | State::Open(_) | State::Alias | State::Target => {}
        }
        self.expansions += 1;
        let (index, mark, target) = (self.expansions, self.waiting.len(), reference.target);
        let is_target = matches!(reference.state, State::Target);
        if is_target {
            reference.state = State::Expanding(index);
        }
        let outer = std::mem::replace(&mut self.deepest, depth);
        let mut value = self.read(target, depth)?;
        let peak = std::mem::replace(&mut self.deepest, outer);
        let reference = &mut self.references[id];
        if is_target && !reference.definition.is_empty() {
            value.definition.clone_from(&reference.definition);
        }
        if let State::Declared(cyclic) = reference.state {
            self.cyclic[cyclic].definition = std::mem::take(&mut value.definition);
            self.cyclic[cyclic].value = value;
            self.settle(cyclic, index, mark);
            return Ok(self.cyclic[cyclic].mention.clone());
        }
        reference.state = State::Inline(value.clone(), peak - depth + 1);
        self.deepest = outer.max(peak);
        Ok(value)
    }

    fn settle(&mut self, root: usize, index: usize, mark: usize) {
        let mut low = self.cyclic[root].low;
        for &member in &self.cyclic[root].value.node.1.borrow().unkeyed {
            low = low.min(self.cyclic[member].low);
        }
        self.cyclic[root].low = low;
        if low < index {
            return;
        }
        for member in self.declaration_key(root).unkeyed {
            let mut key = self.declaration_key(member);
            key.unkeyed.clear();
            *self.cyclic[member].mention.node.1.borrow_mut() = key;
        }
        for value in self.waiting.split_off(mark) {
            let key = key_of(value.kind());
            *value.node.1.borrow_mut() = key;
        }
    }

    fn declaration_key(&self, root: usize) -> Key {
        let mut encoding = Encoding {
            bytes: vec![DECLARED],
            recursive: true,
        };
        let (mut members, mut numbers) = (vec![root], Map::from_iter([(root, 0)]));
        let mut next = 0;
        while let Some(&member) = members.get(next) {
            let Cyclic {
                definition, value, ..
            } = &self.cyclic[member];
            encoding.member(definition, value, &mut |reference| {
                *numbers.entry(reference).or_insert_with(|| {
                    members.push(reference);
                    members.len() - 1
                })
            });
            next += 1;
        }
        encoding.key(members)
    }

    fn fresh(&mut self, kind: Kind<Parsed>) -> Parsed {
        let value = Parsed::new(kind);
        if !value.node.1.borrow().unkeyed.is_empty() {
            self.waiting.push(value.clone());
        }
        value
    }

    fn enter(&mut self, depth: usize) -> Result<(), Refusal> {
        self.deepest = self.deepest.max(depth);
        if depth > DEPTH_LIMIT {
            refuse!("schema nests deeper than {DEPTH_LIMIT} levels");
        }
        Ok(())
    }

    fn parse(&mut self, schema: &Value, depth: usize) -> Result<Parsed, Refusal> {
        match self.located.get(&ptr::from_ref(schema)) {
            Some(&place) => self.expand(place, depth),
            None => self.read(schema, depth),
        }
    }

    fn parse_all(&mut self, items: &[Value], depth: usize) -> Result<Vec<Parsed>, Refusal> {
        items
            .iter()
            .map(|item| self.parse(item, depth + 1))
            .collect()
    }

    fn read(&mut self, schema: &Value, depth: usize) -> Result<Parsed, Refusal> {
        self.enter(depth)?;
        match schema {
            Value::Object(object) => self.object(object, depth),
            Value::Bool(false) => Ok(self.fresh(Kind::Basic(Basic::Never))),
            Value::Bool(true) => Ok(self.fresh(Kind::Basic(Basic::Unknown))),
            _ => refuse!("schema must be an object or boolean"),
        }
    }

    fn object(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        if self.files && object.contains_key("x-mcp-file") {
            return Ok(self.fresh(Kind::Basic(Basic::File)));
        }
        if let Some(reference @ Value::String(name)) = object.get("$ref") {
            let place = match self.places.get(&ptr::from_ref(reference)) {
                Some(&place) => place,
                None => self.resolve(name)?,
            };
            return self.expand(place, depth + 1);
        }
        if let Some((combined, items)) = combinator(object) {
            let types = self.parse_all(items, depth)?;
            if let [only] = types.as_slice()
                && matches!(only.kind(), Kind::Declared(_))
            {
                return Ok(only.clone());
            }
            return Ok(self.fresh(combined(types)));
        }
        if let Some(value) = object.get("const") {
            return Ok(Parsed::literal(value));
        }
        if let Some(Value::Array(values)) = object.get("enum") {
            return Ok(self.fresh(Kind::Union(values.iter().map(Parsed::literal).collect())));
        }
        let names = match object.get("type") {
            Some(Value::Array(names)) => names,
            name => return self.named(object, type_name(object, name), depth),
        };
        let (mut seen, mut types) = (BTreeSet::new(), Vec::new());
        for name in names.iter().map(|name| type_name(object, Some(name))) {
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
        Ok(self.fresh(Kind::Basic(match name {
            Some("string") => Basic::String,
            Some("integer") => Basic::Integer,
            Some("number") => Basic::Number,
            Some("boolean") => Basic::Boolean,
            Some("null") => Basic::Null,
            Some("array") => return self.array(object, depth),
            Some("object") => return self.fields(object, depth),
            _ => Basic::Unknown,
        })))
    }

    fn array(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        let [prefix, rest] = if object.contains_key("prefixItems") {
            ["prefixItems", "items"]
        } else {
            ["items", "additionalItems"]
        };
        if let Some(Value::Array(prefix)) = object.get(prefix) {
            let prefix = self.parse_all(prefix, depth)?;
            let rest = self.rest(object.get(rest), depth)?;
            let min = Box::new(match object.get("minItems") {
                Some(Value::Number(text)) => count(text),
                _ => 0,
            });
            return Ok(self.fresh(Kind::Tuple { prefix, min, rest }));
        }
        let item = self.parse(object.get("items").unwrap_or(&TRUE), depth + 1)?;
        Ok(self.fresh(Kind::Array(Box::new(item))))
    }

    fn fields(&mut self, object: &Object, depth: usize) -> Result<Parsed, Refusal> {
        let properties = match object.get("properties") {
            Some(Value::Object(properties)) => properties,
            _ => &NO_PROPERTIES,
        };
        let mut fields = Vec::with_capacity(properties.len());
        for (name, schema) in properties {
            let value = self.parse(schema, depth + 1)?;
            fields.push(Field {
                name: name.clone(),
                value,
                required: false,
            });
        }
        if let Some(Value::Array(required)) = object.get("required") {
            for name in required.iter().filter_map(Value::text) {
                if let Ok(i) = fields.binary_search_by(|field| field.name.as_str().cmp(name)) {
                    fields[i].required = true;
                }
            }
        }
        let titled = !fields.is_empty();
        let rest = match self.rest(object.get("additionalProperties"), depth)? {
            Rest::Implicit if titled => Rest::Closed,
            rest => rest,
        };
        let mut value = self.fresh(Kind::Object { fields, rest });
        let title = object.get("title").and_then(Value::text).filter(|_| titled);
        value.definition = title.unwrap_or_default().to_string();
        Ok(value)
    }

    fn rest(&mut self, value: Option<&Value>, depth: usize) -> Result<Rest<Parsed>, Refusal> {
        Ok(match value {
            None => Rest::Implicit,
            Some(Value::Bool(false)) => Rest::Closed,
            Some(value) => Rest::Open(Box::new(self.parse(value, depth + 1)?)),
        })
    }
}

fn type_name<'a>(object: &Object, name: Option<&'a Value>) -> Option<&'a str> {
    let implied = object.contains_key("properties").then_some("object");
    name.and_then(Value::text).or(implied)
}
