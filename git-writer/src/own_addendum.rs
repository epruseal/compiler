// Rule 1 of compiler#9 (user-c2-own-addendum-missing-20day-20261118): an ordinance revision
// whose addendum field holds only the cumulative addenda of earlier amendments, and not its own,
// takes effect on the promulgation date plus 21 days. The user decisions of 2026-12-01
// (user-c9-u1-recommended-20261201, user-c9-u1-default-mode-20261201) narrow the conditions.
// `own_addendum_facts` judges one source; `DatePlan::apply_own_addendum` applies the rule in the
// plan; `DatePlan::replay_violations` gives the revisions whose replay order breaks.
// This file is included into `date_index.rs`.

const OWN_ADDENDUM_DECISION: &str = "user-c2-own-addendum-missing-20day-20261118";
/// The revisions that the decision names. They are exempt only from label-not-before-previous.
const OWN_ADDENDUM_NAMED: [&str; 2] = ["804764", "804765"];

fn own_addendum_applied(occurrence: &Occurrence) -> bool {
    occurrence
        .date_evidence
        .get("own_addendum_missing")
        .is_some()
}

#[allow(clippy::too_many_arguments)]
fn own_addendum_facts(
    source: &SourceRevision,
    publication: Option<Date>,
    blocks: &[Addendum],
    meta: &[(String, String, String)],
    containers: [(&str, &str, &SourceSegments); 4],
    view: &SourceView,
    consumed: &[SourceRange],
    chosen: bool,
    extracted: bool,
    provenance_error: bool,
) -> Value {
    let number = promulgation_number(&source.xml);
    let pub_compact = publication.map(compact_iso);
    let mut reasons: BTreeSet<String> = BTreeSet::new();
    let mut fail = |code: &str| {
        reasons.insert(code.to_owned());
    };
    if source.copy_conflict.is_some() {
        fail("copy-conflict");
    }
    static PROTECTED: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../data/llm-protected-revisions.json"))
            .expect("protection JSON")
    });
    if registered_revision("ordinances", &source.revision)
        || PROTECTED["revisions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|item| item["dataset"] == "ordinances" && item["revision"] == source.revision)
    {
        fail("protected");
    }
    if provenance_error {
        fail("provenance-error");
    }
    if !matches!(source.category.as_str(), "조례" | "규칙") {
        fail("not-ordinance-or-rule");
    }
    if source.amendment != "일부개정" {
        fail(
            if matches!(source.amendment.as_str(), "제정" | "전부개정" | "폐지제정")
                && !(source.amendment == "폐지제정" && source.repeal)
            {
                "enactment-kind"
            } else {
                "amendment-kind"
            },
        );
    }
    if !is_sentinel(&source.enforcement) {
        fail("enforcement-not-sentinel");
    }
    if extracted {
        fail("addenda-from-amendment-text");
    }
    let mut sections = Vec::new();
    let mut evidence_exists = false;
    let mut same_evidence = false;
    let mut hidden_unhandled = Vec::new();
    static INLINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"부\s*칙\s*([\s\S]?)").expect("inline heading"));
    static HANJA_SPACED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"附\s+則").expect("hanja heading"));
    let mut effective_sentence = false;
    let mut whole_effective = false;
    let body_blocks;
    let scanned_blocks = if blocks.iter().all(|block| block.text.trim().is_empty())
        && names_effective_date(containers[0].0)
        && !split_sections(containers[0].0, publication).is_empty()
    {
        fail("sections-in-body");
        body_blocks = vec![Addendum {
            label: String::new(),
            text: containers[0].0.to_owned(),
            raw: containers[0].1.to_owned(),
        }];
        body_blocks.as_slice()
    } else {
        blocks
    };
    for (block_index, block) in scanned_blocks.iter().enumerate() {
        let split = split_sections(&block.text, publication);
        let mut heading_offsets = Vec::new();
        let mut line_offset = 0;
        for line in block.text.split_inclusive('\n') {
            if heading_rest(line.trim_end_matches(['\r', '\n'])).is_some() {
                heading_offsets.push(line_offset);
            }
            line_offset += line.len();
        }
        for (index, start) in heading_offsets.iter().enumerate() {
            let end = heading_offsets
                .get(index + 1)
                .copied()
                .unwrap_or(block.text.len());
            let found = names_effective_date(&block.text[*start..end]);
            whole_effective |= found;
        }
        if split.is_empty() && !block.text.trim().is_empty() {
            fail("unit-without-heading");
        }
        if split.is_empty() && !block.label.trim().is_empty() {
            evidence_exists = true;
            if compact_date(block.label.trim()).is_some_and(|date| Some(date) == publication) {
                same_evidence = true;
            }
        }
        let mut seen_heading = false;
        // One pass from the end records for each line whether heading_line finds a heading from
        // that line. A blank line gets the value of the next line that is not blank, so the scan
        // does not skip a run of blank lines again from each line (test r25).
        let lines: Vec<&str> = block.text.split_inclusive('\n').collect();
        let mut heading_ahead = vec![false; lines.len()];
        let mut ahead = false;
        let mut end = block.text.len();
        for (index, line) in lines.iter().enumerate().rev() {
            end -= line.len();
            if !line.trim().is_empty() {
                ahead = heading_line(&block.text[end..]).is_some();
            }
            heading_ahead[index] = ahead;
        }
        for (index, line) in lines.iter().enumerate() {
            let line_body = line.trim_end_matches(['\r', '\n']);
            let used = heading_rest(line_body).is_some();
            if !seen_heading && !used && !line.trim().is_empty() {
                fail("text-before-heading");
            }
            if used {
                seen_heading = true;
            }
            // A blank line passes the heading below it to the next line that is not blank,
            // which judges whether split_sections uses that heading (v6 condition 9).
            if heading_ahead[index] && !used && !line.trim().is_empty() {
                fail("inline-heading");
            }
            for found in INLINE.captures_iter(line_body) {
                let whole = found.get(0).expect("whole heading");
                if !line_body[..whole.start()].trim().is_empty() {
                    let tail = found.get(1).map_or("", |value| value.as_str());
                    if tail
                        .chars()
                        .next()
                        .is_some_and(|ch| ch == '[' || label_brackets(ch).is_some())
                    {
                        fail("inline-heading");
                    } else {
                        hidden_unhandled.push(line_body.to_owned());
                    }
                }
            }
            if line.contains("附則") {
                fail("hanja-heading");
            }
            if HANJA_SPACED.is_match(line) {
                hidden_unhandled.push(line_body.to_owned());
            }
        }
        for section in split {
            let (dates, numbers) = label_facts(&section.label, publication);
            let date_match = compare_label(&dates, pub_compact.as_ref());
            let number_match = compare_label(&numbers, number.as_ref());
            if !section.label.trim().is_empty() || section.unreadable.is_some() {
                evidence_exists = true;
            }
            if date_match == Match::Same || number_match == Match::Same {
                same_evidence = true;
            }
            if section.unreadable.is_some() {
                fail("label-unreadable");
            }
            if !section.label.is_empty() && dates.is_empty() {
                fail("number-only-label");
            }
            if dates
                .iter()
                .any(|date| pub_compact.as_ref().is_some_and(|own| date > own))
            {
                fail("label-after-promulgation");
            }
            let body_found = names_effective_date(&section.body);
            effective_sentence |= body_found;
            sections.push(
                json!({"block":block_index,"label":section.label,"dates":dates,"numbers":numbers,
                "unreadable":section.unreadable,"date_same":date_match == Match::Same,
                "number_same":number_match == Match::Same}),
            );
        }
    }
    if sections.is_empty() {
        fail("no-labeled-section");
    }
    if !effective_sentence || !whole_effective {
        fail("no-effective-sentence");
    }
    if effective_sentence != whole_effective {
        fail("effective-sentence-scope-difference");
    }
    let unlabeled: Vec<usize> = sections
        .iter()
        .enumerate()
        .filter(|(_, section)| section["label"] == "" && section["unreadable"].is_null())
        .map(|(index, _)| index)
        .collect();
    if unlabeled.iter().any(|index| *index != 0) {
        fail("unlabeled-not-first");
    }
    let labeled: Vec<&Value> = sections
        .iter()
        .filter(|section| section["label"] != "" || !section["unreadable"].is_null())
        .collect();
    if labeled.is_empty() {
        fail("no-labeled-section");
    }
    // A revision with one labeled section is no cumulative addendum (user-c9-u1-recommended-20261201 Q9, Q11).
    if labeled.len() == 1 {
        fail("single-labeled-section");
    }
    let mut previous_label: Option<String> = None;
    for section in &labeled {
        let earliest = section["dates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .min();
        if let Some(date) = earliest {
            if previous_label
                .as_deref()
                .is_some_and(|previous| date < previous)
            {
                fail("labels-not-ascending");
            }
            previous_label = Some(date.to_owned());
        }
    }
    let date_meta: Vec<_> = meta
        .iter()
        .filter(|item| item.0 == "부칙공포일자")
        .collect();
    let meta_exception = date_meta.len() == 1
        && date_meta[0].1.starts_with("부칙:")
        && meta
            .iter()
            .any(|item| item.0 == "c9-content-sibling" && item.1 == date_meta[0].1);
    for item in &date_meta {
        if item.2.trim().is_empty() {
            continue;
        }
        match compact_date(item.2.trim()) {
            None => fail("addendum-date-unreadable"),
            Some(date) if !meta_exception && Some(date) == publication => {
                fail("addendum-date-matches")
            }
            _ => {}
        }
    }
    if !evidence_exists || same_evidence {
        return json!({"candidate":false});
    }
    let mut outside_detections = Vec::new();
    let names = ["body", "outside", "declaration", "amendment"];
    for (index, (text, raw, segments)) in containers.iter().enumerate() {
        let mut detected = names_effective_date(text);
        let evidence = container_evidence(
            "own_addendum",
            names[index].to_owned(),
            segments,
            text,
            raw,
            consumed,
        );
        if !evidence.errors.is_empty() {
            fail("provenance-error");
        }
        if index == 0 {
            detected |= added_any(text, raw, &evidence);
            detected |= evidence.scanned_marks(0, PhraseVariant::All, chosen).0;
        } else if index == 1 || index == 2 {
            let marks = gate_only_any(text, raw, &evidence, 0);
            detected |= marks.0 || marks.1;
        } else {
            let mut errors = Vec::new();
            let marks =
                amendment_parts_any(text, raw, extracted, view, consumed, chosen, &mut errors);
            detected |= marks.0 || marks.1;
            if !errors.is_empty() {
                fail("provenance-error");
            }
        }
        if detected {
            fail("detection-outside-addenda");
            outside_detections.push(names[index]);
        }
        let pieces = piece_texts(segments);
        if consumed
            .iter()
            .any(|range| pieces.contains_key(&(range.0, range.1)))
        {
            fail("quote-outside-addenda");
        }
    }
    let same_meta_number = meta
        .iter()
        .filter(|item| item.0 == "부칙공포번호")
        .any(|item| {
            item.2
                .trim()
                .parse::<u64>()
                .ok()
                .is_some_and(|n| Some(n) == number)
        });
    json!({"candidate": evidence_exists && !same_evidence,
        "reasons":reasons,"sections":sections,"first_unlabeled":unlabeled.first() == Some(&0),
        "section_count":sections.len(),"labeled_count":labeled.len(),"meta":meta,
        "outside_detections":outside_detections,"hidden_unhandled":hidden_unhandled,
        "same_meta_number":same_meta_number,"own_number":number})
}

impl DatePlan {
    /// Rule 1 revisions whose final replay order breaks against an adjacent revision, with the
    /// reasons (user-c9-u1-recommended-20261201 Q6 and Q12).
    ///
    /// Revisions of one identity are ordered by (earliest promulgation date of the copies, numeric
    /// serial, revision text). A revision without a promulgation date is outside the order. The
    /// replay order is the enforcement rank of the final plan. Only adjacent pairs are checked.
    pub fn replay_violations(&self) -> BTreeMap<(String, String), BTreeSet<&'static str>> {
        let mut keys: BTreeMap<(String, String), (String, u64)> = BTreeMap::new();
        let mut ranks: BTreeMap<(String, String), (u64, u64)> = BTreeMap::new();
        let mut applied = BTreeSet::new();
        for source in 0..self.sources.len() {
            let item = &self.sources[source];
            let occurrence = self.occurrence(source);
            let revision = (item.identity.clone(), item.revision.clone());
            if let Some(date) = occurrence.promulgation_date.clone() {
                let key = (date, item.serial);
                keys.entry(revision.clone())
                    .and_modify(|known| {
                        if key < *known {
                            *known = key.clone();
                        }
                    })
                    .or_insert(key);
            }
            if let Some(rank) = occurrence.enforcement_rank {
                ranks
                    .entry(revision.clone())
                    .and_modify(|(low, high)| {
                        *low = (*low).min(rank);
                        *high = (*high).max(rank);
                    })
                    .or_insert((rank, rank));
            }
            if own_addendum_applied(occurrence) {
                applied.insert(revision);
            }
        }
        // Each identity holds ((earliest promulgation date, serial), revision) for each revision.
        type Order<'a> = Vec<(&'a (String, u64), &'a str)>;
        let mut order: BTreeMap<&str, Order> = BTreeMap::new();
        for ((identity, revision), key) in &keys {
            order
                .entry(identity.as_str())
                .or_default()
                .push((key, revision.as_str()));
        }
        // Breaks against `later`: an occurrence of `later` ranks before an occurrence of `earlier`.
        let breaks = |earlier: (&str, &str), later: (&str, &str)| {
            let find = |(identity, revision): (&str, &str)| {
                ranks.get(&(identity.to_owned(), revision.to_owned()))
            };
            matches!((find(earlier), find(later)), (Some((_, high)), Some((low, _))) if low < high)
        };
        let mut violations: BTreeMap<(String, String), BTreeSet<&'static str>> = BTreeMap::new();
        for (identity, revisions) in &mut order {
            revisions.sort();
            for (index, (_, revision)) in revisions.iter().enumerate() {
                let own = (identity.to_string(), revision.to_string());
                if !applied.contains(&own) {
                    continue;
                }
                if let Some((_, next)) = revisions.get(index + 1)
                    && breaks((identity, revision), (identity, next))
                {
                    violations
                        .entry(own.clone())
                        .or_default()
                        .insert("replay-after-next");
                }
                if let Some((_, previous)) = index.checked_sub(1).map(|at| &revisions[at])
                    && breaks((identity, previous), (identity, revision))
                {
                    violations
                        .entry(own)
                        .or_default()
                        .insert("replay-before-previous");
                }
            }
        }
        violations
    }

    fn apply_own_addendum(&mut self, excluded: &BTreeSet<(String, String)>) {
        if self.dataset != "ordinances" {
            return;
        }
        let mut publications: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for source in 0..self.sources.len() {
            if let Some(date) = self.occurrence(source).promulgation_date.as_ref() {
                publications
                    .entry(self.sources[source].identity.clone())
                    .or_default()
                    .entry(date.clone())
                    .or_insert_with(|| self.sources[source].revision.clone());
            }
        }
        for source in 0..self.sources.len() {
            let occurrence = self.occurrence(source);
            if !matches!(occurrence.status.as_str(), "confirmed" | "unresolved") {
                continue;
            }
            let Some(mut facts) = occurrence.own_addendum.clone() else {
                continue;
            };
            if facts["candidate"] != true {
                continue;
            }
            // The own promulgation number, read while the source XML was still kept. The plan
            // drops the XML before this step unless `keep_xml`; the number is no evidence field.
            let own_number = facts
                .as_object_mut()
                .and_then(|map| map.remove("own_number"))
                .and_then(|value| value.as_u64());
            let item = &self.sources[source];
            let publication = compact_date(&item.promulgation);
            let previous = occurrence.promulgation_date.as_ref().and_then(|own| {
                publications[&item.identity]
                    .range(..own.clone())
                    .next_back()
            });
            let previous_compact = previous.map(|(date, _)| date.replace('-', ""));
            let own_compact = publication.map(compact_iso);
            let mut reasons: BTreeSet<String> = facts["reasons"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let mut evidence = Vec::new();
            for section in facts["sections"].as_array().into_iter().flatten() {
                if section["label"] == "" && section["unreadable"].is_null() {
                    continue;
                }
                let dates: Vec<_> = section["dates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let numbers: Vec<_> = section["numbers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .collect();
                let e1 = !dates.is_empty()
                    && previous_compact.as_ref().is_some_and(|previous| {
                        dates.iter().all(|date| *date <= previous.as_str())
                    });
                let e3 = !dates.is_empty()
                    && !numbers.is_empty()
                    && own_compact
                        .as_ref()
                        .is_some_and(|own| dates.iter().all(|date| *date < own.as_str()))
                    && numbers.iter().all(|number| Some(*number) != own_number);
                if !e1 && !e3 {
                    reasons.insert("label-not-before-previous".to_owned());
                }
                // Only E1 proves a cumulative label (user-c9-u1-recommended-20261201 Q2).
                if !e1 && e3 {
                    reasons.insert("label-e3-only".to_owned());
                }
                let gaps: Vec<_> = dates.iter().filter_map(|date| compact_date(date)).map(|date| {
                    json!({"label":iso(date),"to_publication":publication.map(|own| (own-date).whole_days()),
                        "to_previous":previous.and_then(|(date,_)| compact_date(date)).map(|previous| (previous-date).whole_days())})
                }).collect();
                evidence.push(json!({"label":section["label"],"evidence":if e1 {"E1"} else if e3 {"E3"} else {"none"},
                    "previous_revision":previous.map(|(_, revision)|revision),"previous_promulgation":previous.map(|(date,_)|date),
                    "gaps":gaps,"dates":dates,"numbers":numbers}));
            }
            let named = OWN_ADDENDUM_NAMED.contains(&item.revision.as_str());
            if named {
                reasons.remove("label-not-before-previous");
                if reasons.iter().any(|code| {
                    matches!(
                        code.as_str(),
                        "label-unreadable"
                            | "number-only-label"
                            | "labels-not-ascending"
                            | "label-after-promulgation"
                    )
                }) {
                    reasons.insert("named-condition7-review".to_owned());
                }
            }
            facts["evidence"] = json!(evidence);
            facts["previous_present"] = json!(previous.is_some());
            facts["named_by_decision"] = json!(named);
            facts["reasons"] = json!(reasons);
            facts["MST"] = json!(item.revision);
            facts["identity"] = json!(item.identity);
            facts["source_path"] = json!(item.source_path);
            facts["condition_a"] = json!(reasons.is_empty());
            let skip = !reasons.is_empty()
                || excluded.contains(&(item.identity.clone(), item.revision.clone()));
            let revision = self.source_revision[source];
            // The judged facts stay on the occurrence (not serialized) so that tests read the reasons.
            self.revisions[revision].occurrences[self.source_occurrence[source]].own_addendum =
                Some(facts.clone());
            if skip {
                continue;
            }
            let Some(date) = publication.and_then(|date| date.checked_add(Duration::days(21)))
            else {
                continue;
            };
            let occurrence =
                &mut self.revisions[revision].occurrences[self.source_occurrence[source]];
            let replaced = json!({"status":occurrence.status,"enforcement_date":occurrence.enforcement_date,
                "reason":occurrence.reason,"llm_judgment":occurrence.date_evidence.get("llm_judgment")});
            occurrence.status = "confirmed".to_owned();
            occurrence.enforcement_date = Some(iso(date));
            occurrence.exposure_date = None;
            occurrence.undated_semantics.clear();
            occurrence.reason = format!(
                "accepted publication plus 21 days; the addendum of this revision is missing from the source ({OWN_ADDENDUM_DECISION})"
            );
            occurrence.date_evidence = json!({"raw_promulgation_date":occurrence.raw_promulgation_date,
                "raw_enforcement_date":occurrence.raw_enforcement_date,"source_path":occurrence.source_path,
                "arrival_estimate":false,"rule":occurrence.reason,"user_decision":OWN_ADDENDUM_DECISION,
                "own_addendum_missing":facts,"replaced":replaced,
                "llm_not_applied":{"reason":"own-addendum-missing"}});
            occurrence.gate = GateMark {
                text_derived: true,
                by_default: true,
                path: Some("P12"),
                ..GateMark::default()
            };
            Self::summarize(&mut self.revisions[revision]);
        }
    }
}

#[cfg(test)]
mod own_addendum_tests {
    use super::*;
    use crate::llm_ledger::LlmLedger;

    /// The publication date of the rule 1 revision of most tests and its rule 1 date.
    pub(super) const PUBLICATION: &str = "20070620";
    const RULE1: &str = "2007-07-11";
    /// The 804765 form: an unlabeled first section and four labeled sections.
    pub(super) const LABELS: [&str; 5] = ["", "'95. 9. 11", "'96. 1. 24", "'96. 10. 7", "'98. 8. 31"];
    const PLAIN: &str = "부 칙\n이 규칙은 공포한 날부터 시행한다.\n";

    /// An ordinance rule of identity 1 with the given parts inside `<LawService>`.
    pub(super) fn rule(revision: &str, promulgation: &str, enforcement: &str, parts: &str) -> SourceRevision {
        SourceRevision {
            identity: "1".to_owned(),
            revision: revision.to_owned(),
            name: "test".to_owned(),
            category: "규칙".to_owned(),
            canonical_path: "p.md".to_owned(),
            source_path: format!("{revision}.xml"),
            xml: format!("<LawService><공포번호>{revision}</공포번호>{parts}</LawService>")
                .into_bytes(),
            promulgation: promulgation.to_owned(),
            enforcement: enforcement.to_owned(),
            amendment: "일부개정".to_owned(),
            repeal: false,
            markdown: format!("---\nname: {revision}\n---\nbody\n").into_bytes(),
            secondary_name: String::new(),
            secondary_number: 0,
            serial: revision.parse().unwrap(),
            copy_priority: 0,
            copy_conflict: None,
        }
    }

    /// One addendum element as in 804765: one sibling date and number, no unit.
    pub(super) fn addendum(promulgation: &str, number: &str, text: &str) -> String {
        format!(
            "<부칙><부칙공포일자>{promulgation}</부칙공포일자><부칙공포번호>{number}</부칙공포번호><부칙내용><![CDATA[{text}]]></부칙내용></부칙>"
        )
    }

    /// Addendum text: an empty item is the unlabeled first section, any other item a label.
    pub(super) fn sections(labels: &[&str]) -> String {
        labels
            .iter()
            .map(|label| match *label {
                "" => "부 칙  이 규칙은 공포한 날부터 시행한다.\n".to_owned(),
                label => format!("부 칙 ({label}) 이 규칙은 공포한 날부터 시행한다.\n"),
            })
            .collect()
    }

    pub(super) fn cumulative(revision: &str, promulgation: &str, labels: &[&str]) -> SourceRevision {
        rule(
            revision,
            promulgation,
            "99991231",
            &addendum(promulgation, revision, &sections(labels)),
        )
    }

    /// A revision with its own plain addendum; `enforcement` is the source enforcement date.
    pub(super) fn plain(revision: &str, promulgation: &str, enforcement: &str) -> SourceRevision {
        rule(
            revision,
            promulgation,
            enforcement,
            &addendum(promulgation, revision, PLAIN),
        )
    }

    pub(super) fn previous() -> SourceRevision {
        plain("100", "20000101", "99991231")
    }

    fn built(sources: &[SourceRevision], enforcement: bool, excluded: &[&str]) -> DatePlan {
        let excluded = excluded
            .iter()
            .map(|revision| ("1".to_owned(), (*revision).to_owned()))
            .collect();
        DatePlan::from_sources_excluding(
            "ordinances",
            enforcement,
            sources.to_vec().into_iter().map(Ok),
            true,
            None,
            &excluded,
            &BTreeSet::new(),
        )
        .unwrap()
    }

    fn checked(sources: &[SourceRevision]) -> DatePlan {
        DatePlan::from_sources_checked(
            "ordinances",
            true,
            || Ok(sources.to_vec().into_iter().map(Ok)),
            true,
            None,
        )
        .unwrap()
    }

    /// As `checked`, with the source XML dropped as in the operating build (`keep_xml` false).
    fn checked_without_xml(sources: &[SourceRevision]) -> DatePlan {
        DatePlan::from_sources_checked(
            "ordinances",
            true,
            || Ok(sources.to_vec().into_iter().map(Ok)),
            false,
            None,
        )
        .unwrap()
    }

    fn found<'a>(plan: &'a DatePlan, revision: &str) -> &'a Occurrence {
        plan.occurrence(
            plan.sources
                .iter()
                .position(|source| source.revision == revision)
                .unwrap(),
        )
    }

    fn applied(plan: &DatePlan, revision: &str) -> bool {
        own_addendum_applied(found(plan, revision))
    }

    fn reasons(plan: &DatePlan, revision: &str) -> Vec<String> {
        let facts = found(plan, revision).own_addendum.as_ref().expect("facts");
        facts["reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    }

    fn violations(plan: &DatePlan) -> Vec<(String, Vec<&'static str>)> {
        plan.replay_violations()
            .into_iter()
            .map(|((_, revision), reasons)| (revision, reasons.into_iter().collect()))
            .collect()
    }

    /// The serialized occurrence without its rank (the rank follows the whole plan).
    fn former(plan: &DatePlan, revision: &str) -> Value {
        let mut value = serde_json::to_value(found(plan, revision)).unwrap();
        value.as_object_mut().unwrap().remove("enforcement_rank");
        value.as_object_mut().unwrap().remove("promulgation_rank");
        value
    }

    /// Asserts condition B with the reason and the former result of the plan without rule 1.
    fn condition_b(sources: &[SourceRevision], revision: &str, reason: &str) {
        let plan = checked(sources);
        assert!(!applied(&plan, revision), "{revision} applied");
        let found = reasons(&plan, revision);
        assert!(
            found.iter().any(|item| item == reason),
            "{reason} not in {found:?}"
        );
        let without = built(sources, true, &[revision]);
        assert_eq!(former(&plan, revision), former(&without, revision));
    }

    #[test]
    fn t1_the_804765_form_gets_publication_plus_21_days() {
        let sources = [previous(), cumulative("200", PUBLICATION, &LABELS)];
        for plan in [checked(&sources), built(&sources, false, &[])] {
            let found = found(&plan, "200");
            assert_eq!(
                (found.status.as_str(), found.enforcement_date.as_deref()),
                ("confirmed", Some(RULE1))
            );
            let facts = &found.date_evidence["own_addendum_missing"];
            assert_eq!(facts["labeled_count"], 4);
            let evidence: Vec<_> = facts["evidence"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["evidence"].clone())
                .collect();
            assert_eq!(evidence, vec![json!("E1"); 4]);
            assert_eq!(found.date_evidence["user_decision"], OWN_ADDENDUM_DECISION);
            assert_eq!(
                found.date_evidence["llm_not_applied"]["reason"],
                "own-addendum-missing"
            );
            assert_eq!(found.gate.path, Some("P12"));
            assert!(found.exposure_date.is_none());
        }
    }

    /// A judged and a cross-check ledger entry for each source, recorded from `plan`.
    fn ledger(plan: &DatePlan, picks: &[(&str, &str)]) -> LlmLedger {
        let mut entries: Vec<Value> = picks
            .iter()
            .map(|(revision, date)| {
                let index = plan.sources.iter().position(|source| source.revision == *revision).unwrap();
                let source = &plan.sources[index];
                let occurrence = plan.occurrence(index);
                json!({"key": {"dataset": "ordinances", "identity": source.identity, "revision": source.revision,
                        "source_sha256": plan.revisions[plan.source_revision[index]].copy_id},
                    "kind": "judged", "adoptable": true, "date": date, "cross_check_at_judgment": "disagree",
                    "model": "m", "effort": "default", "prompt_version": "p", "runner_version": "r2", "judged_at": "t",
                    "inputs": {"next_promulgation": null},
                    "parser_at_judgment": {"category": "cross-sentence", "status": occurrence.status,
                        "date": occurrence.enforcement_date, "rule": occurrence.reason},
                    "judgment": {"outcome": "explicit_date", "basis_field": "부칙", "basis_quote": "q",
                        "section_label": "", "proviso": false, "proviso_quote": ""}})
            })
            .collect();
        entries.sort_by_key(|entry| {
            ["dataset", "identity", "revision", "source_sha256"]
                .map(|field| entry["key"][field].as_str().unwrap().to_owned())
        });
        let doc = json!({"schema_version": 1, "dataset": "ordinances",
            "policy": {"model": "m", "effort": "default", "prompt_version": "p", "runner_version": "r2"},
            "protected_list_sha256": null, "entries": entries});
        LlmLedger::parse(&serde_json::to_vec(&doc).unwrap(), "ordinances").unwrap()
    }

    fn checked_with(sources: &[SourceRevision], ledger: &LlmLedger) -> DatePlan {
        DatePlan::from_sources_checked(
            "ordinances",
            true,
            || Ok(sources.to_vec().into_iter().map(Ok)),
            true,
            Some(ledger),
        )
        .unwrap()
    }

    #[test]
    fn t1_a_rule_1_revision_takes_no_llm_cross_check() {
        let sources = [previous(), cumulative("200", PUBLICATION, &LABELS)];
        let plain = checked(&sources);
        let ledger = ledger(&plain, &[("200", "2007-06-20")]);
        let plan = checked_with(&sources, &ledger);
        let found = found(&plan, "200");
        assert_eq!(
            (found.status.as_str(), found.enforcement_date.as_deref()),
            ("confirmed", Some(RULE1))
        );
        assert!(found.date_evidence.get("llm_cross_check").is_none());
        assert!(applied(&plan, "200"));
    }

    #[test]
    fn t2_the_named_804764_form_has_no_previous_revision() {
        let plan = checked(&[cumulative("804764", "20060828", &LABELS)]);
        let found = found(&plan, "804764");
        assert_eq!(
            (found.status.as_str(), found.enforcement_date.as_deref()),
            ("confirmed", Some("2006-09-18"))
        );
        // Control: the same form under another revision has no E1 label.
        condition_b(
            &[cumulative("804763", "20060828", &LABELS)],
            "804763",
            "label-not-before-previous",
        );
    }

    #[test]
    fn t3_two_revisions_of_one_day_both_get_the_rule_1_date() {
        let plan = checked(&[
            previous(),
            cumulative("200", PUBLICATION, &LABELS),
            cumulative("201", PUBLICATION, &LABELS),
        ]);
        for revision in ["200", "201"] {
            assert_eq!(
                found(&plan, revision).enforcement_date.as_deref(),
                Some(RULE1),
                "{revision}"
            );
            assert!(applied(&plan, revision), "{revision}");
        }
        assert!(violations(&plan).is_empty());
    }

    #[test]
    fn t4_a_label_with_e3_evidence_only() {
        let labels = ["", "'95. 9. 11", "개정 2005. 3. 2 규칙 제7호"];
        condition_b(
            &[previous(), cumulative("200", PUBLICATION, &labels)],
            "200",
            "label-e3-only",
        );
        let plan = checked(&[previous(), cumulative("200", PUBLICATION, &labels)]);
        assert_eq!(reasons(&plan, "200"), vec!["label-e3-only"]);
    }

    #[test]
    fn t5_one_labeled_section() {
        let sources = [previous(), cumulative("200", PUBLICATION, &["'95. 9. 11"])];
        condition_b(&sources, "200", "single-labeled-section");
        assert_eq!(
            reasons(&checked(&sources), "200"),
            vec!["single-labeled-section"]
        );
    }

    #[test]
    fn t6_an_unlabeled_first_section_and_one_labeled_section() {
        let sources = [
            previous(),
            cumulative("200", PUBLICATION, &["", "'95. 9. 11"]),
        ];
        condition_b(&sources, "200", "single-labeled-section");
        assert_eq!(
            reasons(&checked(&sources), "200"),
            vec!["single-labeled-section"]
        );
    }

    #[test]
    fn fixed_point_matches_full_rebuild() {
        let sources = vec![previous(), cumulative("200", PUBLICATION, &LABELS),
            plain("300", "20070625", "20070701")];
        assert!(!violations(&built(&sources, true, &[])).is_empty());
        assert!(violations(&checked(&sources)).is_empty());
        disk_plan_tests::check_owned_fixed_point(sources.clone());
        disk_plan_tests::check_fixed_point_injection(sources.clone());
        disk_plan_tests::compare_with("ordinances", sources, None);
    }

    #[test]
    fn t7_the_next_revision_takes_effect_before_the_rule_1_date() {
        let sources = [
            previous(),
            cumulative("200", PUBLICATION, &LABELS),
            plain("300", "20070625", "20070701"),
        ];
        let first = built(&sources, true, &[]);
        assert!(applied(&first, "200"));
        assert_eq!(
            violations(&first),
            vec![("200".to_owned(), vec!["replay-after-next"])]
        );
        let plan = checked(&sources);
        assert!(!applied(&plan, "200"));
        assert_eq!(
            former(&plan, "200"),
            former(&built(&sources, true, &["200"]), "200")
        );
        assert!(violations(&plan).is_empty());
    }

    #[test]
    fn default_mode_applies_rule_1_without_the_replay_order_condition() {
        // D9 (user-c9-u1-default-mode-20261201): the T7 form keeps the rule 1 date by default.
        let sources = [
            previous(),
            cumulative("200", PUBLICATION, &LABELS),
            plain("300", "20070625", "20070701"),
        ];
        let plan = DatePlan::from_sources(
            "ordinances",
            false,
            sources.to_vec().into_iter().map(Ok),
            true,
        )
        .unwrap();
        assert!(applied(&plan, "200"));
        assert_eq!(found(&plan, "200").enforcement_date.as_deref(), Some(RULE1));
    }

    #[test]
    fn t8_the_previous_revision_takes_effect_after_the_rule_1_date() {
        let sources = [
            plain("100", "20000101", "20070801"),
            cumulative("200", PUBLICATION, &LABELS),
        ];
        let first = built(&sources, true, &[]);
        assert!(applied(&first, "200"));
        assert_eq!(
            violations(&first),
            vec![("200".to_owned(), vec!["replay-before-previous"])]
        );
        let plan = checked(&sources);
        assert!(!applied(&plan, "200"));
        assert_eq!(
            former(&plan, "200"),
            former(&built(&sources, true, &["200"]), "200")
        );
    }

    #[test]
    fn t9_an_excluded_next_revision_excludes_the_revision_before_it() {
        let sources = [
            previous(),
            cumulative("200", PUBLICATION, &LABELS),
            cumulative("201", "20070625", &LABELS),
            plain("300", "20070630", "20070705"),
        ];
        let first = built(&sources, true, &[]);
        assert!(applied(&first, "200") && applied(&first, "201"));
        assert_eq!(
            violations(&first),
            vec![("201".to_owned(), vec!["replay-after-next"])]
        );
        let second = built(&sources, true, &["201"]);
        assert_eq!(
            violations(&second),
            vec![("200".to_owned(), vec!["replay-after-next"])]
        );
        let plan = checked(&sources);
        assert!(!applied(&plan, "200") && !applied(&plan, "201"));
        let last = built(&sources, true, &["200", "201"]);
        assert_eq!(
            serde_json::to_value(&plan.revisions).unwrap(),
            serde_json::to_value(&last.revisions).unwrap()
        );
    }

    #[test]
    fn t10_a_later_step_moves_the_next_revision_before_the_rule_1_date() {
        // The parser dates 300 after the rule 1 date; the LLM cross-check takes that date away
        // and leaves 300 unresolved at its promulgation date, before the rule 1 date.
        let sources = [
            previous(),
            cumulative("200", PUBLICATION, &LABELS),
            plain("300", "20070701", "20070801"),
        ];
        let plain_plan = checked(&sources);
        assert!(applied(&plain_plan, "200"));
        assert_eq!(
            found(&plain_plan, "300").enforcement_date.as_deref(),
            Some("2007-08-01")
        );
        let ledger = ledger(&plain_plan, &[("300", "2007-07-01")]);
        let first = DatePlan::from_sources_excluding(
            "ordinances",
            true,
            sources.to_vec().into_iter().map(Ok),
            true,
            Some(&ledger),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(found(&first, "300").status, "unresolved");
        assert_eq!(
            violations(&first),
            vec![("200".to_owned(), vec!["replay-after-next"])]
        );
        let plan = checked_with(&sources, &ledger);
        assert!(!applied(&plan, "200"));
    }

    #[test]
    fn t11_a_previous_revision_of_the_same_day() {
        condition_b(
            &[
                plain("100", PUBLICATION, "99991231"),
                cumulative("200", PUBLICATION, &LABELS),
            ],
            "200",
            "label-not-before-previous",
        );
    }

    #[test]
    fn t11_a_label_of_the_publication_date_makes_no_candidate() {
        let plan = checked(&[
            previous(),
            cumulative("200", PUBLICATION, &["", "'95. 9. 11", "'07. 6. 20"]),
        ]);
        assert!(!applied(&plan, "200"));
        assert_eq!(
            found(&plan, "200").own_addendum.as_ref().unwrap()["candidate"],
            false
        );
    }

    #[test]
    fn t11_sibling_dates() {
        let parts = format!(
            "<부칙><부칙공포일자>{PUBLICATION}</부칙공포일자><부칙공포일자>{PUBLICATION}</부칙공포일자><부칙내용><![CDATA[{}]]></부칙내용></부칙>",
            sections(&LABELS)
        );
        condition_b(
            &[previous(), rule("200", PUBLICATION, "99991231", &parts)],
            "200",
            "addendum-date-matches",
        );
    }

    /// Addendum units, each (label, text).
    fn units(items: &[(&str, &str)]) -> String {
        let units: String = items
            .iter()
            .map(|(label, text)| format!("<부칙단위><부칙공포일자>{label}</부칙공포일자><부칙내용><![CDATA[{text}]]></부칙내용></부칙단위>"))
            .collect();
        format!("<부칙>{units}</부칙>")
    }

    #[test]
    fn t11_two_units_without_a_heading() {
        let parts = units(&[
            ("20040101", "이 규칙은 공포한 날부터 시행한다."),
            ("20050101", "이 규칙은 공포한 날부터 시행한다."),
        ]);
        condition_b(
            &[previous(), rule("200", "20100601", "99991231", &parts)],
            "200",
            "unit-without-heading",
        );
    }

    #[test]
    fn t11_a_unit_label_that_is_no_date() {
        let parts = units(&[("미상", &sections(&LABELS))]);
        condition_b(
            &[previous(), rule("200", PUBLICATION, "99991231", &parts)],
            "200",
            "addendum-date-unreadable",
        );
    }

    #[test]
    fn t11_no_effective_sentence() {
        let text = "부 칙 ('95. 9. 11) ①(생략)\n부 칙 ('96. 1. 24) ①(생략)\n";
        condition_b(
            &[
                previous(),
                rule(
                    "200",
                    PUBLICATION,
                    "99991231",
                    &addendum(PUBLICATION, "200", text),
                ),
            ],
            "200",
            "no-effective-sentence",
        );
    }

    #[test]
    fn t11_a_hidden_heading() {
        let text = format!(
            "{}부 칙 ('97. 1. 1) 이 규칙은 공포한 날부터 시행한다. 부칙 ('97. 5. 1) 이 규칙은 공포한 날부터 시행한다.\n",
            sections(&LABELS)
        );
        condition_b(
            &[
                previous(),
                rule(
                    "200",
                    PUBLICATION,
                    "99991231",
                    &addendum(PUBLICATION, "200", &text),
                ),
            ],
            "200",
            "inline-heading",
        );
    }

    #[test]
    fn t11_an_effective_sentence_in_the_articles() {
        let parts = format!(
            "<조문><조><조내용>제2조 이 규칙은 공포한 날부터 시행한다.</조내용></조></조문>{}",
            addendum(PUBLICATION, "200", &sections(&LABELS))
        );
        condition_b(
            &[previous(), rule("200", PUBLICATION, "99991231", &parts)],
            "200",
            "detection-outside-addenda",
        );
    }

    #[test]
    fn t11_a_quote_outside_the_addenda() {
        let parts = format!(
            "<조문><조><조내용>제2조 이 규칙은 공포한 날부터 시행한다.</조내용></조></조문>{}",
            addendum(PUBLICATION, "200", &sections(&LABELS))
        );
        let sources = [previous(), rule("200", PUBLICATION, "99991231", &parts)];
        let source = &sources[1];
        let chain = rule_chain("ordinances", source).unwrap();
        let doc = json!({"schema_version": 1, "dataset": "ordinances",
            "policy": {"model": "m", "effort": "default", "prompt_version": "p", "runner_version": "r2"},
            "protected_list_sha256": null, "entries": [
                {"key": {"dataset": "ordinances", "identity": "1", "revision": "200", "source_sha256": sha256(&source.xml)},
                "kind": "judged", "adoptable": true, "date": "2007-06-20",
                "model": "m", "effort": "default", "prompt_version": "p", "runner_version": "r2", "judged_at": "t",
                "inputs": {"next_promulgation": null},
                "parser_at_judgment": {"category": "judge", "status": chain.status, "date": chain.enforcement_date, "rule": chain.reason},
                "judgment": {"outcome": "promulgation_day", "basis_field": "조문", "basis_quote": "이 규칙은 공포한 날부터 시행한다.",
                    "section_label": "", "proviso": false, "proviso_quote": ""}}]});
        let ledger = LlmLedger::parse(&serde_json::to_vec(&doc).unwrap(), "ordinances").unwrap();
        let plan = checked_with(&sources, &ledger);
        assert!(!applied(&plan, "200"));
        let found = reasons(&plan, "200");
        assert!(
            found.iter().any(|item| item == "quote-outside-addenda"),
            "{found:?}"
        );
    }

    #[test]
    fn t11_a_provenance_error() {
        let sources = [previous(), cumulative("200", PUBLICATION, &LABELS)];
        FORCE_PROVENANCE_ERROR.with(|flag| flag.set(true));
        let plan = built(&sources, true, &[]);
        FORCE_PROVENANCE_ERROR.with(|flag| flag.set(false));
        assert!(!applied(&plan, "200"));
        let found = reasons(&plan, "200");
        assert!(
            found.iter().any(|item| item == "provenance-error"),
            "{found:?}"
        );
    }

    #[test]
    fn t11_sections_in_the_articles() {
        let parts = format!(
            "<조문><조><조내용><![CDATA[{}]]></조내용></조></조문>{}",
            sections(&LABELS),
            addendum(PUBLICATION, "200", "")
        );
        condition_b(
            &[previous(), rule("200", PUBLICATION, "99991231", &parts)],
            "200",
            "sections-in-body",
        );
    }

    #[test]
    fn t11_an_enactment() {
        let mut source = cumulative("200", PUBLICATION, &LABELS);
        source.amendment = "제정".to_owned();
        condition_b(&[previous(), source], "200", "enactment-kind");
    }

    #[test]
    fn t11_an_addendum_from_the_amendment_text() {
        let lines: String = sections(&LABELS)
            .lines()
            .map(|line| format!("<![CDATA[{line}]]>\n"))
            .collect();
        let parts = format!(
            "<조문></조문><부칙></부칙><제개정이유><제개정이유내용>\n{lines}</제개정이유내용></제개정이유>"
        );
        // The addendum blocks of the source are empty, so the revision is no candidate at all.
        let plan = checked(&[previous(), rule("200", PUBLICATION, "99991231", &parts)]);
        assert!(!applied(&plan, "200"));
        assert_eq!(
            found(&plan, "200").own_addendum.as_ref().unwrap()["candidate"],
            false
        );
    }

    #[test]
    fn t11_a_label_with_more_values() {
        // A second number equal to the own number: no E3, and no E1 after the previous revision.
        // The operating build drops the source XML before rule 1; the own number must still count.
        let labels = ["", "'95. 9. 11", "개정 2005. 3. 2 규칙 제7호, 제200호"];
        let sources = [previous(), cumulative("200", PUBLICATION, &labels)];
        for plan in [checked(&sources), checked_without_xml(&sources)] {
            assert!(!applied(&plan, "200"));
            let found = reasons(&plan, "200");
            assert!(
                found.iter().any(|item| item == "label-not-before-previous"),
                "{found:?}"
            );
            assert!(
                !found.iter().any(|item| item == "label-e3-only"),
                "{found:?}"
            );
        }
    }

    #[test]
    fn t11_a_copy_conflict() {
        let mut source = cumulative("200", PUBLICATION, &LABELS);
        source.copy_conflict = Some("the copies differ".to_owned());
        condition_b(&[previous(), source], "200", "copy-conflict");
    }

    #[test]
    fn t11_a_heading_of_two_lines() {
        // "부" and "칙" on two lines: split_sections does not start a section there.
        let text = format!(
            "{}부\n칙 ('99. 1. 1) 이 규칙은 공포한 날부터 시행한다.\n",
            sections(&LABELS)
        );
        condition_b(
            &[
                previous(),
                rule(
                    "200",
                    PUBLICATION,
                    "99991231",
                    &addendum(PUBLICATION, "200", &text),
                ),
            ],
            "200",
            "inline-heading",
        );
    }

    #[test]
    fn t9_blank_lines_before_a_used_heading_are_no_hidden_heading() {
        // Blank lines, a line of spaces, and CRLF blank lines before clean headings.
        let text = sections(&LABELS).replace("\n부 칙", "\n\n \r\n\t\n부 칙");
        let sources = [
            previous(),
            rule(
                "200",
                PUBLICATION,
                "99991231",
                &addendum(PUBLICATION, "200", &text),
            ),
        ];
        let plan = checked(&sources);
        assert!(
            reasons(&plan, "200").is_empty(),
            "{:?}",
            reasons(&plan, "200")
        );
        let found = found(&plan, "200");
        assert_eq!(
            (found.status.as_str(), found.enforcement_date.as_deref()),
            ("confirmed", Some(RULE1))
        );
    }

    #[test]
    fn t11_blank_lines_before_a_heading_with_a_colon() {
        let text = format!(
            "{}\n\n부칙: 이 규칙은 공포한 날부터 시행한다.\n",
            sections(&LABELS)
        );
        condition_b(
            &[
                previous(),
                rule(
                    "200",
                    PUBLICATION,
                    "99991231",
                    &addendum(PUBLICATION, "200", &text),
                ),
            ],
            "200",
            "inline-heading",
        );
    }

    #[test]
    fn t11_a_heading_with_a_colon() {
        let text = format!(
            "{}부칙: 이 규칙은 공포한 날부터 시행한다.\n",
            sections(&LABELS)
        );
        condition_b(
            &[
                previous(),
                rule(
                    "200",
                    PUBLICATION,
                    "99991231",
                    &addendum(PUBLICATION, "200", &text),
                ),
            ],
            "200",
            "inline-heading",
        );
    }

    #[test]
    fn t11_a_unit_date_of_the_publication_date() {
        let parts = units(&[(PUBLICATION, &sections(&LABELS))]);
        condition_b(
            &[previous(), rule("200", PUBLICATION, "99991231", &parts)],
            "200",
            "addendum-date-matches",
        );
    }

    #[test]
    fn t11_a_unit_label_of_the_publication_date_makes_no_candidate() {
        // A unit without a heading whose label is the publication date is evidence of the own addendum.
        let parts = units(&[
            ("19950911", &sections(&LABELS)),
            (PUBLICATION, "이 규칙은 공포한 날부터 시행한다."),
        ]);
        let plan = checked(&[previous(), rule("200", PUBLICATION, "99991231", &parts)]);
        assert!(!applied(&plan, "200"));
        assert_eq!(
            found(&plan, "200").own_addendum.as_ref().unwrap()["candidate"],
            false
        );
    }

    #[test]
    fn t11_cumulative_sections_and_an_addendum_from_the_amendment_text() {
        // The source addendum holds two labeled sections without an effective sentence, so the
        // parser takes the addendum from the amendment reasons. The facts read the source sections.
        let text = "부 칙 ('95. 9. 11) ①(생략)\n부 칙 ('96. 1. 24) ①(생략)\n";
        let parts = format!(
            "<조문></조문>{}<제개정이유><제개정이유내용>\n<![CDATA[부 칙]]>\n<![CDATA[이 규칙은 공포한 날부터 시행한다.]]>\n</제개정이유내용></제개정이유>",
            addendum(PUBLICATION, "200", text)
        );
        let plan = checked(&[previous(), rule("200", PUBLICATION, "99991231", &parts)]);
        assert!(!applied(&plan, "200"));
        assert_eq!(
            found(&plan, "200").own_addendum.as_ref().unwrap()["candidate"],
            true
        );
        let found = reasons(&plan, "200");
        assert!(
            found
                .iter()
                .any(|item| item == "addenda-from-amendment-text"),
            "{found:?}"
        );
    }

    #[test]
    fn t11_a_protected_revision() {
        let mut source = cumulative("806099", PUBLICATION, &LABELS);
        source.identity = "1".to_owned();
        let sources = [previous(), source];
        let plan = checked(&sources);
        assert!(!applied(&plan, "806099"));
        let found = reasons(&plan, "806099");
        assert!(found.iter().any(|item| item == "protected"), "{found:?}");
    }
}
