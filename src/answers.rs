use std::collections::BTreeMap;

use crate::json::{Reader, Value, quoted};
use crate::{answer, wire};

fn run(request: &str) -> Result<String, String> {
    wire::request(request.as_bytes())
        .and_then(answer)
        .map_err(|refusal| refusal.0)
}

pub fn read(text: &str) -> Value {
    let mut reader = Reader::new(text.as_bytes());
    let value = reader.value().unwrap();
    reader.end().unwrap();
    value
}

pub fn files(request: &str) -> BTreeMap<String, String> {
    let answer = run(request).unwrap_or_else(|refusal| panic!("refused: {refusal}"));
    let Value::Object(files) = &mut read(&answer) else {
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

pub fn generate(members: &str) -> String {
    format!(
        r#"{{"generate": {{"target": "node", "identity": {{"name": "a", "version": "1"}}, "app": "a"{members}}}}}"#
    )
}

fn input(target: &str, schema: &str) -> String {
    generate(&format!(
        r#", "target": "{target}", "contracts": {{"x": {{"tools": [{{"name": "t", "inputSchema": {schema}}}]}}}}"#
    ))
}

fn typescript(schema: &str) -> String {
    files(&input("node", schema)).remove("index.d.mts").unwrap()
}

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
fn generate_refuses_requests_that_break_its_rules() {
    assert!(run(&generate("")).is_ok());
    for (rule, members) in [
        ("app-newline", r#", "app": "marker\nimport os""#.to_string()),
        ("app-line-separator", r#", "app": "marker\u2028import os""#.into()),
        ("app-blank", r#", "app": " \u3000 ""#.into()),
        ("binding-empty", r#", "contracts": {"": {"tools": []}}"#.into()),
        ("contract-null", r#", "contracts": {"x": null}"#.into()),
        ("bad-target", r#", "target": "wasm""#.into()),
        ("identity-empty", r#", "identity": {"name": "", "version": "1"}"#.into()),
        ("identity-version-empty", r#", "identity": {"name": "a", "version": ""}"#.into()),
        ("own-tools-without-own", r#", "own_tools": {"tools": []}"#.into()),
        ("own-tools-for-browser", r#", "target": "browser", "own": "self", "own_tools": {"tools": []}"#.into()),
        ("own-app-also-dependency", r#", "own": "x", "own_tools": {"tools": []}, "contracts": {"x": {"tools": []}}"#.into()),
        ("duplicate-tool", r#", "contracts": {"x": {"tools": [{"name":"read", "inputSchema":{"type":"object"}}, {"name":"read", "inputSchema":{"type":"object"}}]}}"#.into()),
        ("output-null", r#", "contracts": {"x": {"tools": [{"name":"read", "inputSchema":{"type":"object"}, "outputSchema":null}]}}"#.into()),
        ("event-input-untyped", r#", "contracts": {"x": {"tools": [], "events": [{"name":"e", "inputSchema":{"properties":{}}, "payloadSchema":{}}]}}"#.into()),
        ("duplicate-event", r#", "contracts": {"x": {"tools": [], "events": [{"name":"e", "inputSchema":{"type":"object"}, "payloadSchema":{}}, {"name":"e", "inputSchema":{"type":"object"}, "payloadSchema":{}}]}}"#.into()),
        ("resource-output-missing", r#", "contracts": {"x": {"tools": [], "resources": [{"uri":"r://a"}]}}"#.into()),
        ("duplicate-resource", r#", "contracts": {"x": {"tools": [], "resources": [{"uri":"r://a", "outputSchema":{}}, {"uri":"r://a", "outputSchema":{}}]}}"#.into()),
        ("unresolved-ref", r##", "contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"$ref": "#/nope"}}}}]}}"##.into()),
        ("external-ref-in-cycle", r##", "contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"$ref": "#/$defs/A"}}, "$defs": {"A": {"anyOf": [{"$ref": "/$defs/B"}]}, "B": {"$ref": "#/$defs/A"}}}}]}}"##.into()),
        ("schema-number", r#", "contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": 5}}}]}}"#.into()),
        ("schema-too-deep-in-a-type-list", format!(r#", "contracts": {{"x": {{"tools": [{{"name": "t", "inputSchema": {{"type": "object", "properties": {{"p": {}}}}}}}]}}}}"#, arrays(127, r#"{"type": ["string"]}"#))),
        ("schema-too-deep-through-ref", format!(r##", "contracts": {{"x": {{"tools": [{{"name": "t", "inputSchema": {{"type": "object", "properties": {{"direct": {{"$ref": "#/$defs/D"}}, "nested": {}}}, "$defs": {{"D": {}}}}}}}]}}}}"##, arrays(70, r##"{"$ref": "#/$defs/D"}"##), arrays(70, "{}"))),
    ] {
        assert!(run(&generate(&members)).is_err(), "{rule} was accepted");
    }
}

#[test]
fn schemas_within_the_limits_generate() {
    let mut definitions = vec![
        r##""Tree": {"type": "object", "properties": {"children": {"type": "array", "items": {"$ref": "#/$defs/Tree"}}}}"##.to_string(),
    ];
    for i in 0..40 {
        let next = format!(r##"{{"$ref": "#/$defs/L{}"}}"##, (i + 1) % 40);
        let other = if i == 39 {
            r##"{"$ref": "#/$defs/Tree"}"##.to_string()
        } else {
            next.clone()
        };
        definitions.push(format!(
            r#""L{i}": {{"type": "object", "properties": {{"child": {next}, "other": {other}}}}}"#
        ));
    }
    let chain = format!(
        r##"{{"type": "object", "properties": {{"root": {{"$ref": "#/$defs/L0"}}}}, "$defs": {{{}}}}}"##,
        definitions.join(", ")
    );
    let deep = format!(
        r##"{{"type": "object", "properties": {{"a": {{"$ref": "#/$defs/Bridge"}}, "z": {}}}, "$defs": {{
            "Bridge": {{"type": "object", "properties": {{"node": {{"$ref": "#/$defs/Node"}}}}}},
            "Node": {{"type": "object", "properties": {{"next": {}}}}}}}}}"##,
        arrays(64, r##"{"$ref": "#/$defs/Bridge"}"##),
        arrays(64, r##"{"$ref": "#/$defs/Node"}"##)
    );
    for schema in [chain, deep] {
        if let Err(refusal) = run(&input("node", &schema)) {
            panic!("{refusal}");
        }
    }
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
    for (schema, target, file, text, count) in [
        (
            last_named_first,
            "node",
            "index.d.mts",
            r#""own"?: XInputB"#,
            LENGTH,
        ),
        (
            last_counted_first,
            "go",
            "types.go",
            "\ntype XInputB",
            LENGTH,
        ),
        (unions, "python", "__init__.py", "def prepare(", LENGTH + 2),
    ] {
        let found = files(&input(target, &schema))[file].matches(text).count();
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
        for (target, file, prefix) in [
            ("node", "index.d.mts", "export type XInput"),
            ("go", "types.go", "type XInput"),
        ] {
            let files = files(&input(target, &schema));
            assert_eq!(declared(&files[file], prefix), names, "{target} {schema}");
        }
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
    let files = files(&input("python", &schema));
    let arguments: Vec<&str> = files["__init__.py"]
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("def prepare(self, /, **arguments: ")
        })
        .collect();
    let takes = |name: &str| format!("_typing.Unpack[XInput{name}]) -> ToolCall: ...");
    assert_eq!(arguments, ["C", "B", "A"].map(takes));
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
        files(&input("python", &schema))
            .remove("__init__.py")
            .unwrap()
    };
    let (once, twice) = (python(&["p"]), python(&["p", "q"]));
    let written = |text: &str| text.matches(r#"{"x": "#).count();
    assert_eq!(written(&twice), written(&once));
    for line in [
        r#""clash": _typing.NotRequired[_builtins.object]"#,
        r#""none": _typing.NotRequired[_builtins.dict[_builtins.str, _builtins.object]]"#,
        r#""one": _typing.NotRequired[XInputD]"#,
        r#"XTInputOpen = _typing.TypedDict("XTInputOpen", {"m": "#,
        r#""f": _typing.NotRequired[XInputDF]"#,
    ] {
        assert!(twice.contains(line), "{line}");
    }
}

#[test]
fn python_declares_a_recursive_type_first_used_by_an_own_tool_it_does_not_list() {
    let schema = r##"{"type": "object", "properties": {"n": {"$ref": "#/$defs/Node"}}, "$defs": {"Node": {"type": "object", "properties": {"next": {"$ref": "#/$defs/Node"}}}}}"##;
    let files = files(&generate(&format!(
        r#", "target": "python", "own": "self", "own_tools": {{"tools": [{{"name": "a-first", "inputSchema": {schema}}}, {{"name": "second", "inputSchema": {schema}}}]}}"#
    )));
    let own = &files["_own.py"];
    assert!(own.contains(r#"SelfInputNode = _typing.TypedDict("SelfInputNode""#));
    assert!(!own.contains("a-first"));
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
        let request = format!(
            r#"{{"check_tools": [{{"name": {}, "inputSchema": {{"type": "object"}}}}]}}"#,
            quoted(&name)
        );
        assert_eq!(run(&request).is_ok(), valid, "{:.20?}", name);
    }
}

#[test]
fn parse_metadata_refuses_documents_outside_the_format() {
    let document = |members: &str| {
        format!(r#"{{"parse_metadata": {{"identity": {{"name": "a", "version": "1"}}{members}}}}}"#)
    };
    assert!(run(&document("")).is_ok());
    for (rule, members) in [
        ("unknown-member", r#", "extra": 1"#.to_string()),
        (
            "alias-empty",
            format!(r#", "requires": {{"": "sha256:{}"}}"#, "0a".repeat(32)),
        ),
        (
            "digest-uppercase",
            format!(r#", "requires": {{"x": "sha256:{}"}}"#, "0A".repeat(32)),
        ),
    ] {
        assert!(run(&document(&members)).is_err(), "{rule} was accepted");
    }
}

#[test]
fn changes_lists_each_way_the_published_document_breaks_callers() {
    const INPUT: &str = r#"{"type":"object","properties":{"id":{"type":["string","null"],"enum":["a","b",null]},"value":{"anyOf":[{"type":"string","description":"old"},{"type":"number"}]}},"dependentSchemas":{"id":{"properties":{"value":{"description":"old","type":"string"}}}},"not":{"properties":{"blocked":{"type":"boolean","title":"old"}}}}"#;
    const EQUIVALENT: &str = r#"{"type":"object","properties":{"id":{"type":["null","string"],"enum":[null,"b","a"]},"value":{"anyOf":[{"description":"new","type":"string"},{"type":"number"}]}},"dependentSchemas":{"id":{"properties":{"value":{"type":"string","description":"new"}}}},"not":{"properties":{"blocked":{"title":"new","type":"boolean"}}}}"#;
    let get = format!(
        r#"{{"name": "get", "inputSchema": {INPUT}, "outputSchema": {{"type": "number"}}}}"#
    );
    let summary = r#"{"uri": "orders://summary", "outputSchema": {"type": "object"}}"#;
    let document = |version: &str, tools: &str, resources: &str| {
        format!(
            r#"{{"identity": {{"name": "example/orders", "version": "{version}"}}, "schema": {{"tools": [{tools}], "resources": [{resources}]}}}}"#
        )
    };
    let expected = document("1", &get, summary);
    for (published, want) in [
        (
            document(
                "1",
                &format!(
                    r#"{{"name": "get", "inputSchema": {EQUIVALENT}, "outputSchema": {{"type": "number"}}}}, {{"name": "new", "inputSchema": {INPUT}}}"#
                ),
                &format!(
                    r#"{summary}, {{"uri": "orders://new", "outputSchema": {{"type": "object"}}}}"#
                ),
            ),
            vec![],
        ),
        (
            document(
                "2",
                "",
                r#"{"uri": "orders://summary", "outputSchema": {"type": "array"}}"#,
            ),
            vec![
                "identity example/orders@1 expected, example/orders@2 published",
                "resource orders://summary contents changed",
                "tool get removed",
            ],
        ),
        (
            document(
                "1",
                r#"{"name": "get", "inputSchema": {"type": "object"}, "outputSchema": {"type": "number"}}"#,
                summary,
            ),
            vec!["tool get input changed"],
        ),
        (
            document(
                "1",
                &format!(r#"{{"name": "get", "inputSchema": {INPUT}}}"#),
                summary,
            ),
            vec!["tool get output changed"],
        ),
        (
            document("1", &get, ""),
            vec!["resource orders://summary removed"],
        ),
        ("null".into(), vec!["no published contract"]),
    ] {
        let answer = run(&format!(
            r#"{{"changes": {{"expected": {expected}, "published": {published}}}}}"#
        ))
        .unwrap();
        let Value::Array(lines) = &read(&answer) else {
            panic!("changes answered {answer}");
        };
        let mut got = lines
            .iter()
            .map(|line| match line {
                Value::String(line) => line.as_str(),
                _ => panic!("changes answered {answer}"),
            })
            .collect::<Vec<_>>();
        got.sort_unstable();
        assert_eq!(got, want, "{published}");
    }
}

#[test]
fn schemas_type_to_128_levels_and_compare_at_any_depth() {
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
        for target in ["node", "browser", "python", "go"] {
            let members =
                format!(r#", "target": "{target}", "contracts": {{"deep": {{"tools": {tools}}}}}"#);
            assert_eq!(
                run(&generate(&members)).is_ok(),
                typed,
                "{open} {target} {depth}"
            );
        }
        let checked = run(&format!(r#"{{"check_tools":{tools}}}"#));
        assert_eq!(checked, Ok(String::new()), "{open} {depth}");
        let contract = format!(r#"{{"tools":{tools}}}"#);
        let changed = contract.replace("string", "number");
        let same = run(&format!(r#"{{"same_contract":[{contract},{contract}]}}"#));
        assert_eq!(same, Ok("true".into()), "{open} {depth}");
        let different = run(&format!(r#"{{"same_contract":[{contract},{changed}]}}"#));
        assert_eq!(different, Ok("false".into()), "{open} {depth}");
        let expected =
            format!(r#"{{"identity":{{"name":"a","version":"1"}},"schema":{contract}}}"#);
        let published = expected.replace("string", "number");
        let listed = run(&format!(
            r#"{{"changes":{{"expected":{expected},"published":{published}}}}}"#
        ));
        assert_eq!(
            listed,
            Ok(r#"["tool nested input changed"]"#.into()),
            "{open} {depth}"
        );
    }
}

#[test]
fn a_type_list_is_the_union_of_the_types_it_names() {
    let types = |schema: &str| {
        typescript(&format!(
            r#"{{"type": "object", "properties": {{"p": {schema}}}}}"#
        ))
    };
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
fn a_reference_is_the_place_it_points_at_however_it_is_spelled() {
    for (key, spelled, plain) in [
        ("a~b", "#/$defs/a~b", "#/$defs/a~0b"),
        ("a%bz", "#/$defs/a%bz", "#/$defs/a%25bz"),
        ("a%41", "#/$defs/a%25%34%31", "#/$defs/a%2541"),
        ("é", "#/$defs/%C3%A9", "#/$defs/é"),
    ] {
        let types = |reference: &str| {
            typescript(&format!(
                r#"{{"type": "object", "properties": {{"p": {{"$ref": "{reference}"}}}}, "$defs": {{"{key}": {{"type": "object", "properties": {{"own": {{"$ref": "{plain}"}}}}}}}}}}"#
            ))
        };
        assert_eq!(types(spelled), types(plain), "{spelled}");
    }
}

fn declared<'t>(types: &'t str, prefix: &str) -> Vec<&'t str> {
    types
        .lines()
        .filter_map(|line| line.strip_prefix(prefix)?.split(' ').next())
        .collect()
}

const TYPESCRIPT: &str = "export type XInput";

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
        let types = typescript(&schema);
        assert_eq!(declared(&types, TYPESCRIPT), names, "{schema}");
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
        assert_eq!(declared(&typescript(schema), TYPESCRIPT), names, "{schema}");
    }
}

#[test]
fn recursive_types_are_declared_in_the_order_of_their_places() {
    let own = |field: &str, place: &str| {
        format!(
            r#"{{"type": "object", "properties": {{"{field}": {{}}, "own": {{"$ref": "{place}"}}}}}}"#
        )
    };
    let types = typescript(&format!(
        r##"{{"type": "object", "properties": {{"a": {{"$ref": "#/properties/%7A"}}, "y": {}, "z": {}}}}}"##,
        own("k", "#/properties/y"),
        own("m", "#/properties/z")
    ));
    assert_eq!(declared(&types, TYPESCRIPT), ["PropertiesY", "PropertiesZ"]);
}

#[test]
fn each_target_generates_its_files_and_each_starts_with_the_marker() {
    let own = r#", "own_tools": {"tools": [{"name": "run", "inputSchema": {"type": "object"}}]}"#;
    for (target, own_tools, names, comment) in [
        ("node", own, ["index.d.mts", "index.mjs"], "//"),
        ("browser", "", ["index.d.mts", "index.mjs"], "//"),
        ("python", own, ["__init__.py", "_own.py"], "#"),
        ("go", "", ["clients.go", "types.go"], "//"),
    ] {
        let files = files(&generate(&format!(
            r#", "target": "{target}", "own": "self"{own_tools}"#
        )));
        assert_eq!(files.keys().collect::<Vec<_>>(), names, "{target}");
        for (name, text) in files {
            let header = format!("{comment} holon-generated-apps-v1 app=a\n");
            assert!(
                text.starts_with(&header),
                "{target} {name} does not start with {header:?}"
            );
        }
    }
}

fn declared_types(tools: &[String]) -> BTreeMap<String, String> {
    let files = files(&generate(&format!(
        r#", "contracts": {{"notebooks": {{"tools": [{}]}}}}"#,
        tools.join(",")
    )));
    files["index.d.mts"]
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
    for name in [
        "NotebooksInputCreateRequest",
        "NotebooksInputSaveRequest",
        "NotebooksOutputProblem",
    ] {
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
fn a_listed_tool_takes_the_last_type_member_in_any_case() {
    for (input, refused) in [
        (r#"{"Type":"object"}"#, false),
        (r#"{"TYPE":"string","type":"object"}"#, false),
        (r#"{"type":"object","TYPE":"string"}"#, true),
        (r#"{"type":"object","tYpE":null}"#, true),
        (r#"{"types":"object"}"#, true),
        (r#"[{"type":"object"}]"#, true),
    ] {
        let request = format!(r#"{{"check_tools":[{{"name":"t","inputSchema":{input}}}]}}"#);
        assert_eq!(run(&request).is_err(), refused, "{input}");
    }
}

#[test]
fn min_items_counts_the_json_integer_however_it_is_written() {
    let declarations = |min_items: &str| {
        let members = format!(
            r#", "contracts": {{"x": {{"tools": [{{"name": "t", "inputSchema": {{"type": "object", "properties": {{"list": {{"type": "array", "prefixItems": [{{"type": "string"}}, {{"type": "string"}}, {{"type": "string"}}], "minItems": {min_items}}}}}}}}}]}}}}"#
        );
        files(&generate(&members)).remove("index.d.mts").unwrap()
    };
    let integers = ["0", "2", "3"].map(declarations);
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
        assert_eq!(declarations(written), integers[integer], "{written}");
    }
}
