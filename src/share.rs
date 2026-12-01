use std::collections::BTreeMap;
use std::collections::hash_map;
use std::ops::Index;
use std::rc::Rc;

use crate::contract::{Entry, Refusal};
use crate::golang::go_struct;
use crate::names::{Allocator, Map, type_identifier};
use crate::schema::{self, Cyclic, Kind, Literal, Parsed, ParsedShape, parse_shape};
use crate::text::Room;

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Unknown,
    Never,
    String,
    Integer,
    Number,
    Boolean,
    Null,
    Literal {
        literal: Literal,
        integer: bool,
    },
    Array(Rc<Type>),
    Tuple {
        prefix: Rc<Vec<Type>>,
        min: i64,
        rest: Rest,
    },
    Object {
        fields: Rc<Vec<Field>>,
        rest: Rest,
    },
    Union(Rc<Vec<Type>>),
    Intersection(Rc<Vec<Type>>),
    Declared(DeclarationId),
    File,
}

impl Eq for Type {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rest {
    Implicit,
    Closed,
    Open { value: Rc<Type>, recursive: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub value: Type,
    pub required: bool,
}

impl Type {
    pub fn object(fields: Vec<Field>, rest: Rest) -> Type {
        let rest = match rest {
            Rest::Implicit if !fields.is_empty() => Rest::Closed,
            rest => rest,
        };
        Type::Object {
            fields: Rc::new(fields),
            rest,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeclarationId(usize);

pub struct Declaration {
    pub value: Type,
    pub cyclic: bool,
    label: String,
    key: Vec<u8>,
}

#[derive(Default)]
pub struct Declarations(Vec<Declaration>);

impl Index<DeclarationId> for Declarations {
    type Output = Declaration;

    fn index(&self, id: DeclarationId) -> &Declaration {
        &self.0[id.0]
    }
}

pub struct Shape {
    pub value: Type,
    pub named: Vec<(String, Type)>,
    pub declared: Vec<DeclarationId>,
}

pub struct Tool {
    pub input: Shape,
    pub output: Shape,
    pub structured: bool,
}

pub type Catalog = BTreeMap<String, Tool>;

#[derive(Clone, Copy)]
pub enum Declares {
    Candidate,
    TypedDict,
    Struct,
}

fn candidate(value: &Parsed) -> bool {
    !value.definition.is_empty()
        || matches!(value.kind(), Kind::Object { fields, .. } if !fields.is_empty())
}

fn leaf(value: &Parsed) -> bool {
    matches!(value.kind().members(), ([], [], None))
}

impl Declares {
    fn accepts(self, value: &Parsed) -> bool {
        match (self, value.kind()) {
            (Declares::Candidate, _) => candidate(value),
            (Declares::TypedDict, Kind::Object { rest, .. }) => {
                matches!(rest, schema::Rest::Closed)
            }
            (Declares::Struct, Kind::Object { fields, rest }) => go_struct(
                fields.iter().map(|field| field.name.as_str()),
                matches!(rest, schema::Rest::Open(_)),
            ),
            (Declares::TypedDict | Declares::Struct, _) => false,
        }
    }
}

pub fn entries<E: Entry>(entries: &BTreeMap<String, E>) -> Vec<(&String, &dyn Entry)> {
    entries
        .iter()
        .map(|(name, entry)| (name, entry as &dyn Entry))
        .collect()
}

pub fn parse_catalog(
    entries: &[(&String, &dyn Entry)],
    files: bool,
    declares: Declares,
    declarations: &mut Declarations,
) -> Result<Catalog, Refusal> {
    let mut cyclic = Vec::new();
    let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
    for (_, entry) in entries {
        inputs.push(parse_shape(entry.input(), files, &mut cyclic)?);
        outputs.push(parse_shape(entry.output(), false, &mut cyclic)?);
    }
    let inputs = share(inputs, declares, &cyclic, declarations);
    let outputs = share(outputs, declares, &cyclic, declarations);
    Ok(entries
        .iter()
        .zip(inputs.into_iter().zip(outputs))
        .map(|((name, entry), (input, output))| {
            let structured = entry.output().is_some();
            (
                name.to_string(),
                Tool {
                    input,
                    output,
                    structured,
                },
            )
        })
        .collect())
}

struct SharedType<'s> {
    declaration: DeclarationId,
    always: bool,
    source: &'s Parsed,
    shape: usize,
    values: usize,
    several: bool,
    attached: bool,
    built: bool,
}

impl SharedType<'_> {
    fn declared(&self) -> bool {
        self.always || self.values > 1 || self.several
    }
}

struct Inline {
    value: Type,
    references: Vec<Reference>,
}

#[derive(Clone, Copy)]
enum Reference {
    Shared(usize),
    Inline(usize),
    Built(usize),
}

struct Sharing<'s> {
    cyclic: &'s [Cyclic],
    declares: Declares,
    current: usize,
    types: Map<Vec<u8>, usize>,
    shared: Vec<SharedType<'s>>,
    recounted: Map<Vec<u8>, usize>,
    inlined: Map<Vec<u8>, usize>,
    inline: Vec<Inline>,
    references: Vec<Reference>,
    declarations: &'s mut Declarations,
    declared: Vec<Vec<DeclarationId>>,
}

fn share(
    shapes: Vec<ParsedShape>,
    declares: Declares,
    cyclic: &[Cyclic],
    declarations: &mut Declarations,
) -> Vec<Shape> {
    let mut sharing = Sharing {
        cyclic,
        declares,
        current: 0,
        types: Map::default(),
        shared: Vec::new(),
        recounted: Map::default(),
        inlined: Map::default(),
        inline: Vec::new(),
        references: Vec::new(),
        declarations,
        declared: vec![Vec::new(); shapes.len()],
    };
    for (i, shape) in shapes.iter().enumerate() {
        sharing.current = i;
        sharing.count(&shape.value, false);
        for (_, value) in &shape.named {
            sharing.count(value, true);
        }
    }
    let mut rewritten = Vec::with_capacity(shapes.len());
    for shape in &shapes {
        for value in &shape.declared {
            let shared = sharing.types[&value.key()];
            sharing.attach(shared);
            sharing.reference(shared);
        }
        let value = sharing.rewrite(&shape.value);
        let named = shape
            .named
            .iter()
            .map(|(name, value)| (name.clone(), sharing.rewrite(value)))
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
            let (source, definition, recursive) = match value.kind() {
                Kind::Declared(id) => (&cyclic[id.0].value, &cyclic[id.0].definition, true),
                _ => (value, &value.definition, false),
            };
            let expands = if recursive || candidate(value) {
                self.mention(value.key(), source, definition, recursive, named)
            } else {
                leaf(value) || self.recount(value.key())
            };
            if !expands {
                continue;
            }
            let (items, fields, rest) = source.kind().members();
            let fields = fields.iter().map(|field| &field.value);
            pending.extend(items.iter().chain(fields).map(|item| (item, false)));
            if let Some(schema::Rest::Open(value)) = rest {
                pending.push((value, false));
            }
        }
    }

    fn recount(&mut self, key: Vec<u8>) -> bool {
        let visits = self.recounted.entry(key).or_default();
        *visits += 1;
        *visits <= 2
    }

    fn mention(
        &mut self,
        key: Vec<u8>,
        source: &'s Parsed,
        definition: &str,
        cyclic: bool,
        named: bool,
    ) -> bool {
        let (index, first) = match self.types.entry(key) {
            hash_map::Entry::Occupied(entry) => (*entry.get(), false),
            hash_map::Entry::Vacant(entry) => {
                let label = if definition.is_empty() {
                    structural_label(source, self.cyclic)
                } else {
                    definition.to_string()
                };
                self.declarations.0.push(Declaration {
                    value: Type::Unknown,
                    cyclic,
                    label,
                    key: entry.key().clone(),
                });
                self.shared.push(SharedType {
                    declaration: DeclarationId(self.declarations.0.len() - 1),
                    always: cyclic || !definition.is_empty(),
                    source,
                    shape: self.current,
                    values: 0,
                    several: false,
                    attached: false,
                    built: false,
                });
                (*entry.insert(self.shared.len() - 1), true)
            }
        };
        let current = self.current;
        let shared = &mut self.shared[index];
        shared.several = shared.several || shared.shape != current;
        if !named {
            shared.values += 1;
        }
        first
    }

    fn rewrite(&mut self, value: &Parsed) -> Type {
        if let Kind::Declared(_) = value.kind() {
            let shared = self.types[&value.key()];
            return self.reference(shared);
        }
        if candidate(value) {
            let shared = self.types[&value.key()];
            if self.shared[shared].declared()
                && (!value.definition.is_empty() || self.declares.accepts(value))
            {
                return self.reference(shared);
            }
        }
        if leaf(value) {
            return self.rewrite_within(value);
        }
        let key = value.key();
        let inline = match self.inlined.get(&key) {
            Some(&inline) => inline,
            None => {
                let waiting = self.references.len();
                let value = self.rewrite_within(value);
                let references = self.references.split_off(waiting);
                self.inline.push(Inline { value, references });
                self.inlined.insert(key, self.inline.len() - 1);
                self.inline.len() - 1
            }
        };
        let Inline { value, references } = &self.inline[inline];
        if !references.is_empty() {
            self.references.push(Reference::Inline(inline));
        }
        value.clone()
    }

    fn rewrite_rest(&mut self, rest: &schema::Rest) -> Rest {
        match rest {
            schema::Rest::Implicit => Rest::Implicit,
            schema::Rest::Closed => Rest::Closed,
            schema::Rest::Open(value) => Rest::Open {
                value: Rc::new(self.rewrite(value)),
                recursive: value.recursive(),
            },
        }
    }

    fn rewrite_all(&mut self, items: &[Parsed]) -> Rc<Vec<Type>> {
        Rc::new(items.iter().map(|item| self.rewrite(item)).collect())
    }

    fn rewrite_within(&mut self, value: &Parsed) -> Type {
        match value.kind() {
            Kind::Unknown => Type::Unknown,
            Kind::Never => Type::Never,
            Kind::String => Type::String,
            Kind::Integer => Type::Integer,
            Kind::Number => Type::Number,
            Kind::Boolean => Type::Boolean,
            Kind::Null => Type::Null,
            Kind::File => Type::File,
            Kind::Literal(literal) => Type::Literal {
                literal: literal.clone(),
                integer: literal.json != "-0" && !literal.json.contains(['.', 'e', 'E']),
            },
            Kind::Array(item) => Type::Array(Rc::new(self.rewrite(item))),
            Kind::Tuple { prefix, min, rest } => Type::Tuple {
                prefix: self.rewrite_all(prefix),
                min: *min,
                rest: self.rewrite_rest(rest),
            },
            Kind::Object { fields, rest } => {
                let fields = fields
                    .iter()
                    .map(|field| Field {
                        name: field.name.clone(),
                        value: self.rewrite(&field.value),
                        required: field.required,
                    })
                    .collect();
                Type::Object {
                    fields: Rc::new(fields),
                    rest: self.rewrite_rest(rest),
                }
            }
            Kind::Union(items) => Type::Union(self.rewrite_all(items)),
            Kind::Intersection(items) => Type::Intersection(self.rewrite_all(items)),
            Kind::Declared(_) => self.rewrite(value),
        }
    }

    fn attach(&mut self, shared: usize) {
        let shared = &mut self.shared[shared];
        if !shared.attached {
            shared.attached = true;
            self.declared[shared.shape].push(shared.declaration);
        }
    }

    fn reference(&mut self, shared: usize) -> Type {
        self.references.push(Reference::Shared(shared));
        Type::Declared(self.shared[shared].declaration)
    }

    fn build(&mut self) {
        self.references.reverse();
        while let Some(reference) = self.references.pop() {
            match reference {
                Reference::Shared(shared) => {
                    self.attach(shared);
                    let shared = &mut self.shared[shared];
                    if !std::mem::replace(&mut shared.built, true) {
                        let (declaration, source) = (shared.declaration, shared.source);
                        let waiting = self.references.len();
                        self.declarations.0[declaration.0].value = self.rewrite_within(source);
                        self.references[waiting..].reverse();
                    }
                }
                Reference::Inline(inline) => {
                    self.references.push(Reference::Built(inline));
                    let references = self.inline[inline].references.iter().rev();
                    self.references.extend(references);
                }
                Reference::Built(inline) => self.inline[inline].references.clear(),
            }
        }
    }
}

fn structural_label(value: &Parsed, cyclic: &[Cyclic]) -> String {
    let Kind::Object { fields, .. } = value.kind() else {
        return String::new();
    };
    let mut label = String::new();
    for field in fields.iter().take(3) {
        let name = match field.value.kind() {
            Kind::Declared(id) if !cyclic[id.0].definition.is_empty() => &cyclic[id.0].definition,
            _ if !field.value.definition.is_empty() => &field.value.definition,
            _ => &field.name,
        };
        label.push_str(&type_identifier(name));
    }
    if fields.len() > 3 {
        label.push_str("Etc");
    }
    label
}

pub struct Scope<'d> {
    pub declarations: &'d Declarations,
    pub names: Allocator,
    pub room: Room,
    declared: Vec<String>,
}

impl<'d> Scope<'d> {
    pub fn new(declarations: &'d Declarations, names: Allocator) -> Scope<'d> {
        Scope {
            declarations,
            names,
            room: Room::new(),
            declared: vec![String::new(); declarations.0.len()],
        }
    }

    pub fn name(&self, id: DeclarationId) -> &str {
        &self.declared[id.0]
    }

    pub fn name_declarations(&mut self, binding: &str, tools: &Catalog) {
        let declarations = self.declarations;
        let binding_name = type_identifier(binding);
        for (direction, output) in [("Input", false), ("Output", true)] {
            let mut ids: Vec<DeclarationId> = tools
                .values()
                .flat_map(|tool| {
                    if output { &tool.output } else { &tool.input }
                        .declared
                        .iter()
                        .copied()
                })
                .collect();
            ids.sort_by(|a, b| {
                let (a, b) = (&declarations[*a], &declarations[*b]);
                (&a.label, &a.key).cmp(&(&b.label, &b.key))
            });
            for id in ids {
                self.declared[id.0] = self.names.unique(&format!(
                    "{binding_name}{direction}{}",
                    type_identifier(&declarations[id].label)
                ));
            }
        }
    }
}
