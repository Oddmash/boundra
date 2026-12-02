use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use boundra_core::{load_project_model, normalize_workspace_path, DomainRootIndex};
use boundra_parser::{collect_imports_with_report, ScanOptions};
use boundra_rules::{check_boundaries_with_config, check_domain_source_layout, BoundaryContext};

use crate::output::{
    print_error, print_error_json, print_github, print_github_error, print_json, print_sarif,
    print_sarif_error, print_text, BoundaryFormat, BoundaryScanCoverage, CliDiagnostic,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckBoundariesOptions {
    pub(crate) format: BoundaryFormat,
    pub(crate) root: PathBuf,
    pub(crate) min_domains: Option<usize>,
}

pub(crate) fn run(options: &CheckBoundariesOptions) -> i32 {
    let project = match load_project_model(&options.root) {
        Ok(project) => project,
        Err(err) => {
            report_error(
                options,
                &CliDiagnostic::new(
                    "PROJECT-001",
                    format!("failed to load project: {err}"),
                    "fix the reported config or domain manifest and run the command again",
                )
                .with_context("root", options.root.display().to_string()),
            );
            return 2;
        }
    };
    let scan_options = ScanOptions {
        include_extensions: project.config.check_boundaries.include_extensions.clone(),
        ignore: project.config.check_boundaries.ignore.clone(),
    };
    let scan_report = match collect_imports_with_report(&options.root, &scan_options) {
        Ok(v) => v,
        Err(err) => {
            report_error(
                options,
                &CliDiagnostic::new(
                    "PROJECT-002",
                    format!("failed to scan project: {err}"),
                    "check file permissions and configured scan paths, then retry",
                )
                .with_context("root", options.root.display().to_string()),
            );
            return 3;
        }
    };

    let coverage = BoundaryScanCoverage {
        scanned_file_count: scan_report.scanned_file_count,
        analyzed_domain_count: count_analyzed_domains(
            &scan_report.scanned_files,
            &project.domain_roots,
        ),
    };
    let context = BoundaryContext {
        apps_path: project.config.paths.apps,
        domains_path: project.config.paths.domains,
        packages_path: project.config.paths.packages,
        domains: project.domains,
        domain_roots: project.domain_roots,
        path_aliases: project.path_aliases,
    };
    let config = &project.config.check_boundaries;
    let mut violations = check_boundaries_with_config(&scan_report.imports, &context, config);
    violations.extend(check_domain_source_layout(
        &scan_report.scanned_files,
        &context,
        config,
    ));

    let (warnings, violations): (Vec<_>, Vec<_>) = violations.into_iter().partition(|violation| {
        project
            .config
            .check_boundaries
            .additional_rule_severity
            .get(violation.rule.as_str())
            == Some(&boundra_core::RuleSeverity::Warning)
    });

    if let Some(minimum) = options
        .min_domains
        .filter(|&minimum| violations.is_empty() && coverage.analyzed_domain_count < minimum)
    {
        report_error(
            options,
            &CliDiagnostic::new(
                "COVERAGE-001",
                "boundary scan did not analyze the required number of domains",
                "check the domain paths, manifests, and ignore patterns or adjust --min-domains",
            )
            .with_context("minimum_domain_count", minimum.to_string())
            .with_context(
                "analyzed_domain_count",
                coverage.analyzed_domain_count.to_string(),
            )
            .with_context(
                "scanned_file_count",
                coverage.scanned_file_count.to_string(),
            ),
        );
        return 2;
    }

    match options.format {
        BoundaryFormat::Text => print_text(&violations, &warnings, coverage),
        BoundaryFormat::Json => print_json(&violations, &warnings, coverage),
        BoundaryFormat::Github => print_github(&violations, &warnings, coverage),
        BoundaryFormat::Sarif => print_sarif(&violations, &warnings),
    }

    if violations.is_empty() {
        0
    } else {
        1
    }
}

/// Count manifest-backed domains that contributed at least one scanned file.
pub(crate) fn count_analyzed_domains(
    scanned_files: &[String],
    domain_roots: &BTreeMap<String, String>,
) -> usize {
    let domain_index = DomainRootIndex::new(domain_roots);
    scanned_files
        .iter()
        .filter_map(|file| {
            domain_index
                .find(&normalize_workspace_path(file))
                .map(|(domain, _)| domain)
        })
        .collect::<BTreeSet<_>>()
        .len()
}

fn report_error(options: &CheckBoundariesOptions, diagnostic: &CliDiagnostic) {
    match options.format {
        BoundaryFormat::Text => print_error(diagnostic),
        BoundaryFormat::Json => print_error_json("check-boundaries", diagnostic),
        BoundaryFormat::Github => print_github_error(diagnostic),
        BoundaryFormat::Sarif => print_sarif_error(diagnostic),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_counts_unique_deepest_domains_and_excludes_prefix_matches() {
        let roots = BTreeMap::from([
            ("order".to_string(), "domains/order".to_string()),
            (
                "invoice".to_string(),
                "domains/order/nested/invoice".to_string(),
            ),
            ("shipping".to_string(), "domains/shipping".to_string()),
        ]);
        let nested_only = vec![
            "domains/order/nested/invoice/shared/public.ts".to_string(),
            "domains\\order\\nested\\invoice\\server\\handler.ts".to_string(),
            "domains/order-extra/shared/public.ts".to_string(),
        ];
        assert_eq!(count_analyzed_domains(&nested_only, &roots), 1);

        let mut with_parent = nested_only;
        with_parent.push("domains/order/client/view.ts".to_string());
        assert_eq!(count_analyzed_domains(&with_parent, &roots), 2);
    }
}
