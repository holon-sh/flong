use std::borrow::Cow;
use std::collections::hash_map;
use std::collections::{BTreeMap, BTreeSet};
use std::iter;
use std::ops::Index;

use crate::names::{Allocator, LONGEST_IDENTIFIER, Map, finish_identifier, type_identifier};
use crate::schema::{
    self, Kind, Literal, LiteralKind, Parsed, ParsedShape, StructuralKey, parse_shape,
};
use crate::tools::{Refusal, Tools};

pub const EXPORT_NAMES: [&str; 4] = ["Inputs", "Outputs", "InputTypes", "OutputTypes"];

pub type Rest = schema::Rest<Box<Type>>;
pub type Field = schema::Field<Type>;

#[derive(PartialEq)]
pub enum Type {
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
    Array(Box<Type>),
    Tuple {
        prefix: Vec<Type>,
        min: i64,
        rest: Rest,
    },
    Object {
        fields: Vec<Field>,
        rest: Rest,
    },
    Union(Vec<Type>),
    Intersection(Vec<Type>),
    Declared(DeclarationId),
}

impl Type {
    pub fn unwrapped(&self) -> &Type {
        let mut value = self;
        while let Type::Union(items) | Type::Intersection(items) = value
            && let [only] = items.as_slice()
        {
            value = only;
        }
        value
    }

    /// Whether a type is a single string.
    pub fn is_listed_string(&self) -> bool {
        matches!(self, Type::Literal(literal) if matches!(literal.kind, LiteralKind::String(_)))
    }

    /// Whether a type allows any text, or any that is a time.
    fn is_text(&self) -> bool {
        matches!(self, Type::String | Type::DateTime)
    }

    /// Whether a type can stand for an intersection of several parts. An object type with fields cannot: it is closed to the fields of the other parts. Nor can a list whose items cannot: Python takes no `list[str]` for a `list[object]`.
    fn whole(&self) -> bool {
        match self {
            Type::Unknown | Type::Tuple { .. } | Type::Intersection(_) | Type::Declared(_) => false,
            Type::Array(item) => item.whole(),
            Type::Object { fields, rest } => fields.is_empty() && *rest == Rest::Implicit,
            Type::Union(items) => items.iter().all(Type::whole),
            _ => true,
        }
    }

    pub fn map_value(&self) -> Option<&Type> {
        match self {
            Type::Object {
                fields,
                rest: Rest::Open(value),
            } if fields.is_empty() => Some(value),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeclarationId(usize);

enum Label {
    Named(String),
    Anonymous(Vec<String>),
}

pub struct Declaration {
    pub value: Type,
    pub tags: Vec<String>,
    pub cyclic: bool,
    label: Label,
    key: StructuralKey,
}

#[derive(Default)]
pub struct Declarations(Vec<Declaration>);

impl Index<DeclarationId> for Declarations {
    type Output = Declaration;

    fn index(&self, id: DeclarationId) -> &Declaration {
        &self.0[id.0]
    }
}

#[derive(Default)]
struct MatchState {
    either: bool,
    pairs: BTreeSet<(DeclarationId, DeclarationId)>,
    left: BTreeSet<DeclarationId>,
    right: BTreeSet<DeclarationId>,
}

impl Declarations {
    pub fn expanded<'t>(&'t self, value: &'t Type) -> &'t Type {
        match value.unwrapped() {
            Type::Declared(id) => self[*id].value.unwrapped(),
            value => value,
        }
    }

    fn scalar_part<'t>(&'t self, items: &'t [Type]) -> Option<&'t Type> {
        self.part_within(items, &mut BTreeSet::new(), &mut Map::default())
            .0
            .filter(|part| !matches!(self.expanded(part), Type::Object { .. }))
    }

    fn matches(&self, one: &Type, other: &Type, state: &mut MatchState) -> bool {
        let (one, other) = (one.unwrapped(), other.unwrapped());
        if one == other {
            return true;
        }
        if let (Type::Declared(a), Type::Declared(b)) = (one, other)
            && !state.pairs.insert((*a, *b))
        {
            return true;
        }
        if let Type::Declared(id) = one {
            let cyclic = self[*id].cyclic;
            if cyclic && !state.left.insert(*id) {
                return false;
            }
            let ok = self.matches(&self[*id].value, other, state);
            if cyclic {
                state.left.remove(id);
            }
            return ok;
        }
        if let Type::Declared(id) = other {
            let cyclic = self[*id].cyclic;
            if cyclic && !state.right.insert(*id) {
                return false;
            }
            let ok = self.matches(one, &self[*id].value, state);
            if cyclic {
                state.right.remove(id);
            }
            return ok;
        }
        if let Type::Intersection(items) = one
            && let Some(part) = self.scalar_part(items)
        {
            return self.matches(part, other, state);
        }
        if let Type::Intersection(items) = other
            && let Some(part) = self.scalar_part(items)
        {
            return self.matches(one, part, state);
        }
        let text = |value: &Type| match value {
            Type::Union(items) => items.iter().any(|item| self.expanded(item).is_text()),
            value => value.is_text(),
        };
        if text(other) && self.string_literal(one)
            || state.either && text(one) && self.string_literal(other)
        {
            return true;
        }
        match (one, other) {
            (Type::Array(a), Type::Array(b)) => self.matches(a, b, state),
            (Type::Union(a), Type::Union(b)) => {
                a.len() == b.len() && iter::zip(a, b).all(|(a, b)| self.matches(a, b, state))
            }
            (a, b) => match (a.map_value(), b.map_value()) {
                (Some(a), Some(b)) => self.matches(a, b, state),
                _ => match (a, b) {
                    (Type::DateTime, Type::String) => true,
                    (Type::String, Type::DateTime) => state.either,
                    _ => false,
                },
            },
        }
    }

    /// Whether `specific` is the same type as `general` or refines its strings to date-time or to those a schema lists.
    fn refines(&self, specific: &Type, general: &Type) -> bool {
        self.matches(specific, general, &mut MatchState::default())
    }

    fn compatible(&self, one: &Type, other: &Type) -> bool {
        let mut state = MatchState {
            either: true,
            ..MatchState::default()
        };
        self.matches(one, other, &mut state)
    }

    fn all_leaves<'t>(
        &'t self,
        value: &'t Type,
        active: &mut BTreeSet<DeclarationId>,
        cache: &mut Map<DeclarationId, bool>,
        branch: &impl Fn(&'t Type) -> Option<&'t [Type]>,
        leaf: &impl Fn(&'t Type) -> bool,
    ) -> (bool, bool) {
        match value.unwrapped() {
            Type::Declared(id) => {
                if let Some(&cached) = cache.get(id) {
                    return (cached, false);
                }
                if !active.insert(*id) {
                    return (false, true);
                }
                let (ok, cyclic) = self.all_leaves(&self[*id].value, active, cache, branch, leaf);
                active.remove(id);
                if !cyclic {
                    cache.insert(*id, ok);
                }
                (ok, cyclic)
            }
            other => {
                let Some(items) = branch(other) else {
                    return (leaf(other), false);
                };
                if items.is_empty() {
                    return (false, false);
                }
                let (mut ok, mut cyclic) = (true, false);
                for item in items {
                    let (item_ok, item_cyclic) = self.all_leaves(item, active, cache, branch, leaf);
                    cyclic |= item_cyclic;
                    if !item_ok {
                        ok = false;
                        break;
                    }
                }
                (ok, cyclic)
            }
        }
    }

    fn string_literal(&self, value: &Type) -> bool {
        self.all_leaves(
            value,
            &mut BTreeSet::new(),
            &mut Map::default(),
            &|t| match t {
                Type::Union(items) => Some(items),
                _ => None,
            },
            &Type::is_listed_string,
        )
        .0
    }

    /// The part that stands for an intersection that is not an object type.
    pub fn part<'t>(&'t self, items: &'t [Type]) -> Option<&'t Type> {
        let part = self
            .part_within(items, &mut BTreeSet::new(), &mut Map::default())
            .0?;
        (!matches!(self.expanded(part), Type::Object { .. })
            || self.merged(items, |_| true).is_none())
        .then_some(part)
    }

    fn resolve_item<'t>(
        &'t self,
        item: &'t Type,
        active: &mut BTreeSet<DeclarationId>,
        cache: &mut Map<DeclarationId, Option<&'t Type>>,
    ) -> (Option<&'t Type>, bool) {
        match item.unwrapped() {
            Type::Declared(id) => match self[*id].value.unwrapped() {
                body @ (Type::Intersection(_) | Type::Declared(_)) => {
                    if let Some(&cached) = cache.get(id) {
                        return (cached, false);
                    }
                    if !active.insert(*id) {
                        return (None, true);
                    }
                    let (resolved, cyclic) = self.resolve_item(body, active, cache);
                    active.remove(id);
                    if !cyclic {
                        cache.insert(*id, resolved);
                    }
                    (resolved, cyclic)
                }
                expanded if expanded.whole() => (Some(item), false),
                _ => (None, false),
            },
            Type::Intersection(inner) => self.part_within(inner, active, cache),
            expanded if expanded.whole() => (Some(item), false),
            _ => (None, false),
        }
    }

    fn part_within<'t>(
        &'t self,
        items: &'t [Type],
        active: &mut BTreeSet<DeclarationId>,
        cache: &mut Map<DeclarationId, Option<&'t Type>>,
    ) -> (Option<&'t Type>, bool) {
        if let [only] = items {
            return (Some(only), false);
        }
        let mut candidates = Vec::new();
        let mut cyclic = false;
        for item in items {
            let (resolved, item_cyclic) = self.resolve_item(item, active, cache);
            cyclic |= item_cyclic;
            candidates.extend(resolved);
        }
        let chosen = candidates.into_iter().reduce(|chosen, item| {
            if self.refines(item, chosen) && !self.refines(chosen, item) {
                item
            } else {
                chosen
            }
        });
        (chosen, cyclic)
    }

    /// The fields of an object type, or of an intersection of object types.
    pub fn object<'t>(&'t self, value: &'t Type) -> Option<Merged<'t>> {
        self.merged(std::slice::from_ref(value), |_| true)
    }

    pub fn merged<'t>(
        &'t self,
        items: &'t [Type],
        expands: impl Fn(&Declaration) -> bool,
    ) -> Option<Merged<'t>> {
        let mut fields = BTreeMap::new();
        let mut open = false;
        let mut seen = BTreeSet::new();
        let mut pending: Vec<&Type> = items.iter().rev().collect();
        while let Some(item) = pending.pop() {
            let (own, rest) = match item.unwrapped() {
                Type::Object { fields, rest } => (fields, rest),
                Type::Intersection(items) => {
                    pending.extend(items.iter().rev());
                    continue;
                }
                Type::Declared(id) if expands(&self[*id]) => {
                    if seen.insert(*id) {
                        pending.push(&self[*id].value);
                    }
                    continue;
                }
                _ => return None,
            };
            open |= matches!(rest, Rest::Open(_));
            for field in own {
                let (merged, required) = fields
                    .entry(field.name.as_str())
                    .or_insert((field, field.required));
                *required |= field.required;
                if field.value != Type::Unknown {
                    if merged.value == Type::Unknown || self.refines(&field.value, &merged.value) {
                        *merged = field;
                    } else if !self.compatible(&merged.value, &field.value) {
                        return None;
                    }
                }
            }
        }
        let fields = fields.into_values().collect();
        Some(Merged { fields, open })
    }
}

pub struct Merged<'t> {
    /// Each field, and whether any of the types requires it.
    pub fields: Vec<(&'t Field, bool)>,
    pub open: bool,
}

pub struct Shape {
    pub value: Type,
    pub named: Vec<Field>,
    pub declared: Vec<DeclarationId>,
}

pub struct Tool {
    pub input: Shape,
    pub returns: Returns<Shape>,
}

impl Tool {
    pub fn shapes(&self) -> impl Iterator<Item = &Shape> {
        iter::once(&self.input).chain(self.returns.output())
    }
}

pub struct Catalog {
    pub tools: BTreeMap<String, Tool>,
    pub declarations: Declarations,
    reserved: Vec<String>,
}

/// What a tool's method resolves to, `T` standing for the tool's output schema.
pub enum Returns<T> {
    /// The result's structured content, of the output schema.
    Structured(T),
    /// The whole [result](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#tool-result), as the
    /// SDK answers it: its content blocks, and its structured content of the output schema. A tool whose output is a
    /// single string field resolves to this: programs read a result through its content blocks
    /// (`result.content[0].text`) before its declared type, and a structured `{content: string}` broke them.
    Result(T),
    /// The whole result, its content blocks: the tool declares no output schema.
    Content,
}

impl<T> Returns<T> {
    /// The output schema, unless the tool declares none.
    pub fn output(&self) -> Option<&T> {
        match self {
            Returns::Structured(output) | Returns::Result(output) => Some(output),
            Returns::Content => None,
        }
    }

    pub fn map<'t, U>(&'t self, f: impl FnOnce(&'t T) -> U) -> Returns<U> {
        match self {
            Returns::Structured(output) => Returns::Structured(f(output)),
            Returns::Result(output) => Returns::Result(f(output)),
            Returns::Content => Returns::Content,
        }
    }
}

impl Catalog {
    /// Each tool's method, named by `name` from the tool's own name. A tool has none where another tool would get
    /// the same name, the client uses the name itself, or the request reserves it: a tool the server adds never
    /// changes what a method calls.
    pub fn methods(&self, name: fn(&str) -> String) -> Vec<Option<String>> {
        let names: Vec<String> = self.tools.keys().map(|tool| name(tool)).collect();
        let mut taken: Map<&str, usize> = Map::from_iter([("Caller", 1), ("Outputs", 1)]);
        taken.extend(self.reserved.iter().map(|name| (name.as_str(), 1)));
        for name in &names {
            *taken.entry(name).or_default() += 1;
        }
        let methods = names
            .iter()
            .map(|name| (taken[name.as_str()] == 1).then(|| name.clone()));
        methods.collect()
    }

    /// The fields of a tool's input as a call gives them, `{count?, orderId}`, each alternative after `unpack`.
    pub fn arguments(&self, tool: &Tool, unpack: &str) -> String {
        let declarations = &self.declarations;
        let alternatives = match declarations.expanded(&tool.input.value) {
            Type::Union(items) => items.as_slice(),
            value => std::slice::from_ref(value),
        };
        let alternatives = alternatives.iter().map(|alternative| {
            let Some(merged) = declarations.object(alternative) else {
                return "...".to_string();
            };
            let fields = merged.fields.iter().map(|(field, required)| {
                let optional = if *required { "" } else { "?" };
                format!("{}{optional}", field.name)
            });
            format!("{unpack}{{{}}}", fields.collect::<Vec<_>>().join(", "))
        });
        alternatives.collect::<Vec<_>>().join(" | ")
    }
}

/// What a client answers for a name that calls no tool: each tool's call, as the client's language writes it.
pub fn no_such_tool(calls: impl IntoIterator<Item = String>) -> String {
    let calls: Vec<String> = calls.into_iter().collect();
    format!("no such tool; the tools are {}", calls.join(", "))
}

pub type Declares = fn(&Parsed) -> bool;

fn candidate(value: &Parsed) -> bool {
    !value.definition.is_empty()
        || matches!(value.kind(), Kind::Object { fields, .. } if !fields.is_empty())
}

pub fn parse_catalog(
    tools: &Tools,
    declares: Declares,
    tagged_inputs: bool,
    reserved: Vec<String>,
    structured: bool,
) -> Result<Catalog, Refusal> {
    let mut cyclic = Vec::new();
    let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
    for tool in tools.values() {
        inputs.push(parse_shape(
            &tool.input,
            tool.embeds,
            &mut cyclic,
            tagged_inputs,
            tool.file_module.as_deref(),
        )?);
        if let Some(output) = &tool.output {
            outputs.push(parse_shape(output, tool.embeds, &mut cyclic, false, None)?);
        }
    }
    let mut declarations = Declarations::default();
    let inputs = share(inputs, declares, &cyclic, &mut declarations);
    let mut outputs = share(outputs, declares, &cyclic, &mut declarations).into_iter();
    let mut text_cache = Map::default();
    let mut is_text = |value: &Type| {
        declarations
            .all_leaves(
                value,
                &mut BTreeSet::new(),
                &mut text_cache,
                &|t| match t {
                    Type::Intersection(items) => Some(items),
                    _ => None,
                },
                &Type::is_text,
            )
            .0
    };
    let mut one_string = |output: &Shape| {
        matches!(declarations.object(&output.value), Some(Merged { fields, open: false })
            if matches!(fields.as_slice(), [(field, _)] if is_text(&field.value)))
    };
    let tools = tools
        .iter()
        .zip(inputs)
        .map(|((name, tool), input)| {
            let returns = match tool.output.as_ref().and_then(|_| outputs.next()) {
                Some(output) if !structured && one_string(&output) => Returns::Result(output),
                Some(output) => Returns::Structured(output),
                None => Returns::Content,
            };
            (name.clone(), Tool { input, returns })
        })
        .collect();
    Ok(Catalog {
        tools,
        declarations,
        reserved,
    })
}

struct SharedType<'s> {
    declaration: DeclarationId,
    source: &'s Parsed,
    shape: usize,
    used: bool,
    repeated: bool,
    built: bool,
}

struct Sharing<'s> {
    cyclic: &'s [Parsed],
    declares: Declares,
    current: usize,
    types: Map<StructuralKey, usize>,
    shared: Vec<SharedType<'s>>,
    references: Vec<usize>,
    declarations: &'s mut Declarations,
    declared: Vec<Vec<DeclarationId>>,
}

fn share(
    shapes: Vec<ParsedShape>,
    declares: Declares,
    cyclic: &[Parsed],
    declarations: &mut Declarations,
) -> Vec<Shape> {
    let mut sharing = Sharing {
        cyclic,
        declares,
        current: 0,
        types: Map::default(),
        shared: Vec::new(),
        references: Vec::new(),
        declarations,
        declared: vec![Vec::new(); shapes.len()],
    };
    for (i, shape) in shapes.iter().enumerate() {
        sharing.current = i;
        sharing.count(&shape.value, false);
        for value in shape.named.values() {
            sharing.count(value, true);
        }
    }
    let mut rewritten = Vec::with_capacity(shapes.len());
    for shape in &shapes {
        let value = sharing.rewrite(&shape.value);
        let named = shape
            .named
            .iter()
            .map(|(name, value)| Field {
                name: name.clone(),
                value: sharing.rewrite(value),
                required: true,
                tags: Vec::new(),
            })
            .collect();
        sharing.build();
        rewritten.push((value, named));
    }
    rewritten
        .into_iter()
        .zip(sharing.declared)
        .map(|((value, named), declared)| Shape {
            value,
            named,
            declared,
        })
        .collect()
}

impl<'s> Sharing<'s> {
    fn count(&mut self, value: &'s Parsed, named: bool) {
        let cyclic = self.cyclic;
        let mut pending = vec![(value, named)];
        while let Some((value, named)) = pending.pop() {
            let (source, recursive) = match value.kind() {
                Kind::Declared(id) => (&cyclic[id.0], true),
                _ => (value, false),
            };
            if (recursive || candidate(value))
                && !self.mention(value.key(), source, recursive, named)
            {
                continue;
            }
            pending.extend(source.kind().children().map(|item| (item, false)));
        }
    }

    fn mention(
        &mut self,
        key: StructuralKey,
        source: &'s Parsed,
        cyclic: bool,
        named: bool,
    ) -> bool {
        let (index, first) = match self.types.entry(key) {
            hash_map::Entry::Occupied(entry) => (*entry.get(), false),
            hash_map::Entry::Vacant(entry) => {
                let label = if source.definition.is_empty() {
                    Label::Anonymous(structural_label(source, self.cyclic))
                } else {
                    Label::Named(source.definition.clone())
                };
                self.declarations.0.push(Declaration {
                    value: Type::Unknown,
                    tags: source.tags().to_vec(),
                    cyclic,
                    label,
                    key: entry.key().clone(),
                });
                self.shared.push(SharedType {
                    declaration: DeclarationId(self.declarations.0.len() - 1),
                    source,
                    shape: self.current,
                    used: false,
                    repeated: false,
                    built: false,
                });
                (*entry.insert(self.shared.len() - 1), true)
            }
        };
        let current = self.current;
        let shared = &mut self.shared[index];
        shared.repeated |= shared.shape != current;
        shared.repeated |= !named && std::mem::replace(&mut shared.used, true);
        first
    }

    fn rewrite(&mut self, value: &Parsed) -> Type {
        let named = !value.definition.is_empty() || matches!(value.kind(), Kind::Declared(_));
        if named || candidate(value) {
            let shared = self.types[&value.key()];
            if named || self.shared[shared].repeated && (self.declares)(value) {
                return self.reference(shared);
            }
        }
        self.rewrite_within(value)
    }

    fn rewrite_rest(&mut self, rest: &schema::Rest<Parsed>) -> Rest {
        match rest {
            schema::Rest::Implicit => Rest::Implicit,
            schema::Rest::Closed => Rest::Closed,
            schema::Rest::Open(value) => Rest::Open(Box::new(self.rewrite(value))),
        }
    }

    fn rewrite_within(&mut self, value: &Parsed) -> Type {
        match value.kind() {
            Kind::Unknown => Type::Unknown,
            Kind::Never => Type::Never,
            Kind::String => Type::String,
            Kind::DateTime => Type::DateTime,
            Kind::Integer => Type::Integer,
            Kind::Number => Type::Number,
            Kind::Boolean => Type::Boolean,
            Kind::Null => Type::Null,
            Kind::File(module) => Type::File(module.clone()),
            Kind::Literal(literal) => Type::Literal(literal.clone()),
            Kind::Array(item) => Type::Array(Box::new(self.rewrite(item))),
            Kind::Tuple { prefix, min, rest } => Type::Tuple {
                prefix: prefix.iter().map(|item| self.rewrite(item)).collect(),
                min: *min,
                rest: self.rewrite_rest(rest),
            },
            Kind::Object { fields, rest } => Type::Object {
                fields: fields
                    .iter()
                    .map(|field| Field {
                        name: field.name.clone(),
                        value: self.rewrite(&field.value),
                        required: field.required,
                        tags: field.tags.clone(),
                    })
                    .collect(),
                rest: self.rewrite_rest(rest),
            },
            Kind::Union(items) => {
                Type::Union(items.iter().map(|item| self.rewrite(item)).collect())
            }
            Kind::Intersection(items) => {
                Type::Intersection(items.iter().map(|item| self.rewrite(item)).collect())
            }
            Kind::Declared(_) => self.rewrite(value),
        }
    }

    fn reference(&mut self, shared: usize) -> Type {
        self.references.push(shared);
        Type::Declared(self.shared[shared].declaration)
    }

    fn build(&mut self) {
        self.references.reverse();
        while let Some(shared) = self.references.pop() {
            let shared = &mut self.shared[shared];
            if !std::mem::replace(&mut shared.built, true) {
                self.declared[shared.shape].push(shared.declaration);
                let (declaration, source) = (shared.declaration, shared.source);
                let waiting = self.references.len();
                self.declarations.0[declaration.0].value = self.rewrite_within(source);
                self.references[waiting..].reverse();
            }
        }
    }
}

fn structural_label(value: &Parsed, cyclic: &[Parsed]) -> Vec<String> {
    let Kind::Object { fields, .. } = value.kind() else {
        return Vec::new();
    };
    let mut parts: Vec<String> = fields
        .iter()
        .take(3)
        .map(|field| {
            match field.value.kind() {
                Kind::Declared(id) if !cyclic[id.0].definition.is_empty() => {
                    &cyclic[id.0].definition
                }
                _ if !field.value.definition.is_empty() => &field.value.definition,
                _ => &field.name,
            }
            .clone()
        })
        .collect();
    if fields.len() > 3 {
        parts.push("Etc".into());
    }
    parts
}

pub struct Scope<'d> {
    pub declarations: &'d Declarations,
    pub names: Allocator,
    declared: Vec<String>,
}

impl<'d> Scope<'d> {
    pub fn new(catalog: &'d Catalog, mut names: Allocator, name: fn(&str) -> String) -> Scope<'d> {
        let declarations = &catalog.declarations;
        let mut declared = vec![String::new(); declarations.0.len()];
        for (i, direction) in ["Input", "Output"].into_iter().enumerate() {
            let shapes = catalog
                .tools
                .values()
                .filter_map(|tool| tool.shapes().nth(i));
            let mut ids: Vec<DeclarationId> = shapes
                .flat_map(|shape| shape.declared.iter().copied())
                .collect();
            // A label made from fields never takes a name that a schema gives.
            ids.sort_by_cached_key(|&id| {
                let a = &declarations[id];
                let (anonymous, label) = match &a.label {
                    Label::Named(label) => (false, Cow::Borrowed(label.as_str())),
                    Label::Anonymous(parts) => (
                        true,
                        Cow::Owned(parts.iter().map(|part| type_identifier(part)).collect()),
                    ),
                };
                (anonymous, label, &a.key)
            });
            for id in ids {
                let label = match &declarations[id].label {
                    Label::Named(part) => name(part),
                    Label::Anonymous(parts) => {
                        let label: String = parts.iter().map(|part| name(part)).collect();
                        finish_identifier(label, LONGEST_IDENTIFIER)
                    }
                };
                declared[id.0] = names.unique(&format!("{direction}{label}"));
            }
        }
        Scope {
            declarations,
            names,
            declared,
        }
    }

    pub fn name(&self, id: DeclarationId) -> &str {
        &self.declared[id.0]
    }
}
