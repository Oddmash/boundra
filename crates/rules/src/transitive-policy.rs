use std::collections::{BTreeMap, BTreeSet, VecDeque};

use boundra_core::{RuleCode, Violation};
use boundra_parser::ImportRecord;

#[derive(Default)]
pub(super) struct ObservedDomains<'a> {
    edges: BTreeMap<String, BTreeMap<String, Option<&'a ImportRecord>>>,
}

impl<'a> ObservedDomains<'a> {
    pub(super) fn remember(
        &mut self,
        from: &str,
        to: &str,
        record: &'a ImportRecord,
        can_anchor: bool,
    ) {
        let evidence = self
            .edges
            .entry(from.to_owned())
            .or_default()
            .entry(to.to_owned())
            .or_default();
        if can_anchor
            && evidence.is_none_or(|current| {
                (&record.source_file, record.line, &record.import_path)
                    < (&current.source_file, current.line, &current.import_path)
            })
        {
            *evidence = Some(record);
        }
    }

    pub(super) fn report(
        &self,
        denials: &BTreeMap<String, Vec<String>>,
        output: &mut Vec<Violation>,
    ) {
        for (from, targets) in denials {
            for target in targets.iter().collect::<BTreeSet<_>>() {
                if let Some((path, record)) = self.shortest_path(from, target) {
                    output.push(Violation {
                        rule: RuleCode::Br011,
                        file: record.source_file.clone(),
                        line: record.line,
                        import_path: record.import_path.clone(),
                        message: format!(
                            "domain policy denies transitive relationship {}",
                            path.join(" -> ")
                        ),
                        suggestion:
                            "remove an import on the path or revise the approved domain restriction"
                                .into(),
                    });
                }
            }
        }
    }

    fn shortest_path<'b>(
        &'b self,
        from: &'b str,
        target: &str,
    ) -> Option<(Vec<&'b str>, &'a ImportRecord)> {
        let mut visited = BTreeSet::from([from]);
        let mut previous = BTreeMap::new();
        let mut pending = VecDeque::from([from]);
        while let Some(current) = pending.pop_front() {
            for (next, &evidence) in self.edges.get(current).into_iter().flatten() {
                if current == from && (next == target || evidence.is_none()) {
                    continue;
                }
                let next = next.as_str();
                if !visited.insert(next) {
                    continue;
                }
                previous.insert(next, (current, evidence));
                if next == target {
                    let mut path = vec![next];
                    let mut step = next;
                    while let Some(&(parent, anchor)) = previous.get(step) {
                        path.push(parent);
                        if parent == from {
                            path.reverse();
                            return anchor.map(|record| (path, record));
                        }
                        step = parent;
                    }
                }
                pending.push_back(next);
            }
        }
        None
    }
}
