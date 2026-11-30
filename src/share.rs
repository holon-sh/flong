use std::collections::BTreeMap;
use std::collections::hash_map;
use std::fmt::Write;
use std::ops::Index;

use crate::contract::{Entry, Refusal};
use crate::golang::go_struct;
use crate::json::write_string;
use crate::names::{Allocator, Map, type_identifier};
use crate::schema::{self, Cyclic, CyclicId, Kind, Literal, Parsed, ParsedShape, parse_shape};

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Unknown,
    Never,
    String,
    Integer,
    Number,
    Boolean,
    Null,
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
    File,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rest {
    Implicit,
    Closed,
    Open { value: Box<Type>, recursive: bool },
}

#[derive(Clone, Debug, PartialEq)]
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
        Type::Object { fields, rest }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeclarationId(usize);

pub struct Declaration {
    pub value: Type,
    pub cyclic: bool,
    label: String,
    key: String,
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
        || matches!(&*value.kind, Kind::Object { fields, .. } if !fields.is_empty())
}

impl Declares {
    fn accepts(self, value: &Parsed) -> bool {
        match (self, &*value.kind) {
            (Declares::Candidate, _) => candidate(value),
            (Declares::TypedDict, Kind::Object { rest, .. }) => {
                matches!(rest, schema::Rest::Closed)
            }
            (Declares::Struct, Kind::Object { fields, rest }) => go_struct(
                fields.iter().map(|field| field.name.as_str()),
                matches!(rest, schema::Rest::Open { .. }),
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

struct SharedType {
    declaration: DeclarationId,
    always: bool,
    source: Parsed,
    shape: usize,
    uses: usize,
    values: usize,
    several: bool,
    attached: bool,
    built: bool,
}

impl SharedType {
    fn declared(&self) -> bool {
        self.always || self.values > 1 || self.uses > 1 && self.several
    }
}

struct Sharing<'s> {
    cyclic: &'s [Cyclic],
    declares: Declares,
    current: usize,
    types: Map<String, usize>,
    shared: Vec<SharedType>,
    keys: Map<CyclicId, String>,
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
        keys: Map::default(),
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
        let recursive: Vec<usize> = shape
            .declared
            .iter()
            .map(|&id| sharing.recursive_type(id))
            .collect();
        for &shared in &recursive {
            sharing.attach(shared);
        }
        for &shared in &recursive {
            sharing.reference(shared);
        }
        let value = sharing.rewrite(&shape.value);
        let named = shape
            .named
            .iter()
            .map(|(name, value)| (name.clone(), sharing.rewrite(value)))
            .collect();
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

impl Sharing<'_> {
    fn count(&mut self, value: &Parsed, named: bool) {
        let cyclic = self.cyclic;
        let value = if let Kind::Declared(id) = &*value.kind {
            let key = self.recursive_key(*id);
            let declared = &cyclic[id.0];
            if !self.mention(key, &declared.value, &declared.definition, true, named) {
                return;
            }
            &declared.value
        } else if candidate(value) {
            let key = self.key(value);
            if !self.mention(key, value, &value.definition, false, named) {
                return;
            }
            value
        } else {
            value
        };
        match &*value.kind {
            Kind::Array(item) => self.count(item, false),
            Kind::Tuple { prefix, rest, .. } => {
                prefix.iter().for_each(|item| self.count(item, false));
                self.count_rest(rest);
            }
            Kind::Object { fields, rest } => {
                fields
                    .iter()
                    .for_each(|field| self.count(&field.value, false));
                self.count_rest(rest);
            }
            Kind::Union(items) | Kind::Intersection(items) => {
                items.iter().for_each(|item| self.count(item, false))
            }
            Kind::Unknown
            | Kind::Never
            | Kind::String
            | Kind::Integer
            | Kind::Number
            | Kind::Boolean
            | Kind::Null
            | Kind::Literal(_)
            | Kind::Declared(_)
            | Kind::File => {}
        }
    }

    fn count_rest(&mut self, rest: &schema::Rest) {
        if let schema::Rest::Open { value, .. } = rest {
            self.count(value, false);
        }
    }

    fn mention(
        &mut self,
        key: String,
        source: &Parsed,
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
                    source: source.clone(),
                    shape: self.current,
                    uses: 0,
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
        shared.uses += 1;
        if !named {
            shared.values += 1;
        }
        first
    }

    fn rewrite(&mut self, value: &Parsed) -> Type {
        if let Kind::Declared(id) = &*value.kind {
            let shared = self.recursive_type(*id);
            return self.reference(shared);
        }
        if candidate(value) {
            let shared = self.types[&self.key(value)];
            if self.shared[shared].declared()
                && (!value.definition.is_empty() || self.declares.accepts(value))
            {
                return self.reference(shared);
            }
        }
        self.rewrite_within(value)
    }

    fn rewrite_rest(&mut self, rest: &schema::Rest) -> Rest {
        match rest {
            schema::Rest::Implicit => Rest::Implicit,
            schema::Rest::Closed => Rest::Closed,
            schema::Rest::Open { value, recursive } => Rest::Open {
                value: Box::new(self.rewrite(value)),
                recursive: *recursive,
            },
        }
    }

    fn rewrite_within(&mut self, value: &Parsed) -> Type {
        match &*value.kind {
            Kind::Unknown => Type::Unknown,
            Kind::Never => Type::Never,
            Kind::String => Type::String,
            Kind::Integer => Type::Integer,
            Kind::Number => Type::Number,
            Kind::Boolean => Type::Boolean,
            Kind::Null => Type::Null,
            Kind::File => Type::File,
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

    fn attach(&mut self, shared: usize) {
        let shared = &mut self.shared[shared];
        if !shared.attached {
            shared.attached = true;
            self.declared[shared.shape].push(shared.declaration);
        }
    }

    fn reference(&mut self, shared: usize) -> Type {
        self.attach(shared);
        let declaration = self.shared[shared].declaration;
        if !self.shared[shared].built {
            self.shared[shared].built = true;
            let source = self.shared[shared].source.clone();
            let value = self.rewrite_within(&source);
            self.declarations.0[declaration.0].value = value;
        }
        Type::Declared(declaration)
    }

    fn recursive_type(&mut self, id: CyclicId) -> usize {
        let key = self.recursive_key(id);
        self.types[&key]
    }

    fn recursive_key(&mut self, id: CyclicId) -> String {
        if let Some(key) = self.keys.get(&id) {
            return key.clone();
        }
        let key = self.key(&Parsed::of(Kind::Declared(id)));
        self.keys.insert(id, key.clone());
        key
    }

    fn key(&self, value: &Parsed) -> String {
        let mut out = String::new();
        spell(&mut out, value, self.cyclic, &mut Map::default());
        out
    }
}

fn spell(out: &mut String, value: &Parsed, cyclic: &[Cyclic], seen: &mut Map<CyclicId, usize>) {
    let _ = write!(out, "({}", value.kind.code());
    write_string(out, &value.definition);
    match &*value.kind {
        Kind::Declared(id) => {
            if let Some(number) = seen.get(id) {
                let _ = write!(out, "#{number})");
                return;
            }
            seen.insert(*id, seen.len());
            write_string(out, &cyclic[id.0].definition);
            spell(out, &cyclic[id.0].value, cyclic, seen);
        }
        Kind::Literal(literal) => out.push_str(&literal.json),
        Kind::Array(item) => spell(out, item, cyclic, seen),
        Kind::Tuple { prefix, min, rest } => {
            let _ = write!(out, "{min}");
            for item in prefix {
                spell(out, item, cyclic, seen);
            }
            spell_rest(out, rest, cyclic, seen);
        }
        Kind::Object { fields, rest } => {
            for field in fields {
                write_string(out, &field.name);
                out.push_str(if field.required { "true" } else { "false" });
                spell(out, &field.value, cyclic, seen);
            }
            spell_rest(out, rest, cyclic, seen);
        }
        Kind::Union(items) | Kind::Intersection(items) => {
            for item in items {
                spell(out, item, cyclic, seen);
            }
        }
        Kind::Unknown
        | Kind::Never
        | Kind::String
        | Kind::Integer
        | Kind::Number
        | Kind::Boolean
        | Kind::Null
        | Kind::File => {}
    }
    out.push(')');
}

fn spell_rest(
    out: &mut String,
    rest: &schema::Rest,
    cyclic: &[Cyclic],
    seen: &mut Map<CyclicId, usize>,
) {
    let _ = write!(out, "{}{}", rest.code(), rest.recursive());
    if let schema::Rest::Open { value, .. } = rest {
        spell(out, value, cyclic, seen);
    }
}

fn structural_label(value: &Parsed, cyclic: &[Cyclic]) -> String {
    let Kind::Object { fields, .. } = &*value.kind else {
        return String::new();
    };
    let mut label = String::new();
    for field in fields.iter().take(3) {
        let name = match &*field.value.kind {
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
    declared: Vec<String>,
}

impl<'d> Scope<'d> {
    pub fn new(declarations: &'d Declarations, names: Allocator) -> Scope<'d> {
        Scope {
            declarations,
            names,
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
