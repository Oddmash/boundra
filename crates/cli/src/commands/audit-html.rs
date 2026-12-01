use std::{collections::BTreeMap, fmt::Write};

use super::super::graph_domains::escape_html;
use super::{AuditReport, Classification};

pub(super) fn render(report: &AuditReport) -> String {
    let (start, end) = include_str!("audit-view.html")
        .split_once("<!-- report -->")
        .expect("audit report slot");
    let mut html = start.to_owned();
    let _ = writeln!(
        html,
        "<p>{} relationships · {} source files · {} of {} domains scanned</p>",
        report.edges.len(),
        report.meta.scanned_file_count,
        report.meta.analyzed_domain_count,
        report.domains.len(),
    );

    let mut observed = BTreeMap::<&str, (usize, usize)>::new();
    for edge in &report.edges {
        if edge.classification != Classification::DeclaredOnly {
            observed.entry(&edge.from).or_default().1 += 1;
            observed.entry(&edge.to).or_default().0 += 1;
        }
    }
    html.push_str("<details><summary>Domain coverage and observed coupling</summary><ul>");
    for domain in &report.domains {
        let (incoming, outgoing) = observed
            .get(domain.name.as_str())
            .copied()
            .unwrap_or_default();
        let _ = write!(
            html,
            "<li><strong>{}</strong> · {} files · {} incoming · {} outgoing</li>",
            escape_html(&domain.name),
            domain.scanned_file_count,
            incoming,
            outgoing,
        );
    }
    html.push_str("</ul></details><h2>Domain relationships</h2>");
    html.push_str(
        r#"<div class="filters" hidden>
<div><label for="search">Find a domain</label><input type="search" id="search"></div>
<div><label for="kind">Relationship kind</label><select id="kind">
<option value="">All relationships</option>
<option value="declared_and_observed">Declared and observed</option>
<option value="declared_only">Declared only</option>
<option value="observed_only">Observed only</option>
</select></div></div><p id="results" role="status"></p>"#,
    );
    for edge in &report.edges {
        let kind = match edge.classification {
            Classification::DeclaredAndObserved => "Declared and observed",
            Classification::DeclaredOnly => "Declared only",
            Classification::ObservedOnly => "Observed only",
        };
        let from = escape_html(&edge.from);
        let to = escape_html(&edge.to);
        let _ = write!(
            html,
            "<details data-edge=\"{from} {to}\" data-kind=\"{}\"><summary>{from} → {to} · {kind}</summary>",
            edge.classification.label(),
        );
        if edge.evidence.is_empty() {
            html.push_str("<p>No import found in the scanned files.</p>");
        } else {
            html.push_str("<ul>");
            for source in &edge.evidence {
                let _ = write!(
                    html,
                    "<li><code>{}:{}</code> imports <code>{}</code> · <code>{}</code></li>",
                    escape_html(&source.file),
                    source.line,
                    escape_html(&source.import),
                    escape_html(&source.resolved_path),
                );
            }
            html.push_str("</ul>");
        }
        html.push_str("</details>");
    }

    if let Some(cycles) = &report.file_cycles {
        let _ = write!(
            html,
            "<h2>File-cycle evidence</h2><p>{} cyclic groups · {} resolved imports · {} ambiguous · {} unresolved or external</p>",
            cycles.groups.len(), cycles.resolved_import_count, cycles.ambiguous_import_count,
            cycles.unresolved_or_external_import_count,
        );
        for group in &cycles.groups {
            let _ = write!(
                html,
                "<details><summary>{}</summary><ul>",
                escape_html(&group.files.join(", "))
            );
            for edge in &group.edges {
                for source in &edge.evidence {
                    let _ = write!(
                        html,
                        "<li><code>{}:{}</code> imports <code>{}</code> → <code>{}</code></li>",
                        escape_html(&edge.from),
                        source.line,
                        escape_html(&source.import),
                        escape_html(&edge.to)
                    );
                }
            }
            html.push_str("</ul></details>");
        }
    }
    html.push_str(end);
    html
}
