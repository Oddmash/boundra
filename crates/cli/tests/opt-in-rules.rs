use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn opt_in_rules_preserve_defaults_and_report_json_and_sarif() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        Fixture(std::env::temp_dir().join(format!("boundra-opt-in-{}-{now}", std::process::id())));
    let write = |path: &str, content: &str| {
        let file = root.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    };
    write(
        "domains/group/order/domain.json",
        r#"{"name":"order","publicApi":{"client":[],"server":[],"shared":["./shared/public.ts"]},"dependsOn":[]}"#,
    );
    write("domains/group/order/shared/public.ts", "export {};\n");
    write(
        "domains/group/order/server/checkout.ts",
        "import '@app/main';\nimport '../tests/fixture';\n",
    );
    write("domains/group/order/tests/fixture.ts", "export {};\n");
    write("products/main.ts", "export {};\n");
    write(
        "libraries/util/index.ts",
        "import '@domain/server/checkout';\nimport '@domain/shared/public';\n",
    );
    write(
        "tsconfig.json",
        r#"{"compilerOptions":{"paths":{"@app/*":["products/*"],"@domain/*":["domains/group/order/*"]}}}"#,
    );
    write(
        "boundra.config.json",
        r#"{"paths":{"apps":"products","packages":"libraries"}}"#,
    );
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(args)
            .current_dir(&root.0)
            .output()
            .unwrap()
    };
    assert_eq!(run(&["check-boundaries"]).status.code(), Some(0));
    write(
        "boundra.config.json",
        r#"{"paths":{"apps":"products","packages":"libraries"},"checkBoundaries":{"additionalRules":["BR-008","BR-009","BR-010"]}}"#,
    );
    let result = run(&["check-boundaries", "--format", "json"]);
    assert_eq!(result.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let mut codes = value["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["rule"].as_str().unwrap())
        .collect::<Vec<_>>();
    codes.sort_unstable();
    assert_eq!(codes, ["BR-008", "BR-009", "BR-010"]);
    let sarif = run(&["check-boundaries", "--format", "sarif"]);
    assert_eq!(sarif.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&sarif.stdout).unwrap();
    assert_eq!(value["runs"][0]["results"].as_array().unwrap().len(), 3);
    for code in codes {
        let result = run(&["explain", code, "--format", "json"]);
        assert_eq!(result.status.code(), Some(0));
    }
    write(
        "boundra.config.json",
        r#"{"paths":{"apps":".","packages":"libraries"},"checkBoundaries":{"additionalRules":["BR-008","BR-009","BR-010"]}}"#,
    );
    let overlap = run(&["check-boundaries", "--format", "json"]);
    assert_eq!(overlap.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&overlap.stdout).unwrap();
    let mut overlap_codes = report["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["rule"].as_str().unwrap())
        .collect::<Vec<_>>();
    overlap_codes.sort_unstable();
    assert_eq!(overlap_codes, ["BR-005", "BR-008", "BR-009", "BR-010"]);
    write(
        "boundra.config.json",
        r#"{"paths":{"apps":"products","packages":"libraries"},"checkBoundaries":{"additionalRules":[]}}"#,
    );
    assert_eq!(run(&["check-boundaries"]).status.code(), Some(0));
    assert!(String::from_utf8_lossy(&run(&["explain", "BR-008"]).stdout).contains("Opt-in"));
    assert_eq!(
        run(&["explain", "BR-099", "--format", "json"])
            .status
            .code(),
        Some(2)
    );
    for rules in [
        r#"["BR-008","BR-008"]"#,
        r#"["BR-099"]"#,
        r#"["BR-001"]"#,
        "null",
    ] {
        write(
            "boundra.config.json",
            &format!(r#"{{"checkBoundaries":{{"additionalRules":{rules}}}}}"#),
        );
        let invalid = run(&["check-boundaries", "--format", "json"]);
        assert_eq!(invalid.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&invalid.stdout).contains("additionalRules"));
    }
    let exception = serde_json::json!({"rule":"BR-010", "sourceFile":"libraries/util/index.ts", "importPath":"@domain/server/checkout", "reason":"migration"});
    let mut config = serde_json::json!({"paths":{"apps":".","packages":"libraries"},"checkBoundaries":{"additionalRules":["BR-008","BR-009","BR-010"],"additionalRuleExceptions":[exception.clone()]}});
    write("boundra.config.json", &config.to_string());
    let output = run(&["check-boundaries", "--format", "json"]);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut codes = report["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["rule"].as_str().unwrap())
        .collect::<Vec<_>>();
    codes.sort_unstable();
    assert_eq!(codes, ["BR-005", "BR-008", "BR-009"]);
    for invalid in [
        serde_json::Value::Null,
        serde_json::json!([[
            "BR-010",
            "libraries/util/index.ts",
            "@domain/server/checkout",
            "migration"
        ]]),
        serde_json::json!([{"rule":"BR-010","sourceFile":"libraries/util/\0index.ts","importPath":"@domain/server/checkout","reason":"migration"}]),
        serde_json::json!([exception.clone(), exception.clone()]),
        serde_json::json!([{"rule":"BR-005","sourceFile":"libraries/util/index.ts","importPath":"@domain/server/checkout","reason":"migration"}]),
        serde_json::json!([{"rule":"BR-010","sourceFile":"../libraries/util/index.ts","importPath":"@domain/server/checkout","reason":"migration"}]),
        serde_json::json!([{"rule":"BR-010","sourceFile":"libraries/util/index.ts","importPath":"@domain/server/checkout","reason":" "}]),
    ] {
        config["checkBoundaries"]["additionalRuleExceptions"] = invalid;
        write("boundra.config.json", &config.to_string());
        let output = run(&["check-boundaries", "--format", "json"]);
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stdout).contains("additionalRuleExceptions"));
    }
}

#[test]
fn domain_source_layout_checks_files_without_imports_and_preserves_compact_layers() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        Fixture(std::env::temp_dir().join(format!("boundra-layout-{}-{now}", std::process::id())));
    let write = |relative: &str, content: &str| {
        let file = root.0.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    };
    write(
        "domains/group/order/domain.json",
        r#"{"name":"order","publicApi":{"client":[],"server":[],"shared":["./public.ts"]},"dependsOn":[]}"#,
    );
    write("domains/group/order/public.ts", "export {};\n");
    write("domains/group/order/shared/valid.ts", "export {};\n");
    write("domains/group/order/tools/invalid.ts", "export {};\n");
    write("apps/valid.ts", "export {};\n");
    let run = |code| {
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(["check-boundaries", "--format", "json"])
            .current_dir(&root.0)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code));
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    assert_eq!(run(0)["violations"], serde_json::json!([]));
    write(
        "boundra.config.json",
        r#"{"checkBoundaries":{"additionalRules":["BR-012"]}}"#,
    );
    let report = run(1);
    assert_eq!(report["meta"]["violation_count"], 1);
    assert_eq!(report["violations"][0]["rule"], "BR-012");
    assert_eq!(
        report["violations"][0]["file"],
        "domains/group/order/tools/invalid.ts"
    );
    assert_eq!(report["violations"][0]["import"], "<file-layout>");
    write(
        "boundra.config.json",
        r#"{"checkBoundaries":{"additionalRules":["BR-012"],"additionalRuleExceptions":[{"rule":"BR-012","sourceFile":"domains/group/order/tools/invalid.ts","importPath":"<file-layout>","reason":"migration"}]}}"#,
    );
    assert_eq!(run(0)["violations"], serde_json::json!([]));
}
