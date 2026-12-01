use std::{
    fs,
    path::PathBuf,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use boundra_core::load_project_model;
use boundra_parser::{collect_imports_with_report, ScanOptions};
use boundra_rules::{check_boundaries_with_config, BoundaryContext};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "run explicitly in release mode for stage-level measurements"]
fn profile_analysis_stages() {
    let files = std::env::var("BOUNDRA_PROFILE_FILES")
        .map_or(10_000, |v| v.parse::<usize>().expect("positive file count"));
    assert!(files > 0);
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let fixture =
        Fixture(std::env::temp_dir().join(format!("boundra-profile-{}-{id}", std::process::id())));
    let root = &fixture.0;
    for domain in 0..100 {
        let name = format!("catalog-{domain:03}");
        let path = root.join("domains").join(&name);
        fs::create_dir_all(path.join("shared")).unwrap();
        let depends = if domain == 0 {
            vec![]
        } else {
            vec![format!("catalog-{:03}", domain - 1)]
        };
        fs::write(path.join("domain.json"), serde_json::json!({"name":name,"publicApi":{"client":[],"server":[],"shared":["./shared/public.ts"]},"dependsOn":depends}).to_string()).unwrap();
        fs::write(
            path.join("shared/public.ts"),
            "export type CatalogId = string;\n",
        )
        .unwrap();
    }
    for file in 0..files {
        let domain = file % 100;
        let path = root.join(format!(
            "domains/catalog-{domain:03}/shared/module-{file}.ts"
        ));
        let target = domain.saturating_sub(1);
        fs::write(path, format!("import type {{ CatalogId }} from 'domains/catalog-{target:03}/shared/public';\nexport const item: CatalogId = 'item';\n")).unwrap();
    }
    let mut previous = None;
    for _ in 0..5 {
        let started = Instant::now();
        let project = load_project_model(root).unwrap();
        let load_ms = started.elapsed().as_secs_f64() * 1000.0;
        let options = ScanOptions {
            include_extensions: project.config.check_boundaries.include_extensions.clone(),
            ignore: project.config.check_boundaries.ignore.clone(),
        };
        let started = Instant::now();
        let scan = collect_imports_with_report(root, &options).unwrap();
        let scan_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(scan.scanned_file_count, files + 100);
        let context = BoundaryContext {
            apps_path: project.config.paths.apps,
            domains_path: project.config.paths.domains,
            packages_path: project.config.paths.packages,
            domains: project.domains,
            domain_roots: project.domain_roots,
            path_aliases: project.path_aliases,
        };
        let started = Instant::now();
        let violations =
            check_boundaries_with_config(&scan.imports, &context, &project.config.check_boundaries);
        let rules_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert!(violations.is_empty());
        if let Some(previous) = &previous {
            assert_eq!(previous, &scan);
        }
        previous = Some(scan);
        println!("files={files} domains=100 load_ms={load_ms:.3} scan_ms={scan_ms:.3} rules_ms={rules_ms:.3}");
    }
}
