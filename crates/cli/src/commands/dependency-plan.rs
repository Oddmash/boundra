#[path = "manifest-transaction.rs"]
mod transaction;

use std::{collections::BTreeMap, path::Path};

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
    apply_command: Option<String>,
}

pub(super) fn run(
    audit: &AuditReport,
    context: &BoundaryContext,
    denied: &BTreeMap<String, Vec<String>>,
    format: OutputFormat,
    apply: Option<(&Path, &str)>,
) -> Result<(), (i32, String)> {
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
            apply_command: reason
                .is_none()
                .then(|| format!("boundra add-dependency {}/{}", edge.from, edge.to)),
            reason,
        });
    }

    let applied = if let Some((root, manifest_file)) = apply {
        if candidates
            .iter()
            .any(|candidate| candidate.reason.is_some())
        {
            return Err((
                2,
                "dependency plan includes edges that require manual review".into(),
            ));
        }
        transaction::apply(root, manifest_file, context, denied, &planned_domains)
            .map_err(|err| (3, err.to_string()))?;
        Some(candidates.len())
    } else {
        None
    };
    render(audit.meta.scanned_file_count, &candidates, format, applied);
    Ok(())
}

fn render(
    scanned_files: usize,
    candidates: &[Candidate<'_>],
    format: OutputFormat,
    applied: Option<usize>,
) {
    match format {
        OutputFormat::Json => println!("{}", {
            let mut report = serde_json::json!({
            "command": "audit",
            "report": "dependency_plan",
            "scanned_file_count": scanned_files,
            "candidates": candidates,
            });
            if let Some(count) = applied {
                report["applied_count"] = count.into();
            }
            serde_json::to_string_pretty(&report).expect("serialize dependency plan")
        }),
        OutputFormat::Text => {
            println!(
                "Dependency declaration plan: {} candidates",
                candidates.len()
            );
            if let Some(count) = applied {
                println!("Applied {count} dependency declarations.");
            }
            for entry in candidates {
                println!("{} -> {} [{}]", entry.from, entry.to, entry.status);
                if let Some(reason) = &entry.reason {
                    println!("  {reason}");
                }
                if let Some(command) = &entry.apply_command {
                    println!("  {command}");
                }
            }
        }
    }
}
