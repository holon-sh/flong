use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::{TARGETS, files, generate, named, quoted, run};

fn check(tools: &str) -> String {
    format!(r#"{{"check": {tools}}}"#)
}

fn property(schema: &str) -> String {
    format!(r#"{{"type": "object", "properties": {{"p": {schema}}}}}"#)
}

fn tool(input: &str) -> String {
    format!(r#"[{{"name": "t", "inputSchema": {input}}}]"#)
}

fn input(target: &str, schema: &str) -> String {
    generate(target, "x", &tool(schema))
}

fn types(target: &str, schema: &str) -> String {
    let file = match target {
        "typescript" => "index.d.mts",
        "python" => "__init__.py",
        _ => "types.go",
    };
    files(&input(target, schema)).remove(file).unwrap()
}

fn declared<'t>(types: &'t str, prefix: &str) -> BTreeSet<&'t str> {
    types
        .lines()
        .filter_map(|line| line.strip_prefix(prefix)?.split([' ', ':']).next())
        .collect()
}

const TYPESCRIPT_INPUT: &str = "export type Input";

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
            "reserved that is one name",
            generate("go", "x", r#"[], "reserved": "tools""#),
        ),
        (
            "structured that is not a boolean",
            generate("go", "x", r#"[], "structured": null"#),
        ),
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
            "output null",
            generate(
                "go",
                "x",
                r#"[{"name": "read", "inputSchema": {"type": "object"}, "outputSchema": null}]"#,
            ),
        ),
        ("input of a null type", check(&tool(r#"{"type": null}"#))),
        (
            "input that is an array",
            check(&tool(r#"[{"type": "object"}]"#)),
        ),
        ("schema number", property("5")),
        ("leading zeros", property(r#"{"const": -007}"#)),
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
    let not_utf8 = b"{\"check\": [{\"name\": \"\xe9\", \"inputSchema\": {}}]}";
    assert!(flong::run(not_utf8.to_vec()).is_err());
}

#[test]
fn generate_keeps_the_last_tool_of_a_name() {
    let [first, second] = ["first", "second"].map(|description| {
        format!(r#"{{"name": "t", "description": "{description}", "inputSchema": {{}}}}"#)
    });
    let generated = |tools: String| files(&generate("go", "x", &tools));
    let repeated = generated(format!("[{first}, {second}]"));
    assert_eq!(repeated, generated(format!("[{second}]")));
}

#[test]
fn a_reserved_name_changes_neither_typescript_nor_the_listed_tools() {
    let tools = r#"[{"name": "tasks", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "properties": {"done": {"type": "boolean"}}}}]"#;
    let reserving = format!(r#"{tools}, "reserved": ["tasks", "Tasks"]"#);
    let generated = |target, tools: &str| files(&generate(target, "x", tools));
    assert_eq!(
        generated("typescript", &reserving),
        generated("typescript", tools)
    );
    for (target, file, list) in [
        ("python", "__init__.py", "\nTOOLS: "),
        ("go", "client.go", "\nvar Tools = "),
    ] {
        let listed = |tools: &str| {
            let generated = generated(target, tools);
            let (_, listed) = generated[file].split_once(list).unwrap();
            listed.split("\n\n").next().map(String::from)
        };
        assert_eq!(listed(&reserving), listed(tools), "{target}");
    }
}

#[test]
fn a_reference_to_nothing_types_as_its_schema_without_it() {
    let types = |schema: &str| types("typescript", &property(schema));
    let referring = r##"{"$ref": "#/nope", "type": "object", "properties": {"far": {"$ref": "https://example.com/far"}, "next": {"$ref": "#/properties/p"}}}"##;
    let plain =
        r##"{"type": "object", "properties": {"far": {}, "next": {"$ref": "#/properties/p"}}}"##;
    assert_eq!(types(referring), types(plain));
}

#[test]
fn a_tool_is_read_as_tools_list_returns_it() {
    let trimmed = r#"{"name": "read", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}, "annotations": {"readOnlyHint": true}"#;
    let listed = format!(
        r#"{trimmed}, "title": "Read", "icons": [{{"src": "https://example.com/i.png"}}], "_meta": {{"a": [1, {{"b": null}}]}}, "execution": {{"taskSupport": "optional"}}, "unspecified": "x"}}"#
    );
    let listed = format!("[{listed}]");
    assert_eq!(run(&check(&listed)), Ok("[]".into()));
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
fn check_answers_each_quality_rule_a_tool_breaks_without_refusing() {
    let answered = r#""outputSchema": {"type": "object"}, "annotations": {"readOnlyHint": true}"#;
    let spec = "https://modelcontextprotocol.io/specification/2025-11-25";
    let hints = "declares no readOnlyHint, destructiveHint, idempotentHint or openWorldHint";
    for (rule, tools, section, findings) in [
        (
            "none",
            format!(
                r#"[{{"name": "get_order", "description": "Get an order", "inputSchema": {{"properties": {{"orderId": {{"type": "string", "description": "The order"}}}}}}, {answered}}},
                {{"name": "list_orders", "description": "List orders", "inputSchema": {{"type": "object"}}, "outputSchema": {{"type": "object"}}, "annotations": {{"destructiveHint": false}}}}]"#
            ),
            "",
            vec![],
        ),
        (
            "parameter-description",
            format!(
                r#"[{{"name": "get_order", "inputSchema": {{"properties": {{"orderId": {{"type": "string"}}, "status": {{"description": " "}}, "note": {{"description": "A note"}}, "any": true, "x\ny": {{}}}}}}, {answered}}}]"#
            ),
            "schema#tool-inputschema",
            vec![
                ("get_order", "parameter any has no description"),
                ("get_order", "parameter orderId has no description"),
                ("get_order", "parameter status has no description"),
                ("get_order", "parameter x y has no description"),
            ],
        ),
        (
            "output-schema",
            r#"[{"name": "a", "inputSchema": {}, "annotations": {"readOnlyHint": false}},
                {"name": "b", "inputSchema": {}, "outputSchema": {}, "annotations": {"readOnlyHint": false}}]"#.into(),
            "schema#tool-outputschema",
            vec![("a", "has no outputSchema")],
        ),
        (
            "behavior-hints",
            r#"[{"name": "a", "inputSchema": {}, "outputSchema": {}},
                {"name": "b", "inputSchema": {}, "outputSchema": {}, "annotations": {"title": "B"}},
                {"name": "c", "inputSchema": {}, "outputSchema": {}, "annotations": {"readOnlyHint": "yes"}},
                {"name": "d", "inputSchema": {}, "outputSchema": {}, "annotations": {"openWorldHint": false}},
                {"name": "e", "inputSchema": {}, "outputSchema": {}, "annotations": {"readOnlyHint": true, "readOnlyHint": "yes"}},
                {"name": "f", "inputSchema": {}, "outputSchema": {}, "annotations": {"readOnlyHint": "yes", "readOnlyHint": true}},
                {"name": "g", "inputSchema": {}, "outputSchema": {}, "annotations": {"readOnlyHint": true, "destructiveHint": true}},
                {"name": "h", "inputSchema": {}, "outputSchema": {}, "annotations": {"readOnlyHint": true, "idempotentHint": false}},
                {"name": "i", "inputSchema": {}, "outputSchema": {}, "annotations": {"readOnlyHint": true, "destructiveHint": true, "idempotentHint": false}},
                {"name": "j", "inputSchema": {}, "outputSchema": {}, "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true}}]"#.into(),
            "schema#toolannotations",
            vec![
                ("a", hints),
                ("b", hints),
                ("c", hints),
                ("e", hints),
                ("g", "declares readOnlyHint true and destructiveHint true"),
                ("h", "declares readOnlyHint true and idempotentHint false"),
                ("i", "declares readOnlyHint true and destructiveHint true"),
                ("i", "declares readOnlyHint true and idempotentHint false"),
            ],
        ),
        (
            "distinct-description",
            format!(
                r#"[{{"name": "a", "description": "Get an order", "inputSchema": {{}}, {answered}}},
                {{"name": "b", "description": "  Get an order\n", "inputSchema": {{}}, {answered}}},
                {{"name": "c", "description": "Get an Order", "inputSchema": {{}}, {answered}}},
                {{"name": "d", "description": "", "inputSchema": {{}}, {answered}}},
                {{"name": "e", "description": " ", "inputSchema": {{}}, {answered}}},
                {{"name": "f", "inputSchema": {{}}, {answered}}}]"#
            ),
            "schema#tool-description",
            vec![("b", "has the same description as a")],
        ),
        (
            "distinct-name",
            format!(
                r#"[{{"name": "a", "inputSchema": {{}}, {answered}}}, {{"name": "a", "inputSchema": {{}}, {answered}}}]"#
            ),
            "server/tools#tool-names",
            vec![("a", "is listed more than once")],
        ),
        (
            "resolved-reference",
            format!(
                r##"[{{"name": "a", "inputSchema": {{"$defs": {{"A": {{"$ref": "#/$defs/B"}}, "C": {{"$id": "c", "$ref": "#/$defs/D", "$defs": {{"D": {{}}}}}}, "E": {{"$id": "e", "$ref": "#F", "$defs": {{"G": {{"$anchor": "F"}}}}}}, "EF": {{}}}}}}, {answered}}}]"##
            ),
            "schema#tool-inputschema",
            vec![
                ("a", "inputSchema refers to #/$defs/B, which it does not define"),
                ("a", "inputSchema refers to #F, which flong cannot resolve"),
            ],
        ),
        (
            "resolved-reference",
            r##"[{"name": "a", "inputSchema": {}, "outputSchema": {"items": {"$ref": "#/$defs/B"}}, "annotations": {"readOnlyHint": true}}]"##.into(),
            "schema#tool-outputschema",
            vec![("a", "outputSchema refers to #/$defs/B, which it does not define")],
        ),
    ] {
        let findings: Vec<String> = findings
            .iter()
            .map(|(tool, missing)| {
                let message = format!("{tool}: {missing}");
                format!(r#"{{"message":"{message}","rule":"{rule}","spec":"{spec}/{section}","tool":"{tool}"}}"#)
            })
            .collect();
        let findings = format!("[{}]", findings.join(","));
        assert_eq!(run(&check(&tools)), Ok(findings), "{rule}");
    }
}

#[test]
fn check_and_generate_agree_on_input_schema_type() {
    let typed = input("go", r#"{"type": "object"}"#);
    assert_eq!(files(&input("go", "{}")), files(&typed));
    for (schema, valid) in [
        (r#"{"Type": "object"}"#, true),
        (r#"{"type": "object", "TYPE": "string"}"#, true),
        (r#"{"type": "string", "type": "object"}"#, true),
        (r#"{"type": "object", "type": "string"}"#, false),
        (r#"{"type": "object", "type": null}"#, false),
    ] {
        let checked = run(&check(&tool(schema))).is_ok();
        let generated = run(&generate("go", "x", &tool(schema))).is_ok();
        assert_eq!((checked, generated), (valid, valid), "{schema}");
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
fn each_target_names_its_code_after_the_server_or_refuses_the_name() {
    for (target, names, comment, named) in [
        (
            "typescript",
            ["client.d.mts", "index.d.mts", "index.mjs"].as_slice(),
            "//",
            None,
        ),
        (
            "python",
            &["__init__.py", "__init__.pyi", "client.pyi"],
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
            // client.pyi names the class only to document its tools.
            assert!(
                named.is_none_or(|named| file == "client.pyi" || text.contains(named)),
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
            let refused = run(&generate(target, name, "[]")).is_err();
            assert_eq!(refused, refusing.contains(&target), "{target} {name}");
        }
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
fn output_definitions_that_each_name_the_one_before_twice_do_not_double_the_work() {
    for (target, root, first, beside) in [
        ("python", r##""$ref": "#/$defs/D48""##, "false", ""),
        (
            "go",
            r##""properties": {"p": {"$ref": "#/$defs/D48"}}"##,
            r#"{"type": "string"}"#,
            r#", {"type": "integer"}"#,
        ),
    ] {
        let definitions: String = (0..48)
            .map(|i| {
                let one = format!(r##"{{"$ref": "#/$defs/D{i}"}}"##);
                format!(r#", "D{}": {{"anyOf": [{one}, {one}{beside}]}}"#, i + 1)
            })
            .collect();
        let output = format!(
            r##"{{"type": "object", {root}, "$defs": {{"D0": {{"anyOf": [{first}]}}{definitions}}}}}"##
        );
        let tools = format!(r#"[{{"name": "t", "inputSchema": {{}}, "outputSchema": {output}}}]"#);
        let (done, answer) = mpsc::channel();
        thread::spawn(move || done.send(run(&generate(target, "x", &tools))));
        let answer = answer.recv_timeout(Duration::from_secs(20));
        assert!(matches!(answer, Ok(Ok(_))), "{target}: {answer:?}");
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
    for (schema, target, prefix) in [
        (last_named_first, "typescript", "export type InputB"),
        (last_counted_first, "go", "type InputB"),
        (unions, "python", "InputB"),
    ] {
        let types = types(target, &schema);
        let declared = declared(&types, prefix);
        for i in 0..LENGTH {
            let name = format!("{i:04}");
            assert!(
                declared.contains(&*name),
                "{target} does not declare B{name}"
            );
        }
    }
}

#[test]
fn definitions_that_merge_the_one_before_do_not_double_what_is_generated() {
    let merging = |count: usize| {
        let definitions: Vec<String> = (0..count)
            .map(|i| {
                let merged = format!(r##"{{"allOf": [{{"$ref": "#/$defs/D{i}"}}, {{"type": "object", "properties": {{"z": {{}}}}}}]}}"##);
                format!(r#""D{}": {{"type": "object", "properties": {{"a": {merged}, "b": {merged}}}}}"#, i + 1)
            })
            .collect();
        let definitions = definitions.join(", ");
        format!(
            r##"{{"type": "object", "properties": {{"p": {{"$ref": "#/$defs/D{count}"}}}}, "$defs": {{"D0": {{"type": "object", "properties": {{"k": {{}}}}}}, {definitions}}}}}"##
        )
    };
    for target in TARGETS {
        let [once, twice] = [6, 12].map(|count| types(target, &merging(count)).len());
        assert!(twice < 3 * once, "{target} wrote {once}, then {twice}");
    }
}

#[test]
fn a_type_has_the_fields_of_every_base_its_bases_inherit() {
    const LEVELS: usize = 40;
    let field = |i: usize| format!(r#""k{i}": {{"type": "string"}}"#);
    let limited = |i: usize| format!(r#""limited": {{"type": "string", "maxLength": {i}}}"#);
    let own = |fields: &str| format!(r#"{{"type": "object", "properties": {{{fields}}}}}"#);
    let (mut inheriting, mut definitions) = (own(&field(0)), Vec::new());
    for i in 1..=LEVELS {
        definitions.push(format!(r#""D{i}": {inheriting}"#));
        let base = format!(r##"{{"$ref": "#/$defs/D{i}"}}"##);
        let extension = own(&format!("{}, {}", field(i), limited(i)));
        inheriting = format!(r#"{{"allOf": [{base}, {base}, {extension}]}}"#);
    }
    let definitions = definitions.join(", ");
    let declaration = |p: &str| {
        let schema = format!(
            r#"{{"type": "object", "properties": {{"p": {p}}}, "$defs": {{{definitions}}}}}"#
        );
        let types = types("python", &schema);
        let (_, declared) = types.split_once("class TInputP(").unwrap();
        declared.split_once("\n\nclass ").unwrap().0.to_string()
    };
    let fields = (0..=LEVELS).map(field).chain([limited(LEVELS)]);
    let listing = own(&fields.collect::<Vec<_>>().join(", "));
    assert_eq!(declaration(&inheriting), declaration(&listing));
}

#[test]
fn properties_share_a_declaration_only_when_their_types_are_the_same() {
    let tuple = |min: usize| {
        format!(r#"{{"type": "array", "prefixItems": [{{"type": "number"}}], "minItems": {min}}}"#)
    };
    for (p, q, names) in [
        ("{}", "{}", vec!["P"]),
        (r#"{"const": 1}"#, r#"{"const": 2}"#, vec![]),
        (
            r#"{"type": "string"}"#,
            r#"{"type": "string", "format": "date-time"}"#,
            vec![],
        ),
        (&tuple(0), &tuple(1), vec![]),
    ] {
        let (p, q) = (property(p), property(q));
        let schema = format!(r#"{{"type": "object", "properties": {{"p": {p}, "q": {q}}}}}"#);
        let types = types("typescript", &schema);
        let names = names.into_iter().collect();
        assert_eq!(declared(&types, TYPESCRIPT_INPUT), names, "{schema}");
    }
    let (p, q) = (property(r#"{"maximum": 1}"#), property(r#"{"maximum": 2}"#));
    let schema = format!(r#"{{"type": "object", "properties": {{"p": {p}, "q": {q}}}}}"#);
    let index = types("typescript", &schema);
    assert!(
        index.contains("/** @maximum 1 */") && index.contains("/** @maximum 2 */"),
        "{index}"
    );
}

#[test]
fn a_field_that_a_subclass_only_requires_has_the_type_its_base_gives_it() {
    let subclass = r#"{"type": "object", "properties": {"a": {}}, "required": ["id"]}"#;
    for (target, id, field) in [
        ("python", r#""string""#, "id: str"),
        ("go", r#""string""#, "ID string"),
        (
            "go",
            r#"["array", "null"]"#,
            r#"ID []json.RawMessage "json:\"id\" nil:\"null\"""#,
        ),
    ] {
        let base = format!(r#"{{"type": "object", "properties": {{"id": {{"type": {id}}}}}}}"#);
        for inherited in [[&base, subclass], [subclass, &base]] {
            let schema = property(&format!(r#"{{"allOf": [{}]}}"#, inherited.join(", ")));
            let types = types(target, &schema);
            assert!(types.contains(field), "{types}");
        }
    }
}

#[test]
fn go_uppercases_initialisms_in_identifiers() {
    let s = r#"{"type": "string"}"#;
    let shared = format!(r#"{{"type": "object", "properties": {{"http_2xx_status": {s}}}}}"#);
    let schema = format!(
        r##"{{"type": "object", "properties": {{
            "id": {s}, "ID": {s}, "id2s": {s}, "repo_ids": {s}, "repo_ids2": {s},
            "user_ids_2": {s}, "httpsUrl": {s}, "http2Status": {s},
            "http_2xx_status": {s}, "http2xx_status": {s}, "utf-8": {s},
            "utf8_2": {s}, "parseUtf82": {s}, "v2Api": {s},
            "first": {shared}, "second": {shared},
            "user": {{"$ref": "#/$defs/UserId"}}, "other": {{"$ref": "#/$defs/UserID"}}
        }}, "$defs": {{
            "UserId": {{"type": "object", "properties": {{"resourceUri": {s}}}}},
            "UserID": {{"type": "object", "properties": {{"name": {s}}}}}
        }}}}"##
    );
    let go = files(&generate(
        "go",
        "x",
        &format!(r#"[{{"name": "get_api_url", "inputSchema": {schema}}}]"#),
    ));
    assert!(go["client.go"].contains("func (c Client) GetAPIURL("));
    for expected in [
        "type GetAPIURLInputFirst = struct {",
        "type InputUserID = struct {",
        "type InputUserID2 = struct {",
        "\tResourceURI *string",
        "type GetAPIURLInput = struct {",
        "\tHTTP2Status   *string",
        "\tHTTP2xxStatus *string",
        "\tHTTPSURL      *string",
        "\tHttp2xxStatus *string",
        "\tID            *string",
        "\tID2           *string",
        "\tID2s          *string",
        "\tParseUTF82    *string",
        "\tRepoIDs       *string",
        "\tRepoIDs2      *string",
        "\tUTF8          *string",
        "\tUTF82         *string",
        "\tUserIDs2      *string",
        "\tV2API         *string",
    ] {
        assert!(
            go["types.go"].contains(expected),
            "missing {expected:?} in:\n{}",
            go["types.go"]
        );
    }
    let ts = types("typescript", &schema);
    assert!(
        ts.contains("export type InputUserId =") && ts.contains("export type InputHttp2xxStatus =")
    );
    let py = types("python", &schema);
    assert!(py.contains("class InputUserId(") && py.contains("class InputHttp2xxStatus("));
    let shape = |field: &str, kind: &str| {
        format!(r#"{{"type": "object", "properties": {{"{field}": {{"type": "{kind}"}}}}}}"#)
    };
    let colliding = format!(
        r#"{{"type": "object", "properties": {{
            "a1": {s1}, "a2": {s1}, "b1": {s2}, "b2": {s2}, "c1": {s3}, "c2": {s3}
        }}}}"#,
        s1 = shape("Item", "string"),
        s2 = shape("item", "integer"),
        s3 = shape("Item2", "boolean"),
    );
    let ts_colliding = types("typescript", &colliding);
    assert!(
        ts_colliding.contains("export type InputItem2 = { item?: number; };")
            && ts_colliding.contains("export type InputItem22 = { Item2?: boolean; };"),
        "{ts_colliding}"
    );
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
        assert!(checked.is_ok(), "{open} {depth}");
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
fn an_object_takes_the_keys_that_required_and_patterns_name() {
    for (named, listed) in [
        (
            r#"{"type": "object", "properties": {"a": {}}, "required": ["b"]}"#,
            r#"{"type": "object", "properties": {"a": {}, "b": {}}, "required": ["b"]}"#,
        ),
        (
            r#"{"type": "object", "properties": {"a": {}}, "patternProperties": {"^x-": {"$ref": "https://example.com/x"}}}"#,
            r#"{"type": "object", "properties": {"a": {}}, "additionalProperties": true}"#,
        ),
        (
            r#"{"type": "object", "properties": {"a": {}}, "patternProperties": {"^x-": false}, "additionalProperties": false}"#,
            r#"{"type": "object", "properties": {"a": {}}}"#,
        ),
        (
            r#"{"type": "object", "patternProperties": {"^x-": {"type": "string"}}, "additionalProperties": {"type": "null"}}"#,
            r#"{"type": "object", "additionalProperties": {"type": ["string", "null"]}}"#,
        ),
    ] {
        let types = |schema: &str| types("typescript", &property(schema));
        assert_eq!(types(named), types(listed), "{named}");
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
fn a_schema_is_all_that_its_keywords_say() {
    let schema = |p: &str| {
        let page = r#"{"type": "object", "properties": {"cursor": {"type": "string"}}}"#;
        let defs = format!(r#"{{"Maybe": {{"type": ["object", "null"]}}, "Page": {page}}}"#);
        format!(r#"{{"type": "object", "properties": {{"p": {p}}}, "$defs": {defs}}}"#)
    };
    for (together, all_of) in [
        (
            r##"{"$ref": "#/$defs/Maybe", "properties": {"q": {}}}"##,
            r#"{"anyOf": [{"allOf": [{"properties": {"q": {}}}, {"type": "object"}]}, {"type": "null"}]}"#,
        ),
        (
            r#"{"properties": {"q": {}}, "anyOf": [{"type": ["object", "null"]}, {"type": "string"}]}"#,
            r#"{"anyOf": [{"allOf": [{"properties": {"q": {}}}, {"type": "object"}]}, {"type": ["null", "string"]}]}"#,
        ),
        (
            r#"{"properties": {"q": {}}, "allOf": [{"const": "a"}, {"enum": ["a", "b"]}]}"#,
            r#"{"allOf": [{"const": "a"}, {"enum": ["a", "b"]}]}"#,
        ),
        (
            r##"{"$ref": "#/$defs/Page", "oneOf": [{"properties": {"a": {}}}, {"properties": {"b": {}}}]}"##,
            r##"{"allOf": [{"$ref": "#/$defs/Page"}, {"oneOf": [{"properties": {"a": {}}}, {"properties": {"b": {}}}]}]}"##,
        ),
        (
            r#"{"type": "array", "items": {"type": "string"}, "anyOf": [{"contains": {"const": "a"}}, {"contains": {"const": "b"}}]}"#,
            r#"{"type": "array", "items": {"type": "string"}}"#,
        ),
        (
            r##"{"allOf": [{"$ref": "#/$defs/Page"}, {"required": ["cursor"]}]}"##,
            r##"{"allOf": [{"$ref": "#/$defs/Page"}]}"##,
        ),
        (
            r#"{"properties": {"a": {}}, "if": {"properties": {"a": {"const": 1}}}, "then": {"required": ["b"]}}"#,
            r#"{"allOf": [{"properties": {"a": {}}}, {"properties": {"b": {}}}]}"#,
        ),
    ] {
        let types = |p: &str| types("typescript", &schema(p));
        assert_eq!(types(together), types(all_of), "{together}");
    }
}

#[test]
fn properties_beside_a_reference_join_the_fields_of_all_its_bases() {
    let types = |p: &str| {
        let base = r#"{"allOf": [{"properties": {"a": {}}}, {"properties": {"b": {}}}]}"#;
        let schema = format!(r#"{{"properties": {{"p": {p}}}, "$defs": {{"Base": {base}}}}}"#);
        types("go", &schema)
    };
    let extending = r##"{"$ref": "#/$defs/Base", "properties": {"q": {}}}"##;
    let listing = r#"{"properties": {"a": {}, "b": {}, "q": {}}}"#;
    assert_eq!(types(extending), types(listing));
}

#[test]
fn a_list_stands_for_the_lists_beside_it_only_if_it_takes_their_items() {
    let types = |p: &str| {
        let pages = r#"{"type": "array", "items": {"properties": {"cursor": {}}}}"#;
        let schema = format!(r#"{{"properties": {{"p": {p}}}, "$defs": {{"Pages": {pages}}}}}"#);
        files(&input("python", &schema)).remove("__init__.pyi")
    };
    let pages = r##"{"$ref": "#/$defs/Pages"}"##;
    let sizes = r#"{"type": "array", "items": {"properties": {"size": {}}}}"#;
    let names = r#"{"type": "array", "items": {"type": "string"}}"#;
    for (all_of, kept) in [
        (pages.to_string(), pages),
        (format!("{pages}, {sizes}"), "true"),
        (format!(r#"{{"type": "array"}}, {names}"#), names),
    ] {
        let schema = format!(r#"{{"allOf": [{all_of}]}}"#);
        assert_eq!(types(&schema), types(kept), "{schema}");
    }
}

#[test]
fn a_referenced_string_is_still_one_beside_another_schema_of_strings() {
    let reference = r##""$ref": "#/$defs/Text""##;
    for (target, file) in [("python", "__init__.pyi"), ("go", "types.go")] {
        let types = |beside: &str| {
            let schema = format!(
                r#"{{"properties": {{"p": {{{reference}{beside}}}}}, "$defs": {{"Text": {{"type": "string"}}}}}}"#
            );
            files(&input(target, &schema)).remove(file)
        };
        assert_eq!(types(r#", "anyOf": [{"type": "string"}]"#), types(""));
    }
}

#[test]
fn a_type_beside_alternatives_leaves_those_that_have_it() {
    for (beside, left) in [
        (
            r#"{"type": ["integer", "null"], "oneOf": [{"type": ["number", "string"]}, {"const": null}]}"#,
            r#"{"anyOf": [{"type": "integer"}, {"const": null}]}"#,
        ),
        (
            r#"{"type": "string", "anyOf": [{"properties": {"a": {}}}]}"#,
            r#"{"type": "string"}"#,
        ),
        (
            r#"{"type": "string", "anyOf": [{"type": "null"}]}"#,
            "false",
        ),
    ] {
        let types = |p: &str| {
            let schema = format!(r#"{{"properties": {{"p": {p}}}}}"#);
            files(&input("python", &schema)).remove("__init__.pyi")
        };
        assert_eq!(types(beside), types(left), "{beside}");
    }
}

#[test]
fn a_value_a_reference_names_is_declared_under_the_name_of_its_place() {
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
        (
            r##"{"type": "object", "properties": {"group/properties/node": {"type": "object", "properties": {"next": {"$ref": "#/properties/group~1properties~1node"}}}, "group": {"type": "object", "properties": {"node": {"type": "object", "properties": {"next": {"$ref": "#/properties/group/properties/node"}}}}}}}"##
                .to_string(),
            vec!["PropertiesGroup1properties1node", "PropertiesGroupPropertiesNode"],
        ),
    ] {
        let types = types("typescript", &schema);
        let names = names.into_iter().collect();
        assert_eq!(declared(&types, TYPESCRIPT_INPUT), names, "{schema}");
    }
}

#[test]
fn a_reference_in_a_subschema_with_an_id_resolves_there_and_then_from_the_root() {
    const NAME: &str = "a~/%41";
    const TOKEN: &str = "a~0~1%2541";
    let generated = |id: &str, own: &str| {
        let schema = format!(
            r##"{{"type": "object", "properties": {{"p": {{"$ref": "#/$defs/{TOKEN}"}}, "q": {{"$ref": "#/$defs/{TOKEN}/properties/value"}}}}, "$defs": {{
                "Value": {{"type": "string", "maxLength": 3}},
                "Currency": {{"type": "string"}},
                "{NAME}": {{{id} "type": "object", "properties": {{"value": {{"$ref": "#{own}/$defs/Value"}}, "change": {{"$ref": "#{own}"}}, "currency": {{"$ref": "#/$defs/Currency"}}}}, "$defs": {{"Value": {{"type": "integer", "maximum": 5}}}}}}}}}}"##
        );
        let mut files = files(&input("typescript", &schema));
        files.remove("index.mjs");
        files
    };
    assert_eq!(
        generated(r#""$id": "https://example.com/money","#, ""),
        generated("", &format!("/$defs/{TOKEN}"))
    );
}

#[test]
fn a_client_lists_a_subschema_with_an_id_as_the_server_does() {
    let schema = r##"{"type": "object", "$defs": {"Money": {"$id": "https://example.com/money", "$ref": "#/$defs/Value", "$defs": {"Value": {}}}}}"##;
    let client = &files(&input("go", schema))["client.go"];
    assert!(
        client.contains(r##"\"$ref\":\"#/$defs/Value\""##),
        "{client}"
    );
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
        let names = names.into_iter().collect();
        assert_eq!(declared(&types, TYPESCRIPT_INPUT), names, "{schema}");
    }
}

#[test]
fn a_recursive_definition_that_nothing_uses_generates() {
    for schema in [
        r##"{"type": "object", "$defs": {"B": {}}, "definitions": {"B": {"properties": {"c": {"$ref": "#/definitions/B"}}}}}"##,
        r##"{"type": "object", "properties": {"k": {}}, "anyOf": [{}, {"properties": {"c": {"$ref": "#/anyOf/1"}}}]}"##,
    ] {
        for target in TARGETS {
            assert_eq!(run(&input(target, schema)).err(), None, "{target} {schema}");
        }
    }
}

#[test]
fn a_definition_never_takes_the_name_of_an_export() {
    let types = types(
        "typescript",
        r##"{"type": "object", "properties": {"a": {"$ref": "#/$defs/Types"}}, "$defs": {"Types": {"type": "object", "properties": {"a": {"$ref": "#/$defs/Types"}}}}}"##,
    );
    assert_eq!(declared(&types, TYPESCRIPT_INPUT), ["Types2"].into());
}

#[test]
fn shared_type_names_do_not_depend_on_other_tools() {
    let tool = |name: &str, field: &str| {
        let schema = format!(
            r##"{{"type": "object", "properties": {{"{name}": {{"$ref": "#/$defs/Item"}}}}, "$defs": {{"Item": {{"type": "object", "properties": {{"{field}": {{}}}}}}}}}}"##
        );
        format!(r#"{{"name": "{name}", "inputSchema": {schema}, "outputSchema": {schema}}}"#)
    };
    let exports = |tools: &[String]| {
        let tools = format!("[{}]", tools.join(","));
        let index = &files(&generate("typescript", "x", &tools))["index.d.mts"];
        let types = index
            .lines()
            .filter(|line| line.starts_with("export type "));
        types.map(String::from).collect::<BTreeSet<_>>()
    };
    let (b, c) = (tool("b", "x"), tool("c", "y"));
    let before = exports(&[b.clone(), c.clone()]);
    assert_eq!(before.len(), 4, "{before:?}");
    assert_eq!(exports(&[tool("a", "y"), b, c]), before);
    // Two tools with one input share it, and its only field is an Item.
    for field in ["x", "y", "z"] {
        let tool = tool("p", field);
        let twin = tool.replacen(r#""name": "p""#, r#""name": "a""#, 1);
        let before = exports(std::slice::from_ref(&tool));
        let after = exports(&[twin, tool]);
        assert!(after.is_superset(&before), "{after:?}");
    }
}

#[test]
fn min_items_counts_the_json_integer_however_it_is_written() {
    let types = |min_items: &str| {
        let tuple = r#""type": "array", "prefixItems": [{}, {}, {}]"#;
        let schema = format!(r#"{{{tuple}, "minItems": {min_items}}}"#);
        let index = types("typescript", &property(&schema));
        let code = index
            .lines()
            .filter(|line| !line.trim_start().starts_with("/**"));
        code.collect::<Vec<_>>().join("\n")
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

#[test]
fn clients_document_descriptions_and_limits_their_types_cannot_show() {
    let tools = r##"[{"name": "t", "description": "Lists orders.\nNewest first.", "inputSchema": {"type": "object", "properties": {"after": {"anyOf": [{"type": "integer", "minimum": 0}, {"type": "null"}], "default": null, "description": "Cursor."}, "contact": {"anyOf": [{"type": "string", "minLength": 1}, {"type": "string", "minLength": 1, "format": "email"}]}, "limit": {"type": "integer", "maximum": 50, "description": "Page size."}, "page": {"type": "integer", "minimum": 0, "maximum": 9007199254740991}}}}, {"name": "u", "inputSchema": {"type": "object", "properties": {"codes": {"type": "array", "items": {"type": "string", "minLength": 1}, "maxItems": 3}, "currency": {"type": "string", "default": "EUR"}, "first": {"$ref": "#/$defs/Count"}, "glob": {"type": "string", "pattern": "^a*/b$"}, "second": {"$ref": "#/$defs/Count"}, "size": {"type": "string", "default": "10"}}, "$defs": {"Count": {"type": "integer", "exclusiveMinimum": 0}}}}, {"name": "v", "inputSchema": {"type": "object", "properties": {"outer": {"type": "object", "properties": {"n": {"type": "integer", "minimum": 1}}}}}}, {"name": "w", "inputSchema": {"type": "object", "properties": {"from": {"type": "string", "minLength": 3, "description": "Departure airport."}, "to": {"type": "string"}}}, "outputSchema": {"type": "object", "properties": {"total": {"type": "number", "minimum": 0, "description": "Sum."}}}}]"##;
    for (target, note) in [
        (
            "typescript",
            "   * @param input.after - Cursor. (default null, minimum 0)",
        ),
        ("python", "        after: Cursor. (default null, minimum 0)"),
        ("go", "//   - after: Cursor. (default null, minimum 0)"),
    ] {
        let text: String = files(&generate(target, "x", tools)).into_values().collect();
        assert!(text.contains("Newest first."), "{target}");
        assert!(text.lines().any(|line| line == note), "{target}: {note}");
    }
    let index = &files(&generate("typescript", "x", tools))["index.d.mts"];
    assert!(
        !index.contains("Newest") && !index.contains("Page size"),
        "{index}"
    );
    for entry in [
        "  /** Lists orders. */
  t: {
    /** @minimum 0 */
    after?: (number | null);
    /**
     * @minLength 1
     * @format email
     */
    contact?: (string | string);
    /** @maximum 50 */
    limit?: number;
    /** @minimum 0 */
    page?: number;
  };
",
        r#"  u: {
    /**
     * @maxItems 3
     * @items.minLength 1
     */
    codes?: Array<string>;
    /** @default EUR */
    currency?: string;
    first?: InputCount;
    /** @pattern ^a*\/b$ */
    glob?: string;
    second?: InputCount;
    /** @default "10" */
    size?: string;
  };
"#,
        "  v: {
    outer?: {
      /** @minimum 1 */
      n?: number;
    };
  };
",
    ] {
        assert!(index.contains(entry), "{index}");
    }
    let python = files(&generate("python", "x", tools));
    let (stub, client) = (&python["__init__.pyi"], &python["client.pyi"]);
    assert!(
        !stub.contains("Newest") && !stub.contains("Page size") && !stub.contains("Sum."),
        "{stub}"
    );
    for entry in [
        r#"class UInput(TypedDict):
    codes: NotRequired[list[str]]
    """maxItems 3, items.minLength 1"""

    currency: NotRequired[str]
    """default EUR"""

    first: NotRequired[InputCount]

    glob: NotRequired[str]
    """pattern ^a*/b$"""

    second: NotRequired[InputCount]

    size: NotRequired[str]
    """default "10\""""
"#,
        r#"WInput = TypedDict("WInput", {"from": NotRequired[str], "to": NotRequired[str]})
"""
Attributes:
    from: minLength 3
"""
"#,
        "class WOutput(TypedDict):\n    total: NotRequired[float]\n",
        r#"    async def t(self, /, **arguments: Unpack[TInput]) -> _CallToolResult:
        """Lists orders."""
"#,
    ] {
        assert!(stub.contains(entry), "{stub}");
    }
    for entry in [
        r#"    t = _Client.t
    """
    Lists orders.
    Newest first.

    Args:
"#,
        r#"    w = _Client.w
    """
    Args:
        from: Departure airport. (minLength 3)

    Returns:
        total: Sum. (minimum 0)
    """
"#,
    ] {
        assert!(client.contains(entry), "{client}");
    }
}

#[test]
fn a_file_argument_is_documented_without_the_members_of_its_schema() {
    let file = r#"{"type": "object", "x-mcp-file": {}, "description": "A PDF.", "properties": {"id": {"type": "string", "minLength": 1}}}"#;
    let tools = format!(r#"{}, "fileModule": "uploads""#, tool(&property(file)));
    for target in TARGETS {
        let text: String = files(&generate(target, "x", &tools))
            .into_values()
            .collect();
        assert!(text.contains("A PDF.") && !text.contains("p.id"), "{text}");
    }
}

#[test]
fn a_types_limits_are_written_where_it_is_declared() {
    let schema = r##"{"type": "object", "minProperties": 1, "properties": {"again": {"$ref": "#"}, "even": {"$ref": "#/$defs/Even"}, "filter": {"$ref": "#/$defs/Filter"}, "flight": {"$ref": "#/$defs/Flight"}}, "$defs": {
        "Count": {"type": "integer", "exclusiveMinimum": 0},
        "Even": {"$ref": "#/$defs/Count", "multipleOf": 2},
        "Filter": {"type": "object", "maxProperties": 2, "properties": {"q": {}}},
        "Flight": {"type": "object", "maxProperties": 3, "properties": {"from": {"minLength": 1}}}}}"##;
    for (target, file, declarations) in [
        (
            "typescript",
            "index.d.mts",
            "/** @minProperties 1 */
export type InputValue = {
  again?: InputValue;
  /** @multipleOf 2 */
  even?: InputCount;
  filter?: InputFilter;
  flight?: InputFlight;
};
/** @exclusiveMinimum 0 */
export type InputCount = number;
",
        ),
        (
            "python",
            "__init__.pyi",
            r#"InputCount: TypeAlias = int
"""exclusiveMinimum 0"""

class InputFilter(TypedDict):
    """maxProperties 2"""
    q: NotRequired[object]

InputFlight = TypedDict("InputFlight", {"from": NotRequired[object]})
"""
maxProperties 3
Attributes:
    from: minLength 1
"""

class InputValue(TypedDict):
    """minProperties 1"""
    again: NotRequired["InputValue"]

    even: NotRequired[InputCount]
    """multipleOf 2"""

    filter: NotRequired[InputFilter]

    flight: NotRequired[InputFlight]
"#,
        ),
    ] {
        let types = &files(&input(target, schema))[file];
        assert!(types.contains(declarations), "{types}");
    }
}

#[test]
fn a_field_keeps_its_type_where_the_limits_of_its_definitions_differ() {
    let object = |defs: &str| {
        format!(
            r##"{{"properties": {{"n": {{"type": ["array", "null"], "items": {{"$ref": "#/{defs}/Count"}}}}}}}}"##
        )
    };
    let schema = format!(
        r#"{{"allOf": [{}, {}], "definitions": {{"Count": {{"type": "integer", "minimum": 0}}}}, "$defs": {{"Count": {{"type": "integer", "minimum": 1}}}}}}"#,
        object("definitions"),
        object("$defs")
    );
    let types = &files(&input("python", &schema))["__init__.pyi"];
    let typed = r#"InputCount2: TypeAlias = int
"""minimum 1"""

class TInput(TypedDict):
    n: NotRequired[Union[list[InputCount2], None]]
"#;
    assert!(types.contains(typed), "{types}");
}

#[test]
fn clients_document_what_each_tools_hints_say_it_does() {
    // Only the hints a tool declares true are named: one it leaves out, or
    // gives as anything but a boolean, is not, whatever the spec's default.
    // Destructive and idempotent mean nothing of a read-only tool.
    let doc = |tags: &str| format!("  /**\n   * Reads an order.\n{tags}   */\n  t: ");
    for (annotations, entry) in [
        (
            r#", "annotations": {"readOnlyHint": true, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false}"#,
            doc("   * @readOnlyHint\n"),
        ),
        (
            r#", "annotations": {"readOnlyHint": "yes", "destructiveHint": false, "idempotentHint": true, "openWorldHint": true}"#,
            doc("   * @idempotentHint\n   * @openWorldHint\n"),
        ),
        (
            r#", "execution": {"taskSupport": "required"}"#,
            doc("   * @taskSupport required\n"),
        ),
    ] {
        let tools = format!(
            r#"[{{"name": "t", "description": "Reads an order.", "inputSchema": {{}}{annotations}}}]"#
        );
        let index = &files(&generate("typescript", "x", &tools))["index.d.mts"];
        assert!(index.contains(&entry), "{annotations}: {index}");
    }
}

#[test]
fn a_tool_whose_output_is_one_string_field_resolves_to_its_whole_result() {
    // Programs read a result through its content blocks before its declared
    // type, so a tool whose output is a single string field, however the
    // schema composes it, resolves to the whole result. Any other output
    // resolves to its structured content, as each does when the request asks.
    let text = r#"{"type": "string"}"#;
    for (content, rest, whole) in [
        (text, "", true),
        (r#"{"type": "string", "format": "date-time"}"#, "", true),
        (
            r##"{"$ref": "#/$defs/Text"}"##,
            r#", "$defs": {"Text": {"type": "string"}}"#,
            true,
        ),
        (
            text,
            r#", "allOf": [{"properties": {"content": {"type": "string", "minLength": 1}}}]"#,
            true,
        ),
        (
            text,
            r#", "allOf": [{"properties": {"content": {"type": "string", "format": "date-time"}}}]"#,
            true,
        ),
        (
            r#"{"type": "string", "format": "date-time", "allOf": [{"type": "string"}]}"#,
            "",
            true,
        ),
        (
            r#"{"allOf": [{"type": "string"}, {"allOf": [{"type": "string"}, {"type": "string", "format": "date-time"}]}]}"#,
            "",
            true,
        ),
        (
            text,
            r##", "$ref": "#/$defs/Text", "$defs": {"Text": {"properties": {"content": {"type": "string"}}, "required": ["content"]}}"##,
            true,
        ),
        (
            text,
            r#", "allOf": [{"properties": {"pages": {"type": "integer"}}}]"#,
            false,
        ),
        (
            text,
            r#", "additionalProperties": {"type": "integer"}"#,
            false,
        ),
        (r#"{"type": "integer"}"#, "", false),
    ] {
        let output =
            format!(r#"{{"type": "object", "properties": {{"content": {content}}}{rest}}}"#);
        let tools = format!(r#"[{{"name": "t", "inputSchema": {{}}, "outputSchema": {output}}}]"#);
        for (asks, whole) in [("", whole), (r#", "structured": true"#, false)] {
            let request = generate("typescript", "x", &format!("{tools}{asks}"));
            let index = &files(&request)["index.d.mts"];
            let resolves = index.contains("  t: ContentResult & { structuredContent: ");
            assert_eq!(resolves, whole, "{output}{asks}: {index}");
        }
    }
}

#[test]
fn go_names_each_string_of_a_type_that_allows_no_other() {
    let listed = r#"{"enum": ["in progress", "done", null]}"#;
    let strings = r#"{"enum": ["in progress", "done"]}"#;
    let text = r#"{"type": "string"}"#;
    let time_or_null = r#"{"type": ["string", "null"], "format": "date-time"}"#;
    let any_of = |one: &str, other: &str| format!(r#"{{"anyOf": [{one}, {other}]}}"#);
    let all_of = |one: &str, other: &str| format!(r#"{{"allOf": [{one}, {other}]}}"#);
    for (schema, typed) in [
        (listed.into(), "*TInputP"),
        (any_of(listed, r#"{"const": "late"}"#), "*TInputP"),
        (
            format!(r#"{{"items": {listed}, "type": "array"}}"#),
            "*[]*TInputPItem",
        ),
        (
            format!(r#"{{"additionalProperties": {listed}, "type": "object"}}"#),
            "*map[string]*TInputPValue",
        ),
        (all_of(text, strings), "*TInputP"),
        (all_of(time_or_null, strings), "*TInputP"),
        (all_of(strings, time_or_null), "*TInputP"),
        (any_of(listed, text), "*string"),
        (any_of(text, listed), "*string"),
        (any_of(listed, r#"{"type": "integer"}"#), "json.RawMessage"),
    ] {
        let go = types("go", &property(&schema));
        assert!(
            go.contains(&format!("\tP {typed} \"json:")),
            "{schema}:\n{go}"
        );
        let name = typed.trim_start_matches(|rune: char| rune != 'T');
        let named = format!("\nvar {name}_in__20_progress = {name}{{\"in progress\"}}\n");
        assert_eq!(go.contains(&named), !name.is_empty(), "{schema}:\n{go}");
    }
}

#[test]
fn go_gives_each_string_a_name_of_its_own() {
    let long = "a".repeat(8192);
    let mut texts = vec![
        format!("{long}b"),
        long,
        "+1".into(),
        "é".into(),
        "<".into(),
        "\n".into(),
    ];
    let mut ends = vec![String::new()];
    for _ in 0..=5 {
        let longer = ends
            .iter()
            .flat_map(|end| "a2d_-".chars().map(move |rune| format!("{end}{rune}")));
        let longer = longer.collect();
        texts.append(&mut std::mem::replace(&mut ends, longer));
    }
    let listed: Vec<String> = texts.iter().map(|text| quoted(text)).collect();
    let schema = property(&format!(r#"{{"enum": [{}]}}"#, listed.join(", ")));
    let listing = format!(r#"{{"name": "t", "inputSchema": {schema}}}"#);
    // Its input type is TInputPInput.
    let added = r#"{"name": "t_input_p", "inputSchema": {"type": "object"}}"#;
    let [alone, beside] = [format!("[{listing}]"), format!("[{listing}, {added}]")].map(|tools| {
        let go = files(&generate("go", "x", &tools))
            .remove("types.go")
            .unwrap();
        assert!(go.len() < 16 * tools.len(), "{} bytes", go.len());
        let named = go
            .lines()
            .filter_map(|line| line.strip_prefix("var ")?.split_once(" = "));
        BTreeMap::from_iter(named.map(|(name, value)| (name.to_string(), value.to_string())))
    });
    assert_eq!(alone.len(), texts.len());
    for name in ["2_a", "a__2d_", "__e9_", "__3c_", "__a_"] {
        assert!(alone.contains_key(&format!("TInputP_{name}")), "{name}");
    }
    assert_eq!(alone, beside);
}

#[test]
fn go_maps_integers_numbers_and_optional_nullable_fields_to_plain_types() {
    let dt = r#"{"type": "string", "format": "date-time"}"#;
    let schema = format!(
        r##"{{"type": "object", "$defs": {{
            "Stamp": {{"allOf": [{dt}, {{"properties": {{"next": {{"$ref": "#/$defs/Stamp"}}}}}}]}}
        }}, "properties": {{
            "at": {dt}, "since": {dt},
            "deletedAt": {{"type": ["string", "null"], "format": "date-time"}},
            "composed": {{"type": "string", "format": "date-time", "allOf": [{{"type": "string"}}]}},
            "intersected": {{"allOf": [{{"type": "string"}}, {dt}]}},
            "intersectedRev": {{"allOf": [{dt}, {{"type": "string"}}]}},
            "stamp": {{"$ref": "#/$defs/Stamp"}},
            "day": {{"type": "string", "format": "date"}},
            "textOrTime": {{"anyOf": [{dt}, {{"type": "string"}}]}},
            "nowOrTime": {{"anyOf": [{{"const": "now"}}, {dt}]}},
            "count": {{"type": "integer"}}, "total": {{"type": "number"}},
            "note": {{"anyOf": [{{"type": "string"}}, {{"type": "null"}}]}},
            "kept": {{"type": ["string", "null"]}},
            "intConst": {{"const": 9223372036854775807}}, "minIntConst": {{"const": -9223372036854775808}},
            "negZeroConst": {{"const": -0}}, "floatConst": {{"const": 1.0}}, "expConst": {{"const": 1e2}},
            "intEnum": {{"enum": [1, -2, 3]}}, "mixedEnum": {{"enum": [1, 2.5]}},
            "numOrInt": {{"type": ["number", "integer"]}}
        }}, "required": ["at", "composed", "deletedAt", "day", "intersected", "intersectedRev", "stamp", "textOrTime", "nowOrTime", "count", "total", "kept", "intConst", "minIntConst", "negZeroConst", "floatConst", "expConst", "intEnum", "mixedEnum", "numOrInt"]}}"##
    );
    assert_eq!(
        types("go", &schema),
        r#"// Code generated by flong. DO NOT EDIT.

package x

import "time"

type InputStamp = time.Time

type TInput = struct {
	At             time.Time  "json:\"at\""
	Composed       time.Time  "json:\"composed\""
	Count          int64      "json:\"count\""
	Day            string     "json:\"day\""
	DeletedAt      *time.Time "json:\"deletedAt\""
	ExpConst       float64    "json:\"expConst\""
	FloatConst     float64    "json:\"floatConst\""
	IntConst       int64      "json:\"intConst\""
	IntEnum        int64      "json:\"intEnum\""
	Intersected    time.Time  "json:\"intersected\""
	IntersectedRev time.Time  "json:\"intersectedRev\""
	Kept           *string    "json:\"kept\""
	MinIntConst    int64      "json:\"minIntConst\""
	MixedEnum      float64    "json:\"mixedEnum\""
	NegZeroConst   int64      "json:\"negZeroConst\""
	Note           *string    "json:\"note,omitempty\""
	NowOrTime      string     "json:\"nowOrTime\""
	NumOrInt       float64    "json:\"numOrInt\""
	Since          *time.Time "json:\"since,omitempty\""
	Stamp          InputStamp "json:\"stamp\""
	TextOrTime     string     "json:\"textOrTime\""
	Total          float64    "json:\"total\""
}
"#
    );
    let plain =
        r#"{"type": "object", "properties": {"at": {"type": "string"}}, "required": ["at"]}"#;
    let timed = format!(
        r#"{{"type": "object", "properties": {{"at": {dt}, "extra": {{"type": "integer"}}}}, "required": ["extra"]}}"#
    );
    let composed_timed = r#"{"type": "object", "properties": {"at": {"type": "string", "format": "date-time", "allOf": [{"type": "string"}]}, "extra": {"type": "integer"}}, "required": ["extra"]}"#;
    for refined in [timed.as_str(), composed_timed] {
        for branches in [[plain, refined], [refined, plain]] {
            let merged = format!(r#"{{"allOf": [{}]}}"#, branches.join(", "));
            let go = types("go", &merged);
            assert!(
                go.contains("At    time.Time") && go.contains("Extra int64"),
                "{go}"
            );
            let py = types("python", &merged);
            assert!(py.contains("at: str") && py.contains("extra: int"), "{py}");
        }
    }
    let exact = r#"{"const": "2026-01-01T00:00:00.000Z"}"#;
    let choices = r#"{"enum": ["2026-01-01T00:00:00.000Z", "2026-01-02T00:00:00.000Z"]}"#;
    let nested_choices =
        format!(r#"{{"anyOf": [{choices}, {{"const": "2026-01-03T00:00:00.000Z"}}]}}"#);
    for (literal, py_literal) in [
        (exact, r#"Literal["2026-01-01T00:00:00.000Z"]"#),
        (
            choices,
            r#"Literal["2026-01-01T00:00:00.000Z", "2026-01-02T00:00:00.000Z"]"#,
        ),
        (
            nested_choices.as_str(),
            r#"Literal["2026-01-01T00:00:00.000Z", "2026-01-02T00:00:00.000Z", "2026-01-03T00:00:00.000Z"]"#,
        ),
    ] {
        for branches in [[dt, literal], [literal, dt]] {
            let schema = property(&format!(r#"{{"allOf": [{}]}}"#, branches.join(", ")));
            let go = types("go", &schema);
            assert!(
                go.contains("P *TInputP") && !go.contains("\"time\""),
                "{go}"
            );
            let py = types("python", &schema);
            assert!(py.contains(py_literal), "{py}");
        }
    }
    let three_way = property(&format!(
        r#"{{"allOf": [{{"type": "string"}}, {exact}, {dt}]}}"#
    ));
    let go_three = types("go", &three_way);
    assert!(
        go_three.contains("P *TInputP") && !go_three.contains("\"time\""),
        "{go_three}"
    );
    let py_three = types("python", &three_way);
    assert!(
        py_three.contains(r#"Literal["2026-01-01T00:00:00.000Z"]"#),
        "{py_three}"
    );
    let multi = &files(&generate(
        "go",
        "x",
        &format!(
            r#"[{{"name": "t", "inputSchema": {{"type": "object", "properties": {{"at": {dt}, "file": {{"type": "object", "x-mcp-file": {{}}}}, "raw": {{"format": "date-time"}}}}}}}}], "fileModule": "app/uploads""#
        ),
    ))["types.go"];
    assert!(
        multi.contains("\nimport (\n\tfiles \"app/uploads\"\n\t\"encoding/json\"\n\t\"time\"\n)\n")
            && multi.contains("Raw  json.RawMessage"),
        "{multi}"
    );
    assert!(
        !types(
            "go",
            &property(&format!(r#"{{"anyOf": [{dt}, {{"type": "string"}}]}} "#))
        )
        .contains("\"time\"")
    );
    let named_union = format!(
        r##"{{"type": "object", "$defs": {{"Stamp": {dt}}}, "properties": {{"p": {{"anyOf": [{{"$ref": "#/$defs/Stamp"}}, {{"type": "string"}}]}}}}}}"##
    );
    let go_named_union = types("go", &named_union);
    assert!(
        go_named_union.contains("P *string") && !go_named_union.contains("json.RawMessage"),
        "{go_named_union}"
    );
    let named_int_union = r##"{"type": "object", "$defs": {"RecordID": {"type": "integer"}}, "properties": {"p": {"anyOf": [{"$ref": "#/$defs/RecordID"}, {"const": 0.5}]}}}"##;
    let go_named_int = types("go", named_int_union);
    assert!(
        go_named_int.contains("P json.RawMessage") && !go_named_int.contains("float64"),
        "{go_named_int}"
    );
    let nested_intersection = property(&format!(
        r#"{{"allOf": [{{"type": "string"}}, {{"allOf": [{{"type": "string"}}, {dt}]}}]}}"#
    ));
    let go_nested = types("go", &nested_intersection);
    assert!(go_nested.contains("P *time.Time"), "{go_nested}");
    let aliased_arrays = format!(
        r##"{{"$defs": {{"Times": {{"type": "array", "items": {dt}}}}}, "allOf": [
            {{"type": "object", "properties": {{"at": {{"$ref": "#/$defs/Times"}}}}, "required": ["at"]}},
            {{"type": "object", "properties": {{"at": {{"type": "array", "items": {{"type": "string"}}}}, "extra": {{"type": "integer"}}}}, "required": ["extra"]}}
        ]}}"##
    );
    let go_aliased = types("go", &aliased_arrays);
    assert!(
        go_aliased.contains("At    InputTimes") && go_aliased.contains("Extra int64"),
        "{go_aliased}"
    );
    let mixed_union = format!(
        r#"{{"allOf": [
            {{"type": "object", "properties": {{"at": {{"anyOf": [{{"type": "array", "items": {dt}}}, {{"type": "string"}}]}}}}, "required": ["at"]}},
            {{"type": "object", "properties": {{"at": {{"anyOf": [{{"type": "array", "items": {{"type": "string"}}}}, {dt}]}}, "extra": {{"type": "integer"}}}}, "required": ["at", "extra"]}}
        ]}}"#
    );
    let go_mixed = types("go", &mixed_union);
    assert!(
        go_mixed.contains("At    json.RawMessage") && go_mixed.contains("Extra int64"),
        "{go_mixed}"
    );
    let py_mixed = types("python", &mixed_union);
    assert!(py_mixed.contains("extra: int"), "{py_mixed}");
    let offset_cycle = r##"{"$defs": {
        "A": {"type": "array", "items": {"type": "array", "items": {"$ref": "#/$defs/A"}}},
        "B": {"type": "array", "items": {"type": "array", "items": {"$ref": "#/$defs/B"}}}
    }, "allOf": [
        {"type": "object", "properties": {"at": {"$ref": "#/$defs/A"}}, "required": ["at"]},
        {"type": "object", "properties": {"at": {"type": "array", "items": {"$ref": "#/$defs/B"}}}, "required": ["at"]}
    ]}"##;
    assert!(types("go", offset_cycle).contains("type TInput = json.RawMessage"));
    let dag_defs: Vec<String> = (1..=30)
        .map(|i| {
            format!(
                r##""A{i}": {{"allOf": [{{"$ref": "#/$defs/A{}"}}, {{"$ref": "#/$defs/A{}"}}]}}"##,
                i - 1,
                i - 1
            )
        })
        .collect();
    let dag_schema = format!(
        r##"{{"type": "object", "properties": {{"content": {{"$ref": "#/$defs/A30"}}}}, "required": ["content"], "$defs": {{"A0": {dt}, {}}}}}"##,
        dag_defs.join(", ")
    );
    let dag_tools =
        format!(r#"[{{"name": "t", "inputSchema": {{}}, "outputSchema": {dag_schema}}}]"#);
    let dag_ts = &files(&generate("typescript", "x", &dag_tools))["index.d.mts"];
    assert!(
        dag_ts.contains("  t: ContentResult & { structuredContent: "),
        "{dag_ts}"
    );
    let dag_go = &files(&generate("go", "x", &dag_tools))["types.go"];
    assert!(
        dag_go.contains("type OutputA0 = time.Time")
            && dag_go.contains("type OutputA30 = OutputA0"),
        "{dag_go}"
    );
    assert!(types("typescript", &schema).contains("at: string;"));
    assert!(types("python", &schema).contains("at: str"));
}

#[test]
fn go_types_discriminated_object_unions_as_tagged_structs() {
    for (label, schema) in [
        (
            "overlapping tags",
            property(r#"{"oneOf": [{"type": "object", "required": ["kind"], "properties": {"kind": {"const": "a"}}}, {"type": "object", "required": ["kind"], "properties": {"kind": {"enum": ["a", "b"]}}}]}"#),
        ),
        (
            "optional tag",
            property(r#"{"oneOf": [{"type": "object", "properties": {"kind": {"const": "a"}}}, {"type": "object", "required": ["kind"], "properties": {"kind": {"const": "b"}}}]}"#),
        ),
        (
            "nullable tag",
            property(r#"{"oneOf": [{"type": "object", "required": ["kind"], "properties": {"kind": {"anyOf": [{"const": "a"}, {"type": "null"}]}}}, {"type": "object", "required": ["kind"], "properties": {"kind": {"const": "b"}}}]}"#),
        ),
        (
            "mixed scalar and object",
            property(r#"{"oneOf": [{"type": "string"}, {"type": "object", "required": ["kind"], "properties": {"kind": {"const": "a"}}}]}"#),
        ),
        (
            "referenced const union tag",
            r##"{"type": "object", "required": ["p"], "properties": {"p": {"oneOf": [
                {"type": "object", "required": ["kind"], "properties": {"kind": {"anyOf": [{"$ref": "#/$defs/A"}, {"$ref": "#/$defs/B"}]}}},
                {"type": "object", "required": ["kind"], "properties": {"kind": {"const": "c"}}}
            ]}}, "$defs": {"A": {"const": "a"}, "B": {"const": "b"}}}"##.into(),
        ),
    ] {
        let out = types("go", &schema);
        assert!(out.contains("P json.RawMessage"), "{label}:\n{out}");
    }

    let file_union = r#"[{"name": "upload", "inputSchema": {"type": "object", "required": ["item"], "properties": {"item": {"oneOf": [
        {"type": "object", "required": ["kind", "file"], "properties": {"kind": {"const": "file"}, "file": {"type": "object", "x-mcp-file": {}}}},
        {"type": "object", "required": ["kind", "url"], "properties": {"kind": {"const": "url"}, "url": {"type": "string"}}}
    ]}}}}], "fileModule": "app/uploads""#;
    assert!(files(&generate("go", "x", file_union))["types.go"].contains("Item any"));

    let mut defs = vec![
        r#""D0": {"type": "object", "required": ["x"], "properties": {"x": {"type": "string"}}}"#
            .to_string(),
    ];
    for i in 1..=12 {
        defs.push(format!(
            r##""D{i}": {{"type": "object", "required": ["u"], "properties": {{"u": {{"oneOf": [
                {{"allOf": [{{"$ref": "#/$defs/D{}"}}, {{"type": "object", "required": ["kind"], "properties": {{"kind": {{"const": "a"}}}}}}]}},
                {{"allOf": [{{"$ref": "#/$defs/D{}"}}, {{"type": "object", "required": ["kind"], "properties": {{"kind": {{"const": "b"}}}}}}]}}
            ]}}}}}}"##,
            i - 1,
            i - 1
        ));
    }
    let nested = format!(
        r##"{{"type": "object", "required": ["root"], "properties": {{"root": {{"$ref": "#/$defs/D12"}}}}, "$defs": {{{}}}}}"##,
        defs.join(", ")
    );
    let nested_go = types("go", &nested);
    assert!(
        nested_go.len() < 100_000,
        "unexpectedly large output: {}",
        nested_go.len()
    );
}
