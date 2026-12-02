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
fn transitive_domain_denials_follow_observed_paths_and_scoped_exceptions() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = Fixture(
        std::env::temp_dir().join(format!("boundra-transitive-{}-{now}", std::process::id())),
    );
    for (name, dependencies, imports) in [
        (
            "billing",
            vec!["audit", "order", "shipping"],
            "import '../../order/shared/public';\nimport '../../audit/shared/public';\n",
        ),
        (
            "audit",
            vec!["shipping"],
            "import '../../shipping/shared/public';\n",
        ),
        (
            "order",
            vec!["shipping"],
            "import '../../shipping/shared/public';\n",
        ),
        ("shipping", vec![], "export {};\n"),
    ] {
        let domain = root.0.join("domains").join(name);
        fs::create_dir_all(domain.join("shared")).unwrap();
        fs::write(
            domain.join("domain.json"),
            serde_json::json!({
                "name": name, "publicApi":{"client":[],"server":[],"shared":["./shared/public.ts"]},
                "dependsOn":dependencies,
            })
            .to_string(),
        )
        .unwrap();
        fs::write(domain.join("shared/public.ts"), imports).unwrap();
    }
    let check = |options: serde_json::Value, expected_exit: i32| {
        fs::write(
            root.0.join("boundra.config.json"),
            serde_json::json!({"checkBoundaries": options}).to_string(),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(["check-boundaries", "--format", "json"])
            .current_dir(&root.0)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected_exit));
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let mut config = serde_json::json!({"denyDomainDependencies":{"billing":["shipping"]}});
    assert_eq!(
        check(config.clone(), 0)["violations"],
        serde_json::json!([])
    );
    config["additionalRules"] = serde_json::json!(["BR-011"]);
    let first = check(config.clone(), 1);
    assert_eq!(first["violations"][0]["rule"], "BR-011");
    assert_eq!(first["violations"][0]["line"], 2);
    assert!(first["violations"][0]["message"]
        .as_str()
        .unwrap()
        .contains("billing -> audit -> shipping"));

    config["additionalRuleExceptions"] = serde_json::json!([{
        "rule":"BR-011", "sourceFile":"domains/billing/shared/public.ts",
        "importPath":"../../audit/shared/public", "reason":"approved migration",
    }]);
    let next = check(config.clone(), 1);
    assert_eq!(next["violations"][0]["line"], 1);
    assert!(next["violations"][0]["message"]
        .as_str()
        .unwrap()
        .contains("billing -> order -> shipping"));

    fs::write(
        root.0.join("domains/order/shared/public.ts"),
        "export {};\n",
    )
    .unwrap();
    assert_eq!(
        check(config.clone(), 0)["violations"],
        serde_json::json!([])
    );
    fs::write(
        root.0.join("domains/billing/shared/public.ts"),
        "import '../../shipping/shared/public';\n",
    )
    .unwrap();
    let direct = check(config, 1);
    assert_eq!(direct["violations"].as_array().unwrap().len(), 1);
    assert_eq!(direct["violations"][0]["rule"], "BR-007");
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

#[test]
fn optional_rule_severity_preserves_error_status_and_annotates_warnings() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = Fixture(
        std::env::temp_dir().join(format!("boundra-severity-{}-{now}", std::process::id())),
    );
    fs::create_dir_all(root.0.join("domains/billing/shared")).unwrap();
    fs::create_dir_all(root.0.join("domains/billing/client")).unwrap();
    fs::create_dir_all(root.0.join("domains/billing/server")).unwrap();
    fs::create_dir_all(root.0.join("apps")).unwrap();
    fs::write(root.0.join("domains/billing/domain.json"), r#"{"name":"billing","publicApi":{"client":[],"server":[],"shared":["./shared/public.ts"]},"dependsOn":[]}"#).unwrap();
    fs::write(
        root.0.join("domains/billing/shared/public.ts"),
        "export {};\n",
    )
    .unwrap();
    fs::write(
        root.0.join("domains/billing/server/use-app.ts"),
        "import '../../../apps/main';\n",
    )
    .unwrap();
    fs::write(root.0.join("apps/main.ts"), "export {};\n").unwrap();
    let config = root.0.join("boundra.config.json");
    fs::write(&config, r#"{"checkBoundaries":{"additionalRules":["BR-008"],"additionalRuleSeverity":{"BR-008":"warning"}}}"#).unwrap();
    let run = |format: &str, code| {
        let output = Command::new(env!("CARGO_BIN_EXE_boundra"))
            .args(["check-boundaries", "--format", format])
            .current_dir(&root.0)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(code),
            "{format}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let json: serde_json::Value = serde_json::from_str(&run("json", 0)).unwrap();
    assert_eq!(json["status"], "passed");
    assert_eq!(json["meta"]["violation_count"], 0);
    assert_eq!(json["violations"], serde_json::json!([]));
    assert_eq!(json["warnings"][0]["rule"], "BR-008");
    assert!(run("text", 0).contains("[BOUNDARY_WARNING] BR-008"));
    assert!(run("github", 0).starts_with("::warning "));
    let sarif: serde_json::Value = serde_json::from_str(&run("sarif", 0)).unwrap();
    assert_eq!(sarif["runs"][0]["results"][0]["level"], "warning");

    fs::write(
        root.0.join("domains/billing/client/page.ts"),
        "import '../server/run';\n",
    )
    .unwrap();
    fs::write(root.0.join("domains/billing/server/run.ts"), "export {};\n").unwrap();
    let failed: serde_json::Value = serde_json::from_str(&run("json", 1)).unwrap();
    assert_eq!(failed["violations"][0]["rule"], "BR-001");
    assert_eq!(failed["warnings"][0]["rule"], "BR-008");

    for entry in [
        r#""BR-001":"warning""#,
        r#""BR-009":"warning""#,
        r#""BR-008":"info""#,
    ] {
        fs::write(&config, format!(r#"{{"checkBoundaries":{{"additionalRules":["BR-008"],"additionalRuleSeverity":{{{entry}}}}}}}"#)).unwrap();
        let invalid: serde_json::Value = serde_json::from_str(&run("json", 2)).unwrap();
        assert_eq!(invalid["status"], "error");
    }
}
