use std::collections::BTreeMap;
use std::path::Path;

use boundra_core::find_domain_dependency_cycle;
use boundra_rules::{is_public_api_path, BoundaryContext};
use serde::Serialize;

use super::{AuditReport, Classification, ImportEvidence};
use crate::output::OutputFormat;

#[derive(Serialize)]
struct Candidate<'a> {
    from: &'a str,
    to: &'a str,
    evidence: &'a [ImportEvidence],
    status: &'static str,
    reason: Option<String>,
    apply_args: Option<(&'static str, String, &'static str, &'a str)>,
}

pub(super) fn render(
    audit: &AuditReport,
    context: &BoundaryContext,
    denied: &BTreeMap<String, Vec<String>>,
    root: &Path,
    format: OutputFormat,
) {
    let workspace_root = root.to_str();
    let mut planned_domains = context.domains.clone();
    let mut candidates = Vec::new();
    for edge in &audit.edges {
        if edge.classification != Classification::ObservedOnly {
            continue;
        }
        let mut reason = if denied
            .get(&edge.from)
            .is_some_and(|targets| targets.contains(&edge.to))
        {
            Some("explicitly denied by domain policy".to_owned())
        } else if edge
            .evidence
            .iter()
            .any(|source| !is_public_api_path(&edge.to, &source.resolved_path, context))
        {
            Some("the observed relationship includes an internal import".to_owned())
        } else {
            None
        };

        if reason.is_none() {
            planned_domains
                .get_mut(&edge.from)
                .expect("observed domain")
                .depends_on
                .push(edge.to.clone());
            if let Some(cycle) = find_domain_dependency_cycle(&planned_domains) {
                planned_domains
                    .get_mut(&edge.from)
                    .expect("observed domain")
                    .depends_on
                    .pop();
                reason = Some(format!(
                    "would create a manifest cycle: {}",
                    cycle.join(" -> ")
                ));
            }
        }

        candidates.push(Candidate {
            from: &edge.from,
            to: &edge.to,
            evidence: &edge.evidence,
            status: if reason.is_some() {
                "manual_review"
            } else {
                "proposed"
            },
            apply_args: workspace_root.filter(|_| reason.is_none()).map(|root| {
                (
                    "add-dependency",
                    format!("{}/{}", edge.from, edge.to),
                    "--root",
                    root,
                )
            }),
            reason,
        });
    }

    match format {
        OutputFormat::Json => println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "command": "audit",
                "report": "dependency_plan",
                "scanned_file_count": audit.meta.scanned_file_count,
                "workspace_root": workspace_root,
                "candidates": candidates,
            }))
            .expect("serialize dependency plan")
        ),
        OutputFormat::Text => {
            println!(
                "Dependency declaration plan: {} candidates",
                candidates.len()
            );
            println!("Audited workspace: {root:?}");
            for entry in candidates {
                println!("{} -> {} [{}]", entry.from, entry.to, entry.status);
                if let Some(reason) = entry.reason {
                    println!("  {reason}");
                }
                if entry.status == "proposed" {
                    println!(
                        "  From the audited workspace, run: boundra add-dependency {}/{}",
                        entry.from, entry.to
                    );
                }
            }
        }
    }
}
