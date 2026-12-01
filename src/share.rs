use crate::contract::{Entries, Refusal};
use crate::names::{Allocator, Map, sort, type_identifier};
use crate::schema::{Cyclic, Kind, Parsed, Rest, Shape, parse_shape};

#[derive(PartialEq)]
pub struct Type {
    pub kind: Kind<Type>,
    pub recursive: bool,
}

pub struct Declaration {
    pub value: Type,
    pub cyclic: bool,
    label: String,
    key: Vec<u8>,
    source: Option<Parsed>,
    shape: usize,
    uses: usize,
    attached: bool,
}

pub struct Tool {
    pub input: Shape<Type, usize>,
    pub output: Shape<Type, usize>,
    pub structured: bool,
}

pub type Catalog = Vec<(String, Tool)>;

pub type Declares = fn(&Kind<Parsed>) -> bool;

pub fn parse_catalog(
    entries: &Entries,
    files: bool,
    declares: Declares,
    declarations: &mut Vec<Declaration>,
) -> Result<Catalog, Refusal> {
    let mut cyclic = Vec::new();
    let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
    for [input, output] in entries.values() {
        inputs.push(parse_shape(input.as_ref(), files, &mut cyclic)?);
        outputs.push(parse_shape(output.as_ref(), false, &mut cyclic)?);
    }
    let inputs = share(inputs, declares, &cyclic, declarations);
    let outputs = share(outputs, declares, &cyclic, declarations);
    let shapes = inputs.into_iter().zip(outputs);
    let tools = entries
        .iter()
        .zip(shapes)
        .map(|((name, [_, schema]), (input, output))| {
            let structured = schema.is_some();
            (
                name.clone(),
                Tool {
                    input,
                    output,
                    structured,
                },
            )
        });
    Ok(tools.collect())
}

struct Sharing<'s> {
    cyclic: &'s [Cyclic],
    declares: Declares,
    types: Map<Vec<u8>, usize>,
    references: Vec<usize>,
    declarations: &'s mut Vec<Declaration>,
    declared: Vec<Vec<usize>>,
}

fn share(
    shapes: Vec<Shape<Parsed, Parsed>>,
    declares: Declares,
    cyclic: &[Cyclic],
    declarations: &mut Vec<Declaration>,
) -> Vec<Shape<Type, usize>> {
    let mut sharing = Sharing {
        cyclic,
        declares,
        types: Map::default(),
        references: Vec::new(),
        declarations,
        declared: vec![Vec::new(); shapes.len()],
    };
    for (i, shape) in shapes.iter().enumerate() {
        sharing.count(&shape.value, i, false);
        shape
            .named
            .iter()
            .for_each(|(_, value)| sharing.count(value, i, true));
    }
    let mut rewritten = Vec::with_capacity(shapes.len());
    for shape in &shapes {
        for value in &shape.declared {
            let id = sharing.types[&value.key()];
            sharing.attach(id);
            sharing.references.push(id);
        }
        let value = sharing.rewrite(&shape.value);
        let named = shape.named.iter();
        let named = named
            .map(|(name, value)| (name.clone(), sharing.rewrite(value)))
            .collect();
        sharing.build();
        rewritten.push((value, named));
    }
    for (key, id) in sharing.types {
        let declaration = &mut sharing.declarations[id];
        (declaration.key, declaration.source) = (key, None);
    }
    let shapes = rewritten.into_iter().zip(sharing.declared);
    shapes
        .map(|((value, named), declared)| Shape {
            value,
            named,
            declared,
        })
        .collect()
}

fn candidate(value: &Parsed) -> bool {
    !value.definition.is_empty()
        || matches!(value.kind(), Kind::Object { fields, .. } if !fields.is_empty())
}

impl Sharing<'_> {
    fn count(&mut self, value: &Parsed, shape: usize, named: bool) {
        let cyclic = self.cyclic;
        let mut pending = vec![(value, named)];
        while let Some((value, named)) = pending.pop() {
            let (source, definition, recursive) = match value.kind() {
                Kind::Declared(id) => (&cyclic[*id].value, &cyclic[*id].definition, true),
                _ => (value, &value.definition, false),
            };
            if recursive || candidate(value) {
                let next = self.declarations.len();
                let id = *self.types.entry(value.key()).or_insert(next);
                if id == next {
                    self.declarations.push(Declaration {
                        value: Type {
                            kind: Kind::Declared(id),
                            recursive,
                        },
                        cyclic: recursive,
                        label: if definition.is_empty() {
                            structural_label(source, cyclic)
                        } else {
                            definition.clone()
                        },
                        key: Vec::new(),
                        source: Some(source.clone()),
                        shape,
                        uses: if recursive || !definition.is_empty() {
                            2
                        } else {
                            0
                        },
                        attached: false,
                    });
                }
                let declaration = &mut self.declarations[id];
                let elsewhere = declaration.shape != shape;
                declaration.uses += usize::from(!named) + 2 * usize::from(elsewhere);
                if id != next {
                    continue;
                }
            }
            let (items, fields, rest) = source.kind().members();
            pending.extend(items.iter().map(|item| (item, false)));
            pending.extend(fields.iter().map(|field| (&field.value, false)));
            if let Some(Rest::Open(value)) = rest {
                pending.push((value, false));
            }
        }
    }

    fn rewrite(&mut self, value: &Parsed) -> Type {
        let cyclic = matches!(value.kind(), Kind::Declared(_));
        if cyclic || candidate(value) {
            let id = self.types[&value.key()];
            let accepted = !value.definition.is_empty() || (self.declares)(value.kind());
            if cyclic || accepted && self.declarations[id].uses > 1 {
                self.references.push(id);
                return Type {
                    kind: Kind::Declared(id),
                    recursive: value.recursive(),
                };
            }
        }
        self.rewrite_within(value)
    }

    fn rewrite_within(&mut self, value: &Parsed) -> Type {
        match value.kind() {
            Kind::Declared(_) => self.rewrite(value),
            kind => {
                let kind = kind.map(|member| self.rewrite(member));
                Type {
                    kind,
                    recursive: value.recursive(),
                }
            }
        }
    }

    fn attach(&mut self, id: usize) {
        let declaration = &mut self.declarations[id];
        if !std::mem::replace(&mut declaration.attached, true) {
            self.declared[declaration.shape].push(id);
        }
    }

    fn build(&mut self) {
        self.references.reverse();
        while let Some(id) = self.references.pop() {
            self.attach(id);
            if let Some(source) = self.declarations[id].source.take() {
                let waiting = self.references.len();
                self.declarations[id].value = self.rewrite_within(&source);
                self.references[waiting..].reverse();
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
        let definition = match field.value.kind() {
            Kind::Declared(id) if !cyclic[*id].definition.is_empty() => &cyclic[*id].definition,
            _ => &field.value.definition,
        };
        let name = if definition.is_empty() {
            &field.name
        } else {
            definition
        };
        label.push_str(&type_identifier(name));
    }
    if fields.len() > 3 {
        label.push_str("Etc");
    }
    label
}

pub struct Scope<'d> {
    pub declarations: &'d [Declaration],
    pub names: Allocator,
    declared: Vec<String>,
}

impl<'d> Scope<'d> {
    pub fn new(declarations: &'d [Declaration], names: Allocator) -> Scope<'d> {
        Scope {
            declarations,
            names,
            declared: vec![String::new(); declarations.len()],
        }
    }

    pub fn name(&self, id: usize) -> &str {
        &self.declared[id]
    }

    pub fn name_declarations(&mut self, binding: &str, tools: &[(String, Tool)]) {
        let binding = type_identifier(binding);
        for direction in ["Input", "Output"] {
            let mut ids: Vec<usize> = Vec::new();
            for (_, Tool { input, output, .. }) in tools {
                ids.extend(&if direction == "Input" { input } else { output }.declared);
            }
            let key = |id: usize| (&self.declarations[id].label, &self.declarations[id].key);
            sort(&mut ids, &|a, b| key(a).cmp(&key(b)));
            for id in ids {
                let label = type_identifier(&self.declarations[id].label);
                self.declared[id] = self.names.unique(&format!("{binding}{direction}{label}"));
            }
        }
    }
}
