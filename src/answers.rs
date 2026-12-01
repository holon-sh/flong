use std::collections::BTreeMap;

use crate::json::{Reader, Value, quoted};

const TARGETS: [&str; 3] = ["typescript", "python", "go"];

fn run(request: &str) -> Result<String, String> {
    crate::run(request.into())
}

pub fn read(text: &[u8]) -> Value {
    let mut reader = Reader::new(text);
    let value = reader.value().unwrap();
    reader.end().unwrap();
    value
}

pub fn files(request: &str) -> BTreeMap<String, String> {
    let answer = run(request).unwrap_or_else(|refusal| panic!("refused: {refusal}"));
    let Value::Object(files) = &mut read(answer.as_bytes()) else {
        panic!("generate answered {answer}");
    };
    std::mem::take(files)
        .into_iter()
        .map(|(name, mut text)| match &mut text {
            Value::String(text) => (name, std::mem::take(text)),
            _ => panic!("{name} is not text"),
        })
        .collect()
}

pub fn generate(target: &str, name: &str, tools: &str) -> String {
    let name = quoted(name);
    format!(r#"{{"generate": {{"target": "{target}", "name": {name}, "tools": {tools}}}}}"#)
}

fn check(tools: &str) -> String {
    format!(r#"{{"check": {tools}}}"#)
}

pub fn named<'n>(names: impl IntoIterator<Item = &'n str>) -> String {
    let tools = names.into_iter().map(|name| {
        let name = quoted(name);
        format!(r#"{{"name": {name}, "inputSchema": {{"type": "object"}}}}"#)
    });
    format!("[{}]", tools.collect::<Vec<_>>().join(","))
}

fn property(schema: &str) -> String {
    format!(r#"{{"type": "object", "properties": {{"p": {schema}}}}}"#)
}

fn input(target: &str, schema: &str) -> String {
    let tools = format!(r#"[{{"name": "t", "inputSchema": {schema}}}]"#);
    generate(target, "x", &tools)
}

fn types(target: &str, schema: &str) -> String {
    let file = match target {
        "typescript" => "index.d.mts",
        "python" => "__init__.py",
        _ => "types.go",
    };
    files(&input(target, schema)).remove(file).unwrap()
}

fn declared<'t>(types: &'t str, prefix: &str) -> Vec<&'t str> {
    types
        .lines()
        .filter_map(|line| line.strip_prefix(prefix)?.split(' ').next())
        .collect()
}

const TYPESCRIPT_INPUT: &str = "export type Input";
const GO_INPUT: &str = "type Input";

fn titled(title: &str, properties: &str) -> String {
    format!(r#"{{"type": "object", "title": "{title}", "properties": {{{properties}}}}}"#)
}

fn leaf(title: &str) -> String {
    titled(title, r#""k": {}"#)
}

fn arrays(depth: usize, items: &str) -> String {
    r#"{"type": "array", "items": "#.repeat(depth) + items + &"}".repeat(depth)
}

#[test]
fn a_request_that_breaks_a_rule_is_refused() {
    let property = |schema: &str| input("go", &property(schema));
    assert!(run(&generate("go", "x", &named(["read"]))).is_ok());
    for (rule, request) in [
        ("nothing", String::new()),
        ("no function", "{}".into()),
        ("not an object", "[]".into()),
        ("unknown function", r#"{"check_tools": []}"#.into()),
        ("two functions", r#"{"check": [], "check": []}"#.into()),
        ("text after the request", r#"{"check": []} {}"#.into()),
        ("unknown target", generate("wasm", "x", "[]")),
        ("tools null", generate("go", "x", "null")),
        ("unknown member", generate("go", "x", r#"[], "app": "a""#)),
        (
            "no target",
            r#"{"generate": {"name": "x", "tools": []}}"#.into(),
        ),
        (
            "no name",
            r#"{"generate": {"target": "typescript", "tools": []}}"#.into(),
        ),
        (
            "no tools",
            r#"{"generate": {"target": "typescript", "name": "x"}}"#.into(),
        ),
        (
            "tool listed twice",
            generate("go", "x", &named(["read", "read"])),
        ),
        (
            "output null",
            generate(
                "go",
                "x",
                r#"[{"name": "read", "inputSchema": {"type": "object"}, "outputSchema": null}]"#,
            ),
        ),
        ("unresolved reference", property(r##"{"$ref": "#/nope"}"##)),
        (
            "external reference in a cycle",
            input(
                "go",
                r##"{"type": "object", "properties": {"p": {"$ref": "#/$defs/A"}}, "$defs": {"A": {"anyOf": [{"$ref": "/$defs/B"}]}, "B": {"$ref": "#/$defs/A"}}}"##,
            ),
        ),
        ("schema number", property("5")),
        (
            "too deep in a type list",
            property(&arrays(127, r#"{"type": ["string"]}"#)),
        ),
        (
            "too deep through a reference",
            input(
                "go",
                &format!(
                    r##"{{"type": "object", "properties": {{"direct": {{"$ref": "#/$defs/D"}}, "nested": {}}}, "$defs": {{"D": {}}}}}"##,
                    arrays(70, r##"{"$ref": "#/$defs/D"}"##),
                    arrays(70, "{}")
                ),
            ),
        ),
    ] {
        assert!(run(&request).is_err(), "{rule} was accepted");
    }
}

#[test]
fn a_tool_is_read_as_tools_list_returns_it() {
    let trimmed =
        r#"{"name": "read", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}"#;
    let listed = format!(
        r#"{trimmed}, "title": "Read", "icons": [{{"src": "https://example.com/i.png"}}], "annotations": {{"readOnlyHint": true}}, "_meta": {{"a": [1, {{"b": null}}]}}, "unspecified": "x"}}"#
    );
    let listed = format!("[{listed}]");
    assert_eq!(run(&check(&listed)), Ok(String::new()));
    for target in TARGETS {
        assert_eq!(
            files(&generate(target, "x", &listed)),
            files(&generate(target, "x", &format!("[{trimmed}}}]"))),
            "{target}"
        );
    }
    for skipped in [r#"[1 2]"#, r#"{"a" 1}"#, "[1,]", "tru", r#""\q""#, "\"\n\""] {
        let tool = format!(r#"{trimmed}, "title": {skipped}}}"#);
        let checked = run(&check(&format!("[{tool}]")));
        assert!(checked.is_err(), "{skipped} was skipped as JSON");
    }
}

#[test]
fn tool_names_follow_the_mcp_rule() {
    for (name, valid) in [
        (String::new(), false),
        ("re\nad".into(), false),
        ("re\rad".into(), false),
        ("re\0ad".into(), false),
        ("n".repeat(1025), false),
        ("n".repeat(1024), true),
        ("a\tb\u{2028}c".into(), true),
    ] {
        let checked = run(&check(&named([name.as_str()])));
        assert_eq!(checked.is_ok(), valid, "{:.20?}", name);
    }
}

#[test]
fn a_tool_takes_the_last_type_member_of_its_input() {
    for (input, refused) in [
        (r#"{"Type":"object"}"#, true),
        (r#"{"type":"object","TYPE":"string"}"#, false),
        (r#"{"type":"string","type":"object"}"#, false),
        (r#"{"type":"object","type":null}"#, true),
        (r#"[{"type":"object"}]"#, true),
    ] {
        let checked = run(&check(&format!(
            r#"[{{"name":"t","inputSchema":{input}}}]"#
        )));
        assert_eq!(checked.is_err(), refused, "{input}");
    }
}

#[test]
fn each_target_names_its_code_after_the_server_or_says_what_to_change() {
    for (target, names, comment, named) in [
        (
            "typescript",
            ["index.d.mts", "index.mjs"].as_slice(),
            "//",
            None,
        ),
        (
            "python",
            &["__init__.py"],
            "#",
            Some("\nclass ExampleComOrdersV2:\n"),
        ),
        (
            "go",
            &["client.go", "types.go"],
            "//",
            Some("\npackage examplecomordersv2\n"),
        ),
    ] {
        let files = files(&generate(target, "example.com/Orders-v2", "[]"));
        assert_eq!(files.keys().collect::<Vec<_>>(), names);
        for (file, text) in files {
            let header = format!("{comment} Code generated by flong. DO NOT EDIT.\n\n");
            assert!(text.starts_with(&header), "{target} {file}");
            assert!(
                named.is_none_or(|named| text.contains(named)),
                "{target} {file}"
            );
        }
    }
    for (name, refusing) in [
        ("", ["python", "go"].as_slice()),
        ("заказы", &["python", "go"]),
        ("3d-printer", &["python", "go"]),
        ("none", &["python"]),
        ("tool-error", &["python"]),
        ("input types", &["python"]),
        ("type", &["go"]),
        ("Main", &["go"]),
        ("init", &["go"]),
        ("documentation", &["go"]),
    ] {
        for target in TARGETS {
            let refusal = run(&generate(target, name, "[]")).err();
            assert_eq!(
                refusal.is_some(),
                refusing.contains(&target),
                "{target} {name}"
            );
            assert!(
                refusal.is_none_or(|refusal| refusal
                    .starts_with(&format!("name {}", quoted(name)))
                    && refusal.ends_with("; choose another name")),
                "{target} {name}"
            );
        }
    }
}

#[test]
fn each_tool_gets_one_method() {
    let tools = named([
        "runtime.run",
        "class",
        "a-b",
        "a_b",
        "Caller",
        "_hidden",
        "9",
        "ÅInput",
    ]);
    for (target, file, before, methods) in [
        (
            "python",
            "__init__.py",
            "    async def ",
            [
                "x9",
                "Caller2",
                "hidden",
                "a_b",
                "a_b2",
                "class_",
                "runtime_run",
                "Input",
            ],
        ),
        (
            "go",
            "client.go",
            "func (c Client) ",
            [
                "X9",
                "Caller2",
                "Hidden",
                "AB",
                "AB2",
                "Class",
                "RuntimeRun",
                "Input",
            ],
        ),
    ] {
        let files = files(&generate(target, "x", &tools));
        let (_, client) = files[file]
            .split_once("self._caller = caller")
            .unwrap_or(("", &files[file]));
        let named: Vec<&str> = client
            .lines()
            .filter_map(|line| line.strip_prefix(before)?.split('(').next())
            .collect();
        assert_eq!(named, methods, "{target}");
    }
}

#[test]
fn a_schema_within_the_limits_generates() {
    let schema = format!(
        r##"{{"type": "object", "properties": {{"a": {{"$ref": "#/$defs/Bridge"}}, "z": {}}}, "$defs": {{
            "Bridge": {{"type": "object", "properties": {{"node": {{"$ref": "#/$defs/Node"}}}}}},
            "Node": {{"type": "object", "properties": {{"next": {}}}}}}}}}"##,
        arrays(64, r##"{"$ref": "#/$defs/Bridge"}"##),
        arrays(64, r##"{"$ref": "#/$defs/Node"}"##)
    );
    assert_eq!(run(&input("typescript", &schema)).err(), None);
}

#[test]
fn chains_of_definitions_generate_at_any_length() {
    const LENGTH: usize = 9000;
    let chain = |section: &str, name: fn(usize) -> usize, definition: &str, root: &str| {
        let (mut definitions, mut each) = (Vec::new(), Vec::new());
        let mut before = r#"{"type": "string"}"#.to_string();
        for i in 0..LENGTH {
            let name = name(i);
            let own = format!(r##"{{"$ref": "#/{section}/B{name:04}"}}"##);
            let body = definition.replace("OWN", &own).replace("BEFORE", &before);
            definitions.push(format!(r#""B{name:04}": {body}"#));
            each.push(format!(r#""p{i:04}": {own}"#));
            before = own;
        }
        let root = root
            .replace("EACH", &each.join(", "))
            .replace("LAST", &before);
        let definitions = definitions.join(", ");
        format!(r#"{{"type": "object", {root}, "{section}": {{{definitions}}}}}"#)
    };
    let object = r#"{"type": "object", "properties": {"before": BEFORE, "own": OWN}}"#;
    let union = r#"{"anyOf": [BEFORE, {"type": "object", "properties": {"own": OWN}}]}"#;
    let last_named_first = chain(
        "$defs",
        |i| LENGTH - 1 - i,
        object,
        r#""properties": {EACH}"#,
    );
    let last_counted_first = chain("definitions", |i| i, object, r#""$defs": {"A": LAST}"#);
    let unions = chain(
        "$defs",
        |i| i,
        union,
        r#""anyOf": [{"type": "object", "properties": {EACH}}, LAST]"#,
    );
    for (schema, target, text, count) in [
        (last_named_first, "typescript", r#""own"?: InputB"#, LENGTH),
        (last_counted_first, "go", "\ntype InputB", LENGTH),
        (unions, "python", "    @_typing.overload\n", LENGTH + 2),
    ] {
        let found = types(target, &schema).matches(text).count();
        assert_eq!(found, count, "{target} {schema:.60}");
    }
}

#[test]
fn types_are_declared_in_the_order_the_schema_reaches_them() {
    let d4 = titled(
        "D4",
        &format!(r#""b": {}, "c": {}"#, leaf("D3"), leaf("D2")),
    );
    let tuple = format!(
        r#""t": {{"type": "array", "prefixItems": [{}], "items": {}}}"#,
        leaf("D2"),
        leaf("D1")
    );
    let pair = |p: &str, q: &str| {
        let object = |k: &str| format!(r#"{{"type": "object", "properties": {{"k": {k}}}}}"#);
        format!(r#""p": {}, "q": {}"#, object(p), object(q))
    };
    let numbers = |min: usize| {
        format!(r#"{{"type": "array", "prefixItems": [{{"type": "number"}}], "minItems": {min}}}"#)
    };
    for (properties, names) in [
        (
            format!(r#""a": {d4}, "z": {}"#, leaf("D1")),
            vec!["D4", "D3", "D2", "D1", "D0"],
        ),
        (tuple, vec!["D2", "D1", "D0"]),
        (pair("{}", "{}"), vec!["K", "D0"]),
        (pair(r#"{"const": 1}"#, r#"{"const": 2}"#), vec!["D0"]),
        (pair(&numbers(0), &numbers(1)), vec!["D0"]),
    ] {
        let schema = format!(
            r#"{{"type": "object", "properties": {{{properties}}}, "additionalProperties": {}}}"#,
            leaf("D0")
        );
        for (target, prefix) in [("typescript", TYPESCRIPT_INPUT), ("go", GO_INPUT)] {
            let types = types(target, &schema);
            assert_eq!(declared(&types, prefix), names, "{target} {schema}");
        }
    }
}

#[test]
fn types_that_differ_in_one_character_are_not_merged() {
    const LONGEST: usize = 192;
    let one = |length: usize, at: usize| "a".repeat(at) + "b" + &"a".repeat(length - at - 1);
    let constants: Vec<String> = (1..=LONGEST)
        .flat_map(|length| ["a".repeat(length), one(length, length - 1)])
        .chain((0..LONGEST - 1).map(|at| one(LONGEST, at)))
        .map(|text| quoted(&text))
        .collect();
    let properties: Vec<String> = constants
        .iter()
        .enumerate()
        .map(|(i, constant)| {
            let value = property(&format!(r#"{{"const": {constant}}}"#));
            format!(r#""p{i}": {value}"#)
        })
        .collect();
    let schema = format!(
        r#"{{"type": "object", "properties": {{{}}}}}"#,
        properties.join(", ")
    );
    let types = types("typescript", &schema);
    for constant in &constants {
        assert!(types.contains(constant), "{constant} was merged away");
    }
}

#[test]
fn python_takes_each_of_an_inputs_alternatives_once_in_the_order_the_schema_lists_them() {
    let schema = format!(
        r#"{{"type": "object", "anyOf": [{{"anyOf": [{}, {}]}}, {}, {}]}}"#,
        leaf("C"),
        leaf("B"),
        leaf("A"),
        leaf("C")
    );
    let module = types("python", &schema);
    let arguments: Vec<&str> = module
        .lines()
        .filter_map(|line| line.strip_prefix("    async def t(self, /, **arguments: "))
        .collect();
    let takes = |name: &str| format!("_typing.Unpack[Input{name}]) -> _CallToolResult: ...");
    let mut expected = ["C", "B", "A"].map(takes).to_vec();
    expected.push("_builtins.object) -> _CallToolResult:".into());
    assert_eq!(arguments, expected);
}

#[test]
fn python_writes_the_fields_of_a_merged_definition_once_for_every_merge() {
    let python = |merges: &[&str]| {
        let merged =
            r##"{"allOf": [{"$ref": "#/$defs/D"}, {"type": "object", "properties": {"z": {}}}]}"##;
        let merges: Vec<String> = merges
            .iter()
            .map(|name| format!(r#""{name}": {merged}, "#))
            .collect();
        let schema = format!(
            r##"{{"type": "object", "properties": {{{}"clash": {{"allOf": [{{"type": "object", "properties": {{"a": {{"type": "string"}}}}}}, {{"type": "object", "properties": {{"a": {{"type": "integer"}}}}}}]}}, "none": {{"allOf": []}}, "one": {{"allOf": [{{"$ref": "#/$defs/D"}}]}}, "open": {{"allOf": [{{"$ref": "#/$defs/O"}}]}}}}, "$defs": {{
                "C": {{"type": "object", "properties": {{"self": {{"$ref": "#/$defs/C"}}}}}},
                "D": {{"type": "object", "properties": {{"f": {{"allOf": [{{"$ref": "#/$defs/C"}}, {{"type": "object", "properties": {{"y": {{}}}}}}]}}, "k": {{"type": "object", "properties": {{"x": {{}}}}}}}}}},
                "O": {{"type": "object", "properties": {{"m": {{}}}}, "additionalProperties": true}}}}}}"##,
            merges.concat()
        );
        types("python", &schema)
    };
    let (once, twice) = (python(&["p"]), python(&["p", "q"]));
    let written = |text: &str| text.matches(r#"{"x": "#).count();
    assert_eq!(written(&twice), written(&once));
    for line in [
        r#""clash": _typing.NotRequired[_builtins.object]"#,
        r#""none": _typing.NotRequired[_builtins.dict[_builtins.str, _builtins.object]]"#,
        r#""one": _typing.NotRequired[InputD]"#,
        r#"TInputOpen = _typing.TypedDict("TInputOpen", {"m": "#,
        r#""f": _typing.NotRequired[InputDF]"#,
    ] {
        assert!(twice.contains(line), "{line}");
    }
}

#[test]
fn python_types_each_property_by_its_own_schema_when_type_names_collide() {
    let inner = titled("A", &format!(r#""b": {}"#, property("{}")));
    let outer = titled("AB", &format!(r#""e": {inner}"#));
    let module = types("python", &property(&outer));
    for line in [
        r#"TInput = _typing.TypedDict("TInput", {"p": _typing.NotRequired[InputAB]})"#,
        r#"InputAB = _typing.TypedDict("InputAB", {"e": _typing.NotRequired[InputA]})"#,
        r#"InputA = _typing.TypedDict("InputA", {"b": _typing.NotRequired[InputAB2]})"#,
    ] {
        assert!(module.contains(line), "{line}");
    }
}

#[test]
fn schemas_type_to_128_levels_and_check_at_any_depth() {
    let subschemas = (r#"{"type":"object","properties":{"n":"#, "}}");
    let literals = (r#"{"type":"object","const":["#, "]}");
    let listed = (
        r#"{"type":"object","properties":{"n":{"type":["object","null"],"properties":{"n":"#,
        "}}}}",
    );
    for ((open, close), depth, typed) in [
        (subschemas, 128, true),
        (subschemas, 129, false),
        (subschemas, 4990, false),
        (literals, 4990, true),
        (listed, 42, true),
        (listed, 43, false),
    ] {
        let schema = open.repeat(depth) + r#"{"type":"string"}"# + &close.repeat(depth);
        let tools =
            format!(r#"[{{"name":"nested","inputSchema":{schema},"outputSchema":{schema}}}]"#);
        for target in TARGETS {
            let answered = run(&generate(target, "x", &tools)).is_ok();
            assert_eq!(answered, typed, "{open} {target} {depth}");
        }
        let checked = run(&check(&tools));
        assert_eq!(checked, Ok(String::new()), "{open} {depth}");
    }
}

#[test]
fn a_type_list_is_the_union_of_the_types_it_names() {
    let types = |schema: &str| types("typescript", &property(schema));
    for (listed, union) in [
        (
            r#"{"type": ["string", "null", "string"]}"#,
            r#"{"anyOf": [{"type": "string"}, {"type": "null"}]}"#,
        ),
        (
            r#"{"type": ["object", "null", 5], "properties": {"k": {}}}"#,
            r#"{"anyOf": [{"type": "object", "properties": {"k": {}}}, {"type": "null"}]}"#,
        ),
        (
            r#"{"type": ["null", ["string"]]}"#,
            r#"{"anyOf": [{"type": "null"}, {}]}"#,
        ),
    ] {
        assert_eq!(types(listed), types(union), "{listed}");
    }
}

#[test]
fn composition_keywords_add_to_the_properties_beside_them() {
    let id = r#""type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]"#;
    let limit = r#"{"type": "object", "properties": {"limit": {"type": "integer"}}}"#;
    let both = r#"{"type": "object", "properties": {"id": {"type": "string"}, "limit": {"type": "integer"}}, "required": ["id"]}"#;
    for (composed, plain) in [
        (format!(r#"{{{id}, "allOf": [{limit}]}}"#), both.to_string()),
        (
            format!(r#"{{{id}, "oneOf": [{{"required": ["id"]}}, {{"not": {{}}}}]}}"#),
            format!("{{{id}}}"),
        ),
        (
            format!(r#"{{{id}, "allOf": [{{"if": {{}}, "then": {{"required": ["id"]}}}}]}}"#),
            format!("{{{id}}}"),
        ),
    ] {
        for target in ["python", "go"] {
            let [composed, plain] = [&composed, &plain].map(|schema| {
                let types = types(target, schema);
                types.split("\nTOOLS").next().unwrap().to_string()
            });
            assert_eq!(composed, plain, "{target}");
        }
    }
}

#[test]
fn a_reference_is_the_place_it_points_at_however_it_is_spelled() {
    for (key, spelled, plain) in [
        ("a~b", "#/$defs/a~b", "#/$defs/a~0b"),
        ("a%bz", "#/$defs/a%bz", "#/$defs/a%25bz"),
        ("a%41", "#/$defs/a%25%34%31", "#/$defs/a%2541"),
        ("é", "#/$defs/%C3%A9", "#/$defs/é"),
    ] {
        let types = |reference: &str| {
            types(
                "typescript",
                &format!(
                    r#"{{"type": "object", "properties": {{"p": {{"$ref": "{reference}"}}}}, "$defs": {{"{key}": {{"type": "object", "properties": {{"own": {{"$ref": "{plain}"}}}}}}}}}}"#
                ),
            )
        };
        assert_eq!(types(spelled), types(plain), "{spelled}");
    }
}

#[test]
fn a_value_a_reference_names_is_declared_once_under_the_name_of_its_place() {
    let value = r#"{"anyOf": [{"type": "string"}, {"type": "number"}]}"#;
    for (schema, names) in [
        (
            format!(
                r##"{{"type": "object", "properties": {{"p": {value}, "q": {{"anyOf": [{{"$ref": "#/properties/%70"}}, {{"type": "null"}}]}}}}}}"##
            ),
            vec!["PropertiesP"],
        ),
        (
            format!(
                r##"{{"type": "object", "properties": {{"p": {{"$ref": "#/$defs/"}}, "q": {{"$ref": "#/$defs/"}}}}, "$defs": {{"": {value}}}}}"##
            ),
            vec!["Defs"],
        ),
        (
            format!(
                r##"{{"type": "object", "additionalProperties": {value}, "$defs": {{"X": {{"type": "array", "items": {{"$ref": "#"}}}}}}}}"##
            ),
            vec!["Value", "X"],
        ),
    ] {
        let types = types("typescript", &schema);
        assert_eq!(declared(&types, TYPESCRIPT_INPUT), names, "{schema}");
        assert_eq!(types.matches("(string | number)").count(), 1, "{schema}");
    }
}

#[test]
fn a_single_member_around_a_referenced_value_is_that_value() {
    for (schema, names) in [
        (
            r##"{"type": "object", "anyOf": [{"type": "object", "properties": {"own": {"$ref": "#/anyOf/0"}, "up": {"$ref": "#"}}}]}"##,
            ["AnyOf0"],
        ),
        (
            r##"{"type": "object", "properties": {"p": {"anyOf": [{"type": "object", "properties": {"own": {"$ref": "#/properties/p/anyOf/0"}}}]}, "r": {"$ref": "#/properties/p"}}}"##,
            ["PropertiesPAnyOf0"],
        ),
    ] {
        let types = types("typescript", schema);
        assert_eq!(declared(&types, TYPESCRIPT_INPUT), names, "{schema}");
    }
}

#[test]
fn recursive_types_are_declared_in_the_order_of_their_places() {
    let own = |field: &str, place: &str| {
        format!(
            r#"{{"type": "object", "properties": {{"{field}": {{}}, "own": {{"$ref": "{place}"}}}}}}"#
        )
    };
    let types = types(
        "typescript",
        &format!(
            r##"{{"type": "object", "properties": {{"a": {{"$ref": "#/properties/%7A"}}, "y": {}, "z": {}}}}}"##,
            own("k", "#/properties/y"),
            own("m", "#/properties/z")
        ),
    );
    assert_eq!(
        declared(&types, TYPESCRIPT_INPUT),
        ["PropertiesY", "PropertiesZ"]
    );
}

#[test]
fn a_definition_never_takes_the_name_of_an_export() {
    let types = types(
        "typescript",
        r##"{"type": "object", "properties": {"a": {"$ref": "#/$defs/Types"}}, "$defs": {"Types": {"type": "object", "properties": {"a": {"$ref": "#/$defs/Types"}}}}}"##,
    );
    assert_eq!(declared(&types, TYPESCRIPT_INPUT), ["Types2"]);
}

fn declared_types(tools: &[String]) -> BTreeMap<String, String> {
    let tools = format!("[{}]", tools.join(","));
    files(&generate("typescript", "notebooks", &tools))["index.d.mts"]
        .lines()
        .filter_map(|line| {
            let (name, _) = line.strip_prefix("export type ")?.split_once(" = ")?;
            Some((name.to_string(), line.to_string()))
        })
        .collect()
}

#[test]
fn shared_type_names_do_not_depend_on_other_tools() {
    let problem = r#""Problem":{"type":"object","required":["title"],"properties":{"title":{"type":"string"},"detail":{"type":"string"}}}"#;
    let params = r#""NotebookParams":{"type":"object","required":["path"],"properties":{"path":{"type":"string"}}}"#;
    let headers = r#""headers":{"type":"object","properties":{"if-match":{"type":"string"}}}"#;
    let reply = |body: &str, definitions: &[&str]| {
        format!(
            r##"{{"anyOf":[{{"type":"object","required":["status","body"],"properties":{{"status":{{"const":200}},"body":{body}}}}},{{"type":"object","required":["status","body"],"properties":{{"status":{{"type":"integer","minimum":400}},"body":{{"$ref":"#/$defs/Problem"}}}}}}],"$defs":{{{}}}}}"##,
            [definitions, &[problem]].concat().join(",")
        )
    };
    let mutation = |body: bool| {
        let mut properties = vec![r##""params":{"$ref":"#/$defs/NotebookParams"}"##, headers];
        let mut definitions = vec![params];
        if body {
            properties.push(r##""body":{"$ref":"#/$defs/SaveRequest"}"##);
            definitions.push(r#""SaveRequest":{"type":"object","required":["content"],"properties":{"content":{"type":"string"}}}"#);
        }
        format!(
            r#"{{"type":"object","additionalProperties":false,"properties":{{{}}},"$defs":{{{}}}}}"#,
            properties.join(","),
            definitions.join(",")
        )
    };
    let notebook = r#""Notebook":{"type":"object","properties":{"path":{"type":"string"}}}"#;
    let tool = |name: &str, input: &str, output: &str| {
        format!(r#"{{"name":"{name}","inputSchema":{input},"outputSchema":{output}}}"#)
    };
    let create = r##"{"type":"object","properties":{"body":{"$ref":"#/$defs/CreateRequest"}},"$defs":{"CreateRequest":{"type":"object","properties":{"name":{"type":"string"}}}}}"##;
    let saved = reply(r##"{"$ref":"#/$defs/Notebook"}"##, &[notebook]);
    let tools = vec![
        tool("notebook_create", create, &reply(r#"{"type":"null"}"#, &[])),
        tool(
            "notebook_delete",
            &mutation(false),
            &reply(r#"{"type":"null"}"#, &[]),
        ),
        tool("notebook_save", &mutation(true), &saved),
        tool("notebook_save_as", &mutation(true), &saved),
    ];
    let before = declared_types(&tools);
    for name in ["InputCreateRequest", "InputSaveRequest", "OutputProblem"] {
        assert!(
            before.contains_key(name),
            "{name} is not declared: {:?}",
            before.keys()
        );
    }
    let earlier = tool("autosave", &mutation(true), &saved);
    let after = declared_types(&[[earlier].as_slice(), &tools].concat());
    for (name, declaration) in &before {
        assert_eq!(
            after.get(name),
            Some(declaration),
            "adding a tool changed {name}"
        );
    }
}

#[test]
fn min_items_counts_the_json_integer_however_it_is_written() {
    let types = |min_items: &str| {
        let tuple = r#""type": "array", "prefixItems": [{}, {}, {}]"#;
        let schema = format!(r#"{{{tuple}, "minItems": {min_items}}}"#);
        types("typescript", &property(&schema))
    };
    let integers = ["0", "2", "3"].map(types);
    assert!(integers[0] != integers[1] && integers[1] != integers[2]);
    for (written, integer) in [
        ("2.0", 1),
        ("20e-1", 1),
        ("0.2E+1", 1),
        ("2.5", 0),
        ("-1", 0),
        ("1e19", 2),
        ("10000000000000000000", 2),
    ] {
        assert_eq!(types(written), integers[integer], "{written}");
    }
}
