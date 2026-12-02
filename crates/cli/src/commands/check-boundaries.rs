use std::path::PathBuf;

use boundra_rules::{check_analyzed_boundaries, check_domain_source_layout};

use crate::analysis::{analyze_workspace_imports, domain_coverage, WorkspaceAnalysis};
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
    let analysis = match WorkspaceAnalysis::load(&options.root) {
        Ok(analysis) => analysis,
        Err(error) => {
            let (code, diagnostic) = error.diagnostic(
                &options.root,
                "fix the reported config or domain manifest and run the command again",
                "check file permissions and configured scan paths, then retry",
            );
            report_error(options, &diagnostic);
            return code;
        }
    };

    let coverage = BoundaryScanCoverage {
        scanned_file_count: analysis.scan.scanned_file_count,
        analyzed_domain_count: domain_coverage(&analysis.scan.scanned_files, &analysis.context)
            .len(),
    };
    let config = &analysis.config;
    let imports = analyze_workspace_imports(
        &analysis.scan,
        &analysis.context,
        &config.include_extensions,
        &options.root,
    );
    let mut violations = check_analyzed_boundaries(imports, &analysis.context, config);
    violations.extend(check_domain_source_layout(
        &analysis.scan.scanned_files,
        &analysis.context,
        config,
    ));

    let (warnings, violations): (Vec<_>, Vec<_>) = violations.into_iter().partition(|violation| {
        config.additional_rule_severity.get(violation.rule.as_str())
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

fn report_error(options: &CheckBoundariesOptions, diagnostic: &CliDiagnostic) {
    match options.format {
        BoundaryFormat::Text => print_error(diagnostic),
        BoundaryFormat::Json => print_error_json("check-boundaries", diagnostic),
        BoundaryFormat::Github => print_github_error(diagnostic),
        BoundaryFormat::Sarif => print_sarif_error(diagnostic),
    }
}
