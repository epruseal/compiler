// Rule 2 of compiler#9 (user-c2-proviso-main-date-20261118): a proviso that names a part of an
// ordinance revision no longer takes away the date of the main effective-date sentence. The
// proviso sentence is kept as a separate application timing (compiler#5). The user decisions of
// compiler#9 (Q3, Q4, Q7, Q8, Q13, Q14) narrow the conditions; a revision that fails one keeps its
// former result. `resolve_rules_with` applies the parser path, `llm_approval` the LLM path, and
// `DatePlan::rule2_withdrawn` gives the revisions whose rule 2 result a later plan step took away.
// This file is included into `date_index.rs`.

const R2_DECISION: &str = "user-c2-proviso-main-date-20261118";
/// The blocking reasons of an LLM judgment that come from a proviso.
const R2_FAMILY: [&str; 4] = [
    "quote-proviso",
    "section-proviso",
    "proviso-after-quote",
    "llm-proviso",
];

/// How far rule 2 acts while one source resolves.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum R2Mode {
    /// Rule 2 does not act (another dataset, or a revision whose rule 2 result the plan took away).
    Off,
    /// Only the LLM path acts. The parser chain runs as before.
    Llm,
    /// The LLM path and the three parser points act (the second run of the chain).
    Full,
}

/// What the parser chain saw at one point while rule 2 acted.
#[derive(Clone, Debug, Default)]
struct R2Note {
    /// The point: "P2" (target section), "plain" (promulgation clause), "clause" (clause block)
    /// or "date" (the point that gave the date).
    site: &'static str,
    /// The path of the date for a "date" note.
    path: Option<&'static str>,
    /// A condition B code that the point found.
    code: Option<&'static str>,
    /// The proviso sentences the point passed over.
    sentences: Option<Vec<String>>,
    /// Condition 3 fails for one of the sentences.
    cond3_fail: bool,
    /// Condition 6 of the section of the point.
    cond6: Option<bool>,
}

thread_local! {
    /// False while a revision whose rule 2 result the plan took away resolves again.
    static R2_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static R2_MODE: std::cell::Cell<R2Mode> = const { std::cell::Cell::new(R2Mode::Off) };
    static R2_NOTES: std::cell::RefCell<Vec<R2Note>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn r2_enabled() -> bool {
    R2_ENABLED.with(|enabled| enabled.get())
}

/// Runs `run` with rule 2 enabled or not for every chain run inside it.
fn r2_enabled_scope<T>(enabled: bool, run: impl FnOnce() -> T) -> T {
    let before = R2_ENABLED.with(|flag| flag.replace(enabled));
    let result = run();
    R2_ENABLED.with(|flag| flag.set(before));
    result
}

fn r2_mode() -> R2Mode {
    R2_MODE.with(|mode| mode.get())
}

/// True while the three parser points act (the second run of the chain).
fn r2_on() -> bool {
    r2_mode() == R2Mode::Full
}

/// Keeps a note of the parser points; they act only in the second run of the chain.
fn r2_note(note: R2Note) {
    if r2_on() {
        r2_record(note);
    }
}

fn r2_record(note: R2Note) {
    R2_NOTES.with(|notes| notes.borrow_mut().push(note));
}

/// A note of proviso sentences with their condition 3 result.
fn r2_sentences_note(site: &'static str, sentences: Vec<String>, cond6: Option<bool>) -> R2Note {
    R2Note {
        site,
        cond3_fail: sentences.iter().any(|one| r2_cond3(one).is_some()),
        sentences: Some(sentences),
        cond6,
        ..R2Note::default()
    }
}

/// A note of the section of the point that gave the date.
fn r2_date_note(path: &'static str, cond6: bool) -> R2Note {
    R2Note {
        site: "date",
        path: Some(path),
        cond6: Some(cond6),
        ..R2Note::default()
    }
}

/// Runs `run` in `mode` with an empty note list, and restores both.
fn r2_scope<T>(mode: R2Mode, run: impl FnOnce() -> T) -> (T, Vec<R2Note>) {
    let before = R2_MODE.with(|flag| flag.replace(mode));
    let saved = R2_NOTES.with(|notes| std::mem::take(&mut *notes.borrow_mut()));
    let result = run();
    let notes = R2_NOTES.with(|notes| std::mem::replace(&mut *notes.borrow_mut(), saved));
    R2_MODE.with(|flag| flag.set(before));
    (result, notes)
}

/// Condition 6, third form, with user decision Q8: a section without any label is the own section
/// only when the revision has no label evidence and is an enactment, a whole amendment or a
/// repeal-and-enact revision.
fn r2_unlabeled_ok(source: &SourceRevision, evidence: bool) -> bool {
    !evidence && matches!(source.amendment.as_str(), "제정" | "전부개정" | "폐지제정")
}

fn r2_protected(source: &SourceRevision) -> bool {
    static PROTECTED: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../data/llm-protected-revisions.json"))
            .expect("protection JSON")
    });
    registered_revision("ordinances", &source.revision)
        || PROTECTED["revisions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|item| item["dataset"] == "ordinances" && item["revision"] == source.revision)
}

/// The proviso sentence that starts after byte `after` of `text` (5.1): from the proviso word to
/// the full stop that ends it, or to a line that starts an article or an addendum heading.
fn r2_proviso_span(text: &str, after: usize) -> (usize, usize) {
    static ARTICLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*제\s*\d+\s*조\s*(?:의\s*\d+\s*)?\(").expect("article"));
    let tail = &text[after..];
    let rest = skip_omitted_mark(tail).0;
    let start = after + (tail.len() - rest.len());
    let body = &text[start..];
    // A line that starts an article or an addendum heading ends a proviso without a full stop.
    let mut limit = body.len();
    let mut offset = 0;
    for (index, line) in body.split_inclusive('\n').enumerate() {
        if index > 0 && (ARTICLE.is_match(line) || heading_line(&body[offset..]).is_some()) {
            limit = offset;
            break;
        }
        offset += line.len();
    }
    let end = sentence_end(&body[..limit]);
    if end < limit {
        let stop = body[end..].chars().next().map_or(0, char::len_utf8);
        return (start, start + end + stop);
    }
    (start, start + limit)
}

/// The proviso sentences after every sentence of the date reader in a text.
fn r2_reader_provisos(text: &str) -> Vec<(usize, usize)> {
    CLAUSE
        .find_iter(text)
        .filter(|found| starts_proviso(&text[found.end()..]))
        .map(|found| r2_proviso_span(text, found.end()))
        .collect()
}

/// 5.2 condition 3: the proviso names a part of the revision and has no subject form.
/// Returns the failure detail, or nothing when the condition holds.
fn r2_cond3(sentence: &str) -> Option<&'static str> {
    static PART: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"제\s*\d+\s*조|별표|서식").expect("part"));
    static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?:이|본)\s*(?:{SUBJECT_KINDS})\s*(?:[(（][^)）]*[)）])?\s*(?:은|는)"
        ))
        .expect("subject")
    });
    if SUBJECT.is_match(sentence) {
        return Some("subject");
    }
    let mut any = false;
    let mut other_law = false;
    for found in PART.find_iter(sentence) {
        if found.as_str().starts_with('제') {
            let before = sentence[..found.start()].trim_end();
            let word = before
                .rsplit(|ch: char| ch.is_whitespace())
                .next()
                .unwrap_or("");
            if before.ends_with('」')
                || ["법", "법률", "영", "시행령", "시행규칙"]
                    .iter()
                    .any(|suffix| word.ends_with(suffix))
            {
                other_law = true;
                continue;
            }
        }
        any = true;
    }
    if any {
        None
    } else if other_law {
        Some("other-law-only")
    } else {
        Some("no-part")
    }
}

/// Tells whether byte `at` of `text` lies inside quotation marks of its line run.
fn r2_in_quotation(text: &str, at: usize) -> bool {
    let before = &text[..at];
    let count = |ch: char| before.chars().filter(|c| *c == ch).count();
    count('“') > count('”') || count('‘') > count('’') || count('"') % 2 == 1
}

/// The label evidence of a revision (4.2): a heading label of an addendum block section, a heading
/// label of a body section when the blocks are empty, and the unit label of a unit without a
/// heading.
fn r2_label_evidence(addenda: &[Addendum], body: &str, publication: Option<Date>) -> bool {
    let usable: Vec<&Addendum> = addenda
        .iter()
        .filter(|block| !block.text.trim().is_empty())
        .collect();
    let labelled = |sections: &[Section]| {
        sections
            .iter()
            .any(|section| !section.label.trim().is_empty() || section.unreadable.is_some())
    };
    if usable.is_empty() {
        return labelled(&split_sections(body, publication));
    }
    usable.iter().any(|block| {
        let sections = split_sections(&block.text, publication);
        labelled(&sections) || (sections.is_empty() && !block.label.trim().is_empty())
    })
}

/// Condition 6, first form: the heading label agrees with the revision.
fn r2_heading_ok(source: &SourceRevision, section: &Section, publication: Date) -> bool {
    matches!(
        label_state(source, section, publication).0,
        LabelState::Match | LabelState::OneSide
    )
}

fn r2_label_section(label: &str) -> Section {
    Section {
        label: label.to_owned(),
        body: String::new(),
        after_heading: true,
        unreadable: None,
        #[cfg(test)]
        source_view: None,
    }
}

/// Condition 6 for a section that has no label of its own: the second form (the unit label is the
/// promulgation date), else the third form.
fn r2_unit_ok(source: &SourceRevision, unit_label: &str, publication: Date, evidence: bool) -> bool {
    if unit_label.trim().is_empty() {
        r2_unlabeled_ok(source, evidence)
    } else {
        compact_date(unit_label.trim()) == Some(publication)
    }
}

/// Condition 6 for the place at byte `at` of an LLM field text.
fn r2_place_ok(
    source: &SourceRevision,
    text: &str,
    at: usize,
    unit_label: &str,
    publication: Date,
    evidence: bool,
) -> bool {
    let (from, to) = sentence_section(text, at);
    let sections = split_sections(&text[from..to], Some(publication));
    if let Some(section) = sections.first()
        && text[from..].lines().next().and_then(heading_rest).is_some()
    {
        if section.label.trim().is_empty() && section.unreadable.is_none() {
            return r2_unlabeled_ok(source, evidence);
        }
        return r2_heading_ok(source, section, publication);
    }
    r2_unit_ok(source, unit_label, publication, evidence)
}

/// Adds proviso sentences to a list of timing lines with the dedup rule of 5.3.
fn r2_merge(lines: &mut Vec<String>, sentences: &[String]) {
    let key = |text: &str| -> String {
        text.chars()
            .filter(|ch| !ch.is_whitespace())
            .collect::<String>()
            .trim_end_matches(['.', '。'])
            .to_owned()
    };
    for sentence in sentences {
        let new = key(sentence);
        if lines.iter().any(|line| key(line).contains(&new)) {
            continue;
        }
        lines.retain(|line| !new.contains(&key(line)));
        lines.push(sentence.clone());
    }
}

/// The first proviso word of a quote whose preceding character is the start, white space or a
/// punctuation mark (5.2 condition 5).
fn r2_first_proviso_word(quote: &str) -> Option<usize> {
    let mut previous: Option<char> = None;
    for (at, ch) in quote.char_indices() {
        let boundary = previous.is_none_or(|last| last.is_whitespace() || last.is_ascii_punctuation() || "，。、（）「」".contains(last));
        if boundary && (ch == '다' || ch == '단') && proviso_word(&quote[at..]) {
            return Some(at);
        }
        previous = Some(ch);
    }
    None
}

/// Tells whether byte `at` of `text` lies inside a proviso sentence that starts at or after
/// `from` (5.2 condition 5: a quote that starts inside a proviso confirms no main date).
fn r2_starts_in_proviso(text: &str, from: usize, at: usize) -> bool {
    let mut previous: Option<char> = None;
    for (offset, ch) in text[from..at].char_indices() {
        let start = from + offset;
        let boundary = previous.is_none_or(|last| {
            last.is_whitespace() || last.is_ascii_punctuation() || "，。、（）「」".contains(last)
        });
        if boundary && (ch == '다' || ch == '단') && proviso_word(&text[start..]) {
            let (_, end) = r2_proviso_span(text, start);
            if at < end {
                return true;
            }
        }
        previous = Some(ch);
    }
    false
}

/// 5.2 condition 5, the second criterion, on the part of the quote before the first proviso.
fn r2_prefix_date(prefix: &str, date: Date, publication: Option<Date>) -> bool {
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(\d{4})년\s*(\d{1,2})월\s*(\d{1,2})일|(\d{4})\s*\.\s*(\d{1,2})\s*\.\s*(\d{1,2})")
            .expect("date")
    });
    let compact: String = prefix.chars().filter(|ch| !ch.is_whitespace()).collect();
    if ["공포한날부터시행", "공포한날로부터시행", "공포한날시행"]
        .iter()
        .any(|phrase| compact.contains(phrase))
        && Some(date) == publication
    {
        return true;
    }
    let dates: Vec<Option<Date>> = DATE
        .captures_iter(prefix)
        .map(|found| {
            let (y, m, d) = if found.get(1).is_some() {
                (&found[1], &found[2], &found[3])
            } else {
                (&found[4], &found[5], &found[6])
            };
            make_date(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)
        })
        .collect();
    dates.len() == 1 && dates[0] == Some(date)
}

#[cfg(test)]
mod proviso_main_date_tests {
    use super::*;
    use crate::llm_ledger::LlmLedger;

    /// An ordinance of identity 1 with one article and one addendum element.
    fn ordinance(revision: &str, promulgation: &str, amendment: &str, addendum: &str) -> SourceRevision {
        let parts = format!(
            "<조문><조><조내용>제1조(목적) 이 조례는 운영을 정한다.</조내용></조></조문><부칙><부칙공포일자>{promulgation}</부칙공포일자><부칙내용><![CDATA[{addendum}]]></부칙내용></부칙>"
        );
        with_parts(revision, promulgation, amendment, &parts)
    }

    fn with_parts(revision: &str, promulgation: &str, amendment: &str, parts: &str) -> SourceRevision {
        SourceRevision {
            identity: "1".to_owned(),
            revision: revision.to_owned(),
            name: "test".to_owned(),
            category: "조례".to_owned(),
            canonical_path: "p.md".to_owned(),
            source_path: format!("{revision}.xml"),
            xml: format!("<LawService><공포번호>{revision}</공포번호>{parts}</LawService>")
                .into_bytes(),
            promulgation: promulgation.to_owned(),
            enforcement: "99991231".to_owned(),
            amendment: amendment.to_owned(),
            repeal: amendment == "폐지",
            markdown: format!("---\nname: {revision}\n---\nbody\n").into_bytes(),
            secondary_name: String::new(),
            secondary_number: 0,
            serial: revision.parse().unwrap(),
            copy_priority: 0,
            copy_conflict: None,
        }
    }

    /// One judgment of the ledger: (source, outcome, date, quote, proviso quote).
    type Judgment<'a> = (&'a SourceRevision, &'a str, &'a str, &'a str, Option<&'a str>);

    /// A ledger whose recorded parser result is the rule chain without rule 2, as the ledger
    /// judgments were made before rule 2.
    fn ledger(items: &[Judgment]) -> LlmLedger {
        let mut entries: Vec<Value> = items
            .iter()
            .map(|(source, outcome, date, quote, proviso)| {
                // The judgment records the chain of its time, before rule 2.
                let chain = r2_enabled_scope(false, || rule_chain("ordinances", source)).unwrap();
                json!({"key": {"dataset": "ordinances", "identity": source.identity, "revision": source.revision,
                        "source_sha256": sha256(&source.xml)},
                    "kind": "judged", "adoptable": true, "date": date,
                    "model": "m", "effort": "default", "prompt_version": "p", "runner_version": "r2", "judged_at": "t",
                    "inputs": {"next_promulgation": null},
                    "parser_at_judgment": {"category": "judge", "status": chain.status, "date": chain.enforcement_date,
                        "rule": chain.reason},
                    "judgment": {"outcome": outcome, "basis_field": "부칙", "basis_quote": quote,
                        "section_label": "", "proviso": proviso.is_some(), "proviso_quote": proviso.unwrap_or("")}})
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

    fn build(sources: &[SourceRevision], enforcement: bool, llm: Option<&LlmLedger>) -> DatePlan {
        DatePlan::from_sources_checked(
            "ordinances",
            enforcement,
            || Ok(sources.to_vec().into_iter().map(Ok)),
            true,
            llm,
        )
        .unwrap()
    }

    fn found<'a>(plan: &'a DatePlan, revision: &str) -> &'a Occurrence {
        let source = plan
            .sources
            .iter()
            .position(|source| source.revision == revision)
            .unwrap();
        plan.occurrence(source)
    }

    fn date(found: &Occurrence) -> (&str, Option<&str>) {
        (found.status.as_str(), found.enforcement_date.as_deref())
    }

    fn timing(found: &Occurrence) -> Value {
        found.date_evidence["separate_application_timing"].clone()
    }

    fn decided(found: &Occurrence) -> bool {
        found.date_evidence["user_decisions"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == R2_DECISION))
    }

    /// The rule 2 codes of one source and the result without rule 2.
    fn codes(source: &SourceRevision, llm: Option<&LlmLedger>) -> BTreeSet<&'static str> {
        resolve_rule2("ordinances", source, true, llm).unwrap().1
    }

    fn without_rule2(source: &SourceRevision, llm: Option<&LlmLedger>) -> Occurrence {
        r2_enabled_scope(false, || resolve_rules_with("ordinances", source, true, llm)).unwrap()
    }

    /// Asserts the plan result of `revision` equals the result without rule 2, with the codes.
    fn kept(sources: &[SourceRevision], llm: Option<&LlmLedger>, revision: &str) {
        let plan = build(sources, true, llm);
        let off = DatePlan::from_sources_excluding(
            "ordinances",
            true,
            sources.to_vec().into_iter().map(Ok),
            true,
            llm,
            &BTreeSet::new(),
            &sources
                .iter()
                .map(|source| (source.identity.clone(), source.revision.clone()))
                .collect(),
        )
        .unwrap();
        let (got, want) = (found(&plan, revision), found(&off, revision));
        assert_eq!(serde_json::to_value(got).unwrap(), serde_json::to_value(want).unwrap());
        assert!(!decided(got));
    }

    const T1: &str = "부칙 (2011.4.15.) 이 조례는 공포한 날부터 시행한다. 단 제3조제5항은 2011년 7월 1일부터 시행한다.";
    const T1_QUOTE: &str = "이 조례는 공포한 날부터 시행한다. 단 제3조제5항은 2011년 7월 1일부터 시행한다.";
    const T1_PROVISO: &str = "단 제3조제5항은 2011년 7월 1일부터 시행한다.";

    /// 808395: a rule whose addendum names "이 조례"; the parser points read the subject by the
    /// category, so only the LLM path dates it.
    fn the_808395() -> SourceRevision {
        let mut one = ordinance("808395", "20110415", "일부개정", T1);
        one.category = "규칙".to_owned();
        one
    }

    #[test]
    fn t01_quote_proviso_takes_the_llm_date_and_one_timing_line() {
        let one = the_808395();
        let llm = ledger(&[(&one, "promulgation_day", "2011-04-15", T1_QUOTE, Some(T1_PROVISO))]);
        let plan = build(std::slice::from_ref(&one), true, Some(&llm));
        let got = found(&plan, "808395");
        assert_eq!(date(got), ("llm", Some("2011-04-15")), "{:?}", got.date_evidence);
        assert_eq!(timing(got), json!([T1_PROVISO]));
        assert!(decided(got));
    }

    #[test]
    fn t02_a_dated_revision_gets_only_the_timing_line() {
        let text = "부칙 (2011.03.10)\n이 조례는 공포한 날부터 시행하되, 단 제7조제2항은 2011년 1월 1일부터 적용한다.";
        let quote = "이 조례는 공포한 날부터 시행하되, 단 제7조제2항은 2011년 1월 1일부터 적용한다.";
        let proviso = "단 제7조제2항은 2011년 1월 1일부터 적용한다.";
        let one = ordinance("862624", "20110310", "일부개정", text);
        let llm = ledger(&[(&one, "promulgation_day", "2011-03-10", quote, Some(proviso))]);
        let before = without_rule2(&one, Some(&llm));
        assert_eq!(date(&before), ("confirmed", Some("2011-03-10")));
        let plan = build(std::slice::from_ref(&one), true, Some(&llm));
        let got = found(&plan, "862624");
        assert_eq!(date(got), ("llm", Some("2011-03-10")));
        assert_eq!(timing(got), json!([proviso]));
        assert!(decided(got));
    }

    #[test]
    fn t03_one_explicit_date_before_the_proviso_confirms_the_main_date() {
        let text = "부칙 (2011.4.15.)\n이 조례는 2011년 5월 1일부터 시행하되, 단 제3조는 2011년 7월 1일부터 시행한다.";
        let quote = "이 조례는 2011년 5월 1일부터 시행하되, 단 제3조는 2011년 7월 1일부터 시행한다.";
        let proviso = "단 제3조는 2011년 7월 1일부터 시행한다.";
        let one = ordinance("800003", "20110415", "일부개정", text);
        let llm = ledger(&[(&one, "explicit_date", "2011-05-01", quote, Some(proviso))]);
        let plan = build(std::slice::from_ref(&one), true, Some(&llm));
        let got = found(&plan, "800003");
        assert_eq!(date(got), ("llm", Some("2011-05-01")), "{:?}", got.date_evidence);
        assert_eq!(timing(got), json!([proviso]));
        // Two dates before the proviso do not confirm it.
        let two = "부칙 (2011.4.15.)\n이 조례는 2011년 5월 1일부터 시행하고 2011년 6월 1일부터 적용하되, 단 제3조는 2011년 7월 1일부터 시행한다.";
        let quote = "이 조례는 2011년 5월 1일부터 시행하고 2011년 6월 1일부터 적용하되, 단 제3조는 2011년 7월 1일부터 시행한다.";
        let one = ordinance("800003", "20110415", "일부개정", two);
        let llm = ledger(&[(&one, "explicit_date", "2011-05-01", quote, Some(proviso))]);
        assert!(codes(&one, Some(&llm)).contains("main-date-not-confirmed"));
        kept(std::slice::from_ref(&one), Some(&llm), "800003");
    }

    /// A cumulative addendum whose own section is the last one.
    fn own_last(own: &str) -> String {
        format!("부칙 (2010.1.1.) 이 조례는 공포한 날부터 시행한다.\n부칙 (2011.4.15.) {own}\n")
    }

    #[test]
    fn t05_the_target_section_takes_the_date_of_its_main_sentence() {
        let one = ordinance(
            "800005",
            "20110415",
            "일부개정",
            &own_last("이 조례는 공포한 날부터 시행한다. 다만, 제3조의 개정규정은 2011년 7월 1일부터 시행한다."),
        );
        let before = without_rule2(&one, None);
        assert_eq!(before.status, "unresolved");
        let plan = build(std::slice::from_ref(&one), true, None);
        let got = found(&plan, "800005");
        assert_eq!(date(got), ("confirmed", Some("2011-04-15")), "{:?}", got.date_evidence);
        // The line of compiler#5 already holds the proviso sentence, so it stays (design-v5 5.3,
        // dedup rule). Since compiler#35 the line has no full stop of the removed sentence.
        assert_eq!(
            timing(got),
            json!(["다만, 제3조의 개정규정은 2011년 7월 1일부터 시행한다."])
        );
        assert!(decided(got));
    }

    #[test]
    fn t09_an_unlabeled_single_addendum_of_an_enactment_is_its_own() {
        let text = "부칙\n이 조례는 공포한 날부터 시행한다. 다만, 제5조의 규정은 2007년 7월 1일부터 시행한다.";
        for amendment in ["제정", "전부개정", "폐지제정"] {
            let one = ordinance("800009", "20061018", amendment, text);
            let plan = build(std::slice::from_ref(&one), true, None);
            let got = found(&plan, "800009");
            assert_eq!(date(got), ("confirmed", Some("2006-10-18")), "{amendment} {:?}", got.date_evidence);
            assert!(decided(got), "{amendment}");
        }
    }

    #[test]
    fn t11_an_unlabeled_single_addendum_of_a_partial_amendment_is_not_its_own() {
        let text = "부칙\n이 조례는 공포한 날부터 시행한다. 다만, 제5조의 규정은 2007년 7월 1일부터 시행한다.";
        let one = ordinance("800011", "20061018", "일부개정", text);
        kept(std::slice::from_ref(&one), None, "800011");
        // The third form of condition 6 by the amendment kind (Q8).
        for (amendment, own) in [("제정", true), ("전부개정", true), ("폐지제정", true), ("일부개정", false), ("폐지", false)] {
            let mut kind = one.clone();
            kind.amendment = amendment.to_owned();
            assert_eq!(r2_unlabeled_ok(&kind, false), own, "{amendment}");
            assert!(!r2_unlabeled_ok(&kind, true), "{amendment}");
        }
        // The LLM path.
        let quote = "이 조례는 공포한 날부터 시행한다. 다만, 제5조의 규정은 2007년 7월 1일부터 시행한다.";
        let llm = ledger(&[(&one, "promulgation_day", "2006-10-18", quote, Some("다만, 제5조의 규정은 2007년 7월 1일부터 시행한다."))]);
        assert!(codes(&one, Some(&llm)).contains("own-section-unconfirmed"), "{:?}", codes(&one, Some(&llm)));
        kept(std::slice::from_ref(&one), Some(&llm), "800011");
    }

    #[test]
    fn t12_a_proviso_after_a_comma_is_not_read() {
        let one = ordinance(
            "800012",
            "20110415",
            "일부개정",
            &own_last("이 조례는 공포한 날부터 시행한다, 다만, 제2조의 개정규정은 공포한날부터 시행한다."),
        );
        assert!(codes(&one, None).is_empty());
        kept(std::slice::from_ref(&one), None, "800012");
    }

    #[test]
    fn t13_a_proviso_that_names_no_part_keeps_the_former_result() {
        for proviso in [
            "다만, 이 조례의 개정규정은 2011년 7월 1일부터 시행한다.",
            "다만, 이 조례(제3조)는 2011년 7월 1일부터 시행한다.",
            "다만, 이 조례（제3조）는 2011년 7월 1일부터 시행한다.",
            "다만, 「지방자치법」 제26조에 따라 2011년 7월 1일부터 시행한다.",
        ] {
            let one = ordinance(
                "800013",
                "20110415",
                "일부개정",
                &own_last(&format!("이 조례는 공포한 날부터 시행한다. {proviso}")),
            );
            assert!(r2_cond3(proviso).is_some(), "{proviso}");
            assert!(!codes(&one, None).is_empty(), "{proviso}");
            kept(std::slice::from_ref(&one), None, "800013");
        }
    }

    #[test]
    fn t14_a_main_date_that_the_quote_does_not_confirm_keeps_the_former_result() {
        let text = "부칙 (2011.4.15.)\n이 조례는 공포한 날부터 시행하되, 별표1의 개정규정은 2011년 1월 1일부터 적용한다.";
        let quote = "이 조례는 공포한 날부터 시행하되, 별표1의 개정규정은 2011년 1월 1일부터 적용한다.";
        let one = ordinance("800014", "20110415", "일부개정", text);
        // Q14: a proviso quote that starts with the verb leaves the verb out of the prefix.
        let llm = ledger(&[(&one, "promulgation_day", "2011-04-15", quote, Some("시행하되, 별표1의 개정규정은 2011년 1월 1일부터 적용한다."))]);
        assert!(codes(&one, Some(&llm)).contains("main-date-not-confirmed"), "{:?}", codes(&one, Some(&llm)));
        kept(std::slice::from_ref(&one), Some(&llm), "800014");
        // "예술단 단원": the 단 after a letter is no proviso word, so the whole quote is the prefix.
        assert_eq!(r2_first_proviso_word("예술단 단원은 공포한 날부터 시행한다."), None);
        // A relative period is not the promulgation-day form.
        assert!(!r2_prefix_date(
            "이 조례는 공포한 날부터 3개월이 경과한 날부터 시행하되, ",
            make_date(2011, 4, 15).unwrap(),
            make_date(2011, 4, 15)
        ));
        assert!(r2_prefix_date("이 조례는 공포한 날 시행하되, ", make_date(2011, 4, 15).unwrap(), make_date(2011, 4, 15)));
    }

    #[test]
    fn t15_a_place_outside_the_own_section_keeps_the_former_result() {
        let text = "부칙 (2010.1.1.) 이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2010년 7월 1일부터 시행한다.";
        let quote = "이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2010년 7월 1일부터 시행한다.";
        let one = ordinance("800015", "20110415", "일부개정", text);
        let llm = ledger(&[(&one, "promulgation_day", "2011-04-15", quote, None)]);
        assert!(codes(&one, Some(&llm)).contains("own-section-unconfirmed"), "{:?}", codes(&one, Some(&llm)));
        kept(std::slice::from_ref(&one), Some(&llm), "800015");
    }

    #[test]
    fn t16_a_repeal_takes_no_parser_date() {
        let one = ordinance(
            "800016",
            "20110415",
            "폐지",
            &own_last("이 조례는 공포한 날부터 시행한다. 다만, 제3조의 개정규정은 2011년 7월 1일부터 시행한다."),
        );
        assert!(codes(&one, None).contains("repeal-kind"), "{:?}", codes(&one, None));
        kept(std::slice::from_ref(&one), None, "800016");
        // The LLM path does not take a repeal as a confirmed repeal, so it applies.
        let mut llm_one = the_808395();
        llm_one.amendment = "폐지".to_owned();
        llm_one.repeal = true;
        let llm = ledger(&[(&llm_one, "promulgation_day", "2011-04-15", T1_QUOTE, Some(T1_PROVISO))]);
        let plan = build(std::slice::from_ref(&llm_one), true, Some(&llm));
        assert_eq!(date(found(&plan, "808395")), ("llm", Some("2011-04-15")));
    }

    #[test]
    fn t20a_t20c_the_gate_withdraws_an_llm_result_when_copies_differ() {
        let one = the_808395();
        let mut other = ordinance(
            "808395",
            "20110415",
            "일부개정",
            "부칙 (2011.4.15.) 이 조례는 2011년 5월 1일부터 시행한다.",
        );
        other.category = "규칙".to_owned();
        other.source_path = "808395-b.xml".to_owned();
        let llm = ledger(&[
            (&one, "promulgation_day", "2011-04-15", T1_QUOTE, Some(T1_PROVISO)),
            (&other, "explicit_date", "2011-05-01", "이 조례는 2011년 5월 1일부터 시행한다.", None),
        ]);
        let sources = [one, other];
        let plan = build(&sources, true, Some(&llm));
        assert!(plan.rule2_withdrawn().is_empty());
        kept(&sources, Some(&llm), "808395");
    }

    #[test]
    fn t20d_a_next_revision_of_the_same_day_withdraws_the_rule_2_date() {
        let one = the_808395();
        let next = ordinance("808396", "20110415", "일부개정", "부칙 (2011.4.15.) 이 조례는 공포한 날부터 시행한다.");
        let llm = ledger(&[(&one, "promulgation_day", "2011-04-15", T1_QUOTE, Some(T1_PROVISO))]);
        let sources = [one, next];
        kept(&sources, Some(&llm), "808395");
    }

    #[test]
    fn t22_other_datasets_and_valid_source_dates_are_unchanged() {
        let mut one = ordinance("800022", "20110415", "일부개정", &own_last("이 조례는 공포한 날부터 시행한다. 다만, 제3조의 개정규정은 2011년 7월 1일부터 시행한다."));
        let admrule = resolve_rule2("admrules", &one, true, None).unwrap();
        assert!(admrule.1.is_empty() && !decided(&admrule.0));
        one.enforcement = "20110501".to_owned();
        kept(std::slice::from_ref(&one), None, "800022");
        one.enforcement = "99991231".to_owned();
        one.copy_conflict = Some("test".to_owned());
        kept(std::slice::from_ref(&one), None, "800022");
    }

    #[test]
    fn t10_proviso_forms_of_the_detection_keep_the_main_date() {
        for (own, proviso) in [
            ("이 조례는 공포한 날부터 시행한다.(다만, 제3조는 2011년 7월 1일부터 시행한다.)", "다만, 제3조는 2011년 7월 1일부터 시행한다.)"),
            ("이 조례는 공포한 날부터 시행한다. 단， 제3조는 2011. 7. 1.부터 시행한다.", "단， 제3조는 2011. 7. 1.부터 시행한다."),
            ("이 조례는 공포한 날 시행한다. 단 제3조는 2011년 7월 1일부터 시행한다.", "단 제3조는 2011년 7월 1일부터 시행한다."),
        ] {
            let one = ordinance("800010", "20110415", "일부개정", &own_last(own));
            let plan = build(std::slice::from_ref(&one), true, None);
            let got = found(&plan, "800010");
            assert_eq!(date(got), ("confirmed", Some("2011-04-15")), "{own} {:?}", got.date_evidence);
            let lines = timing(got);
            assert!(
                lines.as_array().is_some_and(|all| all.iter().any(|line| line.as_str().unwrap().contains(proviso))),
                "{own} {lines}"
            );
        }
        // Without a full stop the proviso ends before the next article.
        let text = "다만, 제3조는 2011년 7월 1일부터 시행한다\n제2조(경과조치) 종전 규정에 따른다.";
        let at = text.find("다만").unwrap();
        let (from, to) = r2_proviso_span(text, at);
        assert_eq!(&text[from..to], "다만, 제3조는 2011년 7월 1일부터 시행한다\n");
    }

    #[test]
    fn t25_a_repeal_and_enact_revision_read_as_a_repeal_takes_no_parser_date() {
        let text = "부칙\n이 조례는 공포한 날부터 시행한다. 다만, 제5조의 규정은 2007년 7월 1일부터 시행한다.";
        let mut one = ordinance("800025", "20061018", "폐지제정", text);
        one.repeal = true;
        kept(std::slice::from_ref(&one), None, "800025");
    }

    #[test]
    fn t27_the_dedup_rule_keeps_one_line_in_both_directions() {
        let mut lines = vec!["제7조제2항은 2011년 1월 1일부터 적용한다".to_owned()];
        r2_merge(&mut lines, &["단 제7조제2항은 2011년 1월 1일부터 적용한다.".to_owned()]);
        assert_eq!(lines, ["단 제7조제2항은 2011년 1월 1일부터 적용한다."]);
        // The line form before compiler#35; the merge rule keeps the line that holds the sentence.
        let mut lines = vec!["제1조(시행일) . 단, 제5조는 2009년 7월 1일부터 시행한다.".to_owned()];
        r2_merge(&mut lines, &["단, 제5조는 2009년 7월 1일부터 시행한다.".to_owned()]);
        assert_eq!(lines, ["제1조(시행일) . 단, 제5조는 2009년 7월 1일부터 시행한다."]);
        let mut lines = Vec::new();
        r2_merge(&mut lines, &["단 제3조는 따로 정한다.".to_owned(), "단 제3조는 따로 정한다".to_owned()]);
        assert_eq!(lines.len(), 1);
    }

    /// A rule (category 규칙) whose addendum names "이 조례", as 808395.
    fn rule_named(revision: &str, text: &str) -> SourceRevision {
        let mut one = ordinance(revision, "20110415", "일부개정", text);
        one.category = "규칙".to_owned();
        one
    }

    #[test]
    fn t17_labels_after_the_text_keep_the_former_result() {
        let one = with_parts(
            "800017",
            "20110415",
            "일부개정",
            "<조문><조><조내용><![CDATA[부칙 <2010.1.1> 이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.\n부칙 <2011.4.15>\n]]></조내용></조></조문>",
        );
        assert!(codes(&one, None).contains("proviso-labels-follow-text"));
        kept(std::slice::from_ref(&one), None, "800017");
    }

    #[test]
    fn t19_llm_path_condition_b_codes_keep_the_former_result() {
        let quotation = rule_named(
            "800191",
            "부칙 (2011.4.15.)\n제1조(시행일) 이 조례는 공포한 날부터 시행한다.\n제2조(다른 조례의 개정) 「나」 부칙 제1조를 다음과 같이 한다.\n“제1조 이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.”",
        );
        let other = rule_named(
            "800192",
            "부칙 (2011.4.15.)\n이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.\n이 조례는 2012년 1월 1일부터 시행한다.",
        );
        let missing = rule_named("800193", "부칙 (2011.4.15.)\n이 조례는 공포한 날부터 시행한다.");
        for (one, quote, proviso, code) in [
            (&quotation, "이 조례는 공포한 날부터 시행한다.", None, "proviso-in-quotation"),
            (&quotation, "이 조례는 공포한 날부터 시행한다.", None, "proviso-text-missing"),
            (
                &other,
                "이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.",
                None,
                "other-blocking-remains",
            ),
            (
                &missing,
                "이 조례는 공포한 날부터 시행한다.",
                Some("다만, 제2조는 2012년 1월 1일부터 시행한다."),
                "proviso-quote-unverified",
            ),
        ] {
            let llm = ledger(&[(one, "promulgation_day", "2011-04-15", quote, proviso)]);
            assert!(codes(one, Some(&llm)).contains(code), "{code} {:?}", codes(one, Some(&llm)));
            kept(std::slice::from_ref(one), Some(&llm), &one.revision);
        }
    }

    /// Two copies of one revision: the first dated by the rule 2 parser path, the second by an
    /// LLM judgment. The copies do not carry the same approval, so the gate withholds both.
    fn mixed_copies(revision: &str) -> ([SourceRevision; 2], LlmLedger) {
        let one = ordinance(
            revision,
            "20110415",
            "일부개정",
            &own_last("이 조례는 공포한 날부터 시행한다. 다만, 제3조의 개정규정은 2011년 7월 1일부터 시행한다."),
        );
        let mut other = rule_named(revision, "부칙 (2011.4.15.)\n이 조례는 공포한 날부터 시행한다.");
        other.source_path = format!("{revision}-b.xml");
        let llm = ledger(&[(&other, "promulgation_day", "2011-04-15", "이 조례는 공포한 날부터 시행한다.", None)]);
        ([one, other], llm)
    }

    #[test]
    fn t20b_the_gate_withdraws_the_rule_2_parser_result() {
        let (sources, llm) = mixed_copies("800202");
        let first = DatePlan::from_sources_excluding(
            "ordinances",
            true,
            sources.to_vec().into_iter().map(Ok),
            true,
            Some(&llm),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(first.rule2_withdrawn().len(), 1, "{:?}", found(&first, "800202").date_evidence);
        kept(&sources, Some(&llm), "800202");
    }

    #[test]
    fn t20e_the_default_mode_repeats_the_plan_as_well() {
        let (sources, llm) = mixed_copies("800205");
        let plan = build(&sources, false, Some(&llm));
        assert!(plan.rule2_withdrawn().is_empty());
        assert!(!decided(found(&plan, "800205")));
    }

    #[test]
    fn t20f_rule_1_and_rule_2_exclusions_meet_in_one_round() {
        use super::own_addendum_tests::{LABELS, PUBLICATION, cumulative, plain, previous};
        let (copies, llm) = mixed_copies("400");
        let mut sources = vec![
            previous(),
            cumulative("200", PUBLICATION, &LABELS),
            plain("300", "20070625", "20070701"),
        ];
        sources.extend(copies);
        let first = DatePlan::from_sources_excluding(
            "ordinances",
            true,
            sources.clone().into_iter().map(Ok),
            true,
            Some(&llm),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert!(!first.replay_violations().is_empty());
        assert!(!first.rule2_withdrawn().is_empty());
        let plan = build(&sources, true, Some(&llm));
        assert!(plan.replay_violations().is_empty() && plan.rule2_withdrawn().is_empty());
        assert!(!own_addendum_applied(found(&plan, "200")));
        assert!(!decided(found(&plan, "400")));
        disk_plan_tests::compare_with("ordinances", sources, Some(&llm));
    }

    /// The 804765 form of rule 1 with a proviso in its last labelled section.
    fn rule1_with_proviso(revision: &str) -> SourceRevision {
        use super::own_addendum_tests::{LABELS, PUBLICATION, addendum, rule, sections};
        let text = sections(&LABELS);
        let text = text.trim_end().to_owned() + " 다만, 제3조는 1999년 1월 1일부터 시행한다.\n";
        rule(revision, PUBLICATION, "99991231", &addendum(PUBLICATION, revision, &text))
    }

    #[test]
    fn t23_rule_1_goes_first() {
        use super::own_addendum_tests::previous;
        let sources = [previous(), rule1_with_proviso("200")];
        // No label of a rule 1 revision is its own, so rule 2 gives it no date (design-u2-v2 2,
        // v5 5.2 condition 6): the conditions do not overlap and the plan has rule 1 only.
        let found_codes = codes(&sources[1], None);
        assert!(
            found_codes.contains("own-section-unconfirmed") || found_codes.contains("no-date-after-proviso"),
            "{found_codes:?}"
        );
        let plan = build(&sources, true, None);
        let got = found(&plan, "200");
        assert!(own_addendum_applied(got), "{:?}", got.date_evidence);
        assert!(!decided(got));
    }

    #[test]
    fn t24_a_rule_1_revision_out_by_the_replay_order_takes_no_rule_2() {
        use super::own_addendum_tests::{plain, previous};
        let sources = [previous(), rule1_with_proviso("200"), plain("300", "20070625", "20070701")];
        assert!(codes(&sources[1], None).contains("own-section-unconfirmed") || codes(&sources[1], None).contains("no-date-after-proviso"));
        let plan = build(&sources, true, None);
        let got = found(&plan, "200");
        assert!(!own_addendum_applied(got));
        assert!(!decided(got));
    }

    #[test]
    fn t26_a_judgment_with_the_proviso_date_is_not_the_main_date() {
        let one = the_808395();
        let llm = ledger(&[(&one, "explicit_date", "2011-07-01", T1_QUOTE, Some(T1_PROVISO))]);
        assert!(codes(&one, Some(&llm)).contains("main-date-not-confirmed"));
        kept(std::slice::from_ref(&one), Some(&llm), "808395");
    }


    const MAIN_AND_PART: &str =
        "이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.";

    /// The path of the date of the rerun chain with rule 2 (design-v5 5.3).
    fn rerun_path(source: &SourceRevision) -> Option<&'static str> {
        r2_scope(R2Mode::Full, || resolve_rules_base("ordinances", source, true, None))
            .0
            .unwrap()
            .gate
            .path
    }

    /// Addendum units of a revision, each with its promulgation date label.
    fn units(revision: &str, amendment: &str, items: &[(&str, &str)]) -> SourceRevision {
        let units: String = items
            .iter()
            .map(|(label, text)| {
                format!("<부칙단위><부칙공포일자>{label}</부칙공포일자><부칙내용><![CDATA[{text}]]></부칙내용></부칙단위>")
            })
            .collect();
        let parts = format!(
            "<조문><조><조내용>제1조(목적) 이 조례는 운영을 정한다.</조내용></조></조문><부칙>{units}</부칙>"
        );
        with_parts(revision, "20110415", amendment, &parts)
    }

    fn changed(one: &SourceRevision, path: &str, date_value: &str) {
        assert_eq!(without_rule2(one, None).status, "unresolved", "{}", one.revision);
        assert_eq!(rerun_path(one), Some(path), "{}", one.revision);
        let plan = build(std::slice::from_ref(one), true, None);
        let got = found(&plan, &one.revision);
        assert_eq!(date(got), ("confirmed", Some(date_value)), "{} {:?}", one.revision, got.date_evidence);
        assert!(decided(got), "{}", one.revision);
        assert_eq!(timing(got).as_array().map(Vec::len), Some(1), "{}", one.revision);
    }

    #[test]
    fn t04_a_proviso_over_two_lines_takes_the_parser_date_and_not_the_judgment() {
        let proviso = "다만, 제68조 내지 제70조의 수입대체경비\n　 와 제126조제3항의 지출증빙서 지출일자순 편철은 2005년 1월 1일부터 시행한다.";
        // 1174626: the own section has the article heading and a transitional article after it.
        let text = format!("부칙 (2001.06.25) 이 규칙은 공포한 날부터 시행한다.\n부칙 (2004.10.30) 제1조(시행일) 이 규칙은 공포한 날부터 시행한다. {proviso}\n제2조(경과조치) 이 규칙 시행당시 보유중인 종전의 규정에 의한 서식은 이를 공포 후 3개월이\n　 경과한 날까지 이 규칙에 의한 서식과 병용하여 사용할 수 있다.\n");
        let mut one = ordinance("800004", "20041030", "일부개정", &text);
        one.category = "규칙".to_owned();
        let quote = format!("제1조(시행일) 이 규칙은 공포한 날부터 시행한다. {proviso}");
        let llm = ledger(&[(&one, "promulgation_day", "2004-10-30", &quote, Some(proviso))]);
        // Without rule 2 the plan withholds the judgment for the proviso (as main did).
        let off = DatePlan::from_sources_excluding(
            "ordinances",
            true,
            [Ok(one.clone())],
            true,
            Some(&llm),
            &BTreeSet::new(),
            &BTreeSet::from([(one.identity.clone(), one.revision.clone())]),
        )
        .unwrap();
        assert_eq!(date(found(&off, "800004")), ("unresolved", None));
        let plan = build(std::slice::from_ref(&one), true, Some(&llm));
        let got = found(&plan, "800004");
        assert_eq!(date(got), ("confirmed", Some("2004-10-30")), "{:?}", got.date_evidence);
        assert!(got.date_evidence["llm_not_applied"].is_object(), "{:?}", got.date_evidence);
        assert!(decided(got));
        // One line holds the whole proviso; the fragment of the second line is not kept apart.
        let lines = timing(got);
        let lines = lines.as_array().unwrap();
        assert_eq!(lines.len(), 1, "{lines:?}");
        let line = lines[0].as_str().unwrap();
        assert!(line.contains("제68조") && line.ends_with("2005년 1월 1일부터 시행한다."), "{line}");
    }

    #[test]
    fn t06_a_clause_block_of_one_part_takes_the_date_of_its_main_sentence() {
        // A block without a heading, and a block whose first heading has no text before it.
        changed(&ordinance("800061", "20110415", "제정", MAIN_AND_PART), "P4", "2011-04-15");
        let headed = format!("부칙\n{MAIN_AND_PART}");
        changed(&ordinance("800062", "20110415", "제정", &headed), "P4", "2011-04-15");
    }

    #[test]
    fn t07_a_single_addendum_label_takes_the_date_of_its_main_sentence() {
        let text = format!("부칙 <2011.4.15>\n{MAIN_AND_PART}");
        changed(&ordinance("800007", "20110415", "일부개정", &text), "P3", "2011-04-15");
    }

    #[test]
    fn t08_the_unit_label_confirms_a_unit_without_a_heading() {
        let earlier = "이 조례는 공포한 날부터 시행한다.";
        let one = units("800008", "일부개정", &[("20100101", earlier), ("20110415", MAIN_AND_PART)]);
        changed(&one, "P4", "2011-04-15");
        let headed = format!("부칙\n{MAIN_AND_PART}");
        let one = units("800081", "일부개정", &[("20100101", earlier), ("20110415", &headed)]);
        changed(&one, "P4", "2011-04-15");
    }

    #[test]
    fn t18_a_clause_block_of_two_parts_keeps_the_former_result() {
        let earlier = "이 조례는 공포한 날부터 시행한다.";
        let two = format!("부칙\n{earlier}\n부칙\n{MAIN_AND_PART}");
        let one = units("800018", "일부개정", &[("20100101", earlier), ("20110415", &two)]);
        assert!(codes(&one, None).contains("clause-block-multi-section"));
        kept(std::slice::from_ref(&one), None, "800018");
    }

    #[test]
    fn t21_a_rerun_without_a_date_keeps_the_former_result() {
        let text = "이 조례는 공포 후 1개월이 경과한 날부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.";
        let one = ordinance("800021", "20110415", "제정", text);
        assert!(codes(&one, None).contains("no-date-after-proviso"), "{:?}", codes(&one, None));
        kept(std::slice::from_ref(&one), None, "800021");
    }

    #[test]
    fn t22_registered_and_protected_revisions_are_unchanged() {
        // The LLM protection list of the repository; some of its revisions are also registered.
        let protected: Vec<String> = serde_json::from_str::<Value>(include_str!("../data/llm-protected-revisions.json"))
            .unwrap()["revisions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["dataset"] == "ordinances")
            .map(|item| item["revision"].as_str().unwrap().to_owned())
            .collect();
        let mut reached = 0;
        for revision in &protected {
            let one = ordinance(revision, "20110415", "일부개정", &own_last("이 조례는 공포한 날부터 시행한다. 다만, 제3조의 개정규정은 2011년 7월 1일부터 시행한다."));
            if codes(&one, None).contains("protected") {
                reached += 1;
            }
            kept(std::slice::from_ref(&one), None, revision);
        }
        assert!(reached > 0, "no protected revision reached the parser check");
    }

    #[test]
    fn t28_an_explicit_main_date_stays_the_date_at_every_parser_point() {
        // 788769 form: the main sentence names a date and the proviso names the promulgation day.
        let main = "이 조례는 2011년 5월 1일부터 시행한다. 다만, 제3조는 공포한 날부터 시행한다.";
        let earlier = "이 조례는 공포한 날부터 시행한다.";
        for one in [
            ordinance("800281", "20110415", "제정", main),
            ordinance("800282", "20110415", "제정", &format!("부칙\n{main}")),
            units("800283", "일부개정", &[("20100101", earlier), ("20110415", main)]),
            ordinance("800284", "20110415", "일부개정", &own_last(main)),
            ordinance("800285", "20110415", "일부개정", &format!("부칙 <2011.4.15>\n{main}")),
        ] {
            let plan = build(std::slice::from_ref(&one), true, None);
            let got = found(&plan, &one.revision);
            assert_eq!(date(got), ("confirmed", Some("2011-05-01")), "{} {:?}", one.revision, got.date_evidence);
            assert!(decided(got), "{}", one.revision);
        }
    }

    #[test]
    fn t13_a_proviso_passed_where_no_date_comes_from_counts_as_well() {
        // The target section (P2) passes the proviso and the date comes from another block (P4)
        // that has no proviso.
        let passed = "부칙\n이 조례는 2011년 5월 1일부터 시행한다. 다만, 이 조례 시행 전의 행위는 종전에 따른다.";
        let dated = "이 조례는 공포한 날부터 시행한다.";
        let one = units("800132", "일부개정", &[("20100101", passed), ("20110415", dated)]);
        assert!(codes(&one, None).contains("proviso-whole-or-no-part"), "{:?}", codes(&one, None));
        kept(std::slice::from_ref(&one), None, "800132");
    }

    #[test]
    fn t14_a_main_sentence_read_into_the_proviso_or_a_quote_inside_it_confirms_no_date() {
        // The reader range runs into the proviso: the sentence counts as unread, and the part
        // before the proviso does not give the judgment date.
        let text = "부칙 (2011.4.15.) 이 조례는 공포한 날부터 시행하되, 단 제7조제2항은 2011년 1월 1일부터 시행한다.";
        let quote = "이 조례는 공포한 날부터 시행하되, 단 제7조제2항은 2011년 1월 1일부터 시행한다.";
        let proviso = "단 제7조제2항은 2011년 1월 1일부터 시행한다.";
        let one = rule_named("800141", text);
        let llm = ledger(&[(&one, "explicit_date", "2011-01-01", quote, Some(proviso))]);
        assert!(codes(&one, Some(&llm)).contains("main-date-not-confirmed"));
        kept(std::slice::from_ref(&one), Some(&llm), "800141");
        // A quote that starts inside the proviso confirms no main date, even with one date.
        let one = rule_named("800142", T1);
        let inside = "제3조제5항은 2011년 7월 1일부터 시행한다.";
        let llm = ledger(&[(&one, "explicit_date", "2011-07-01", inside, None)]);
        assert!(codes(&one, Some(&llm)).contains("main-date-not-confirmed"));
        kept(std::slice::from_ref(&one), Some(&llm), "800142");
        let at = T1.find("제3조제5항").unwrap();
        assert!(r2_starts_in_proviso(T1, 0, at));
        assert!(!r2_starts_in_proviso(T1, 0, T1.find("이 조례").unwrap()));
        // "예술단 단원": a word that ends in 단 before a word in 단 starts no proviso.
        let art = "예술단 단원은 2011년 7월 1일부터 위촉한다.";
        assert!(!r2_starts_in_proviso(art, 0, art.find("2011").unwrap()));
    }

    #[test]
    fn t15_sections_that_are_not_confirmed_as_own_keep_the_former_result() {
        let part = "이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.";
        // An unlabeled section next to other label evidence, even for an enactment.
        for amendment in ["일부개정", "제정"] {
            let text = format!("부칙 (2010.1.1.) 이 조례는 공포한 날부터 시행한다.\n부칙\n{part}\n");
            let one = ordinance("800151", "20110415", amendment, &text);
            kept(std::slice::from_ref(&one), None, "800151");
        }
        // An unreadable label.
        // An unreadable label and a label of another revision, with an explicit main date that the
        // target section (P2) reads.
        let explicit = "이 조례는 2011년 5월 1일부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.";
        for (revision, label) in [("800152", "(2011. 4. )"), ("800154", "(2010.1.1.)")] {
            let one = ordinance(revision, "20110415", "일부개정", &format!("부칙 {label} {explicit}"));
            assert!(codes(&one, None).contains("own-section-unconfirmed"), "{revision} {:?}", codes(&one, None));
            kept(std::slice::from_ref(&one), None, revision);
        }
        let one = ordinance("800155", "20110415", "일부개정", &format!("부칙 (2011.4.15.) {explicit}"));
        let plan = build(std::slice::from_ref(&one), true, None);
        assert_eq!(date(found(&plan, "800155")), ("confirmed", Some("2011-05-01")));
        // The quote is in two sections and one of them belongs to another revision.
        let text = format!("부칙 (2010.1.1.) {T1_QUOTE}\n부칙 (2011.4.15.) {T1_QUOTE}\n");
        let one = rule_named("800153", &text);
        let llm = ledger(&[(&one, "promulgation_day", "2011-04-15", T1_QUOTE, Some(T1_PROVISO))]);
        assert!(codes(&one, Some(&llm)).contains("own-section-unconfirmed"), "{:?}", codes(&one, Some(&llm)));
        kept(std::slice::from_ref(&one), Some(&llm), "800153");
    }

    #[test]
    fn t22_no_promulgation_date_and_the_omitted_proviso_mark_are_unchanged() {
        let part = "이 조례는 공포한 날부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.";
        let mut one = ordinance("800221", "20110415", "일부개정", &own_last(part));
        one.promulgation = String::new();
        kept(std::slice::from_ref(&one), None, "800221");
        // An undated revision stays undated although the rerun chain reads an explicit date.
        let one = ordinance("800223", "", "제정", "이 조례는 2011년 5월 1일부터 시행한다. 다만, 제3조는 2011년 7월 1일부터 시행한다.");
        assert_eq!(without_rule2(&one, None).status, "undated");
        kept(std::slice::from_ref(&one), None, "800223");
        // "<단서생략>" is not a proviso: the former result stays, without the decision.
        let one = ordinance("800222", "20110415", "일부개정", &own_last("이 조례는 공포한 날부터 시행한다. <단서생략>"));
        kept(std::slice::from_ref(&one), None, "800222");
        assert_eq!(date(&without_rule2(&one, None)).0, "confirmed");
    }

    #[test]
    fn t29_a_timing_line_keeps_only_the_sentence_after_the_main_sentence() {
        // compiler#35 (MST 669104, 1138933): the heading and the full stop of the removed main
        // sentence do not stay in the line.
        let proviso = "단, 제4조제1호 및 제2호에 대하여는 2011.7.1부터 시행한다.";
        let own = format!("제1조(시행일) 이 조례는 공포한 날로부터 시행한다. {proviso}\n제2조(다른 조례의 개정) 생략");
        let one = ordinance("800229", "20110415", "일부개정", &own_last(&own));
        let plan = build(std::slice::from_ref(&one), true, None);
        let got = found(&plan, "800229");
        assert_eq!(date(got), ("confirmed", Some("2011-04-15")), "{:?}", got.date_evidence);
        assert_eq!(timing(got), json!([proviso]));
        assert!(decided(got));
        // A sentence that is no proviso gets the same cut without rule 2.
        let sentence = "제3조는 2011년 7월 1일부터 적용한다.";
        let own = format!("제1조(시행일) 이 조례는 공포한 날부터 시행한다. {sentence}");
        let one = ordinance("800230", "20110415", "일부개정", &own_last(&own));
        let got = without_rule2(&one, None);
        assert_eq!(date(&got), ("confirmed", Some("2011-04-15")), "{:?}", got.date_evidence);
        assert_eq!(timing(&got), json!([sentence]));
    }
}
