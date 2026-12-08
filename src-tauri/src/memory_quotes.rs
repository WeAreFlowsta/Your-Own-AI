//! The quote check, and the line under a reply.
//!
//! When a reply finishes, every quotation in it is looked for in what the
//! AI was given for that turn. No model: the reply's quoted spans are
//! compared with the given passages after folding case, spacing and the
//! kinds of quotation mark, allowing for a slip or two in the copying.
//! The result says which passages were quoted (the line under the reply,
//! the highlight in the panel) and which quotes are in nothing that was
//! given (they are marked).

use crate::memory_block::{GivenRecord, WhyNot};
use serde::Serialize;

/// A quotation shorter than this is a word or a name, not a quote.
const QUOTE_AT_LEAST: usize = 12;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuoteCheck {
    /// For each given passage, in order: did the reply quote it?
    pub quoted: Vec<bool>,
    /// Quotations found in nothing that was given, as the reply wrote them.
    pub not_given: Vec<String>,
    /// How many quotations the reply held.
    pub quotes: usize,
}

/// Case, spacing and typographic marks folded away.
fn fold(text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    let mut space = true;
    for c in text.chars() {
        let c = match c {
            '\u{2018}' | '\u{2019}' | '\u{201B}' | '`' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{00AB}' | '\u{00BB}' => '"',
            '\u{2013}' | '\u{2014}' | '\u{2212}' => '-',
            '\u{00A0}' => ' ',
            c => c,
        };
        if c.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.extend(c.to_lowercase());
            space = false;
        }
    }
    while out.last() == Some(&' ') {
        out.pop();
    }
    out
}

/// The quotations in a reply: what stands between double quotation marks,
/// straight or curly. A quotation the reply shortened with "..." is its
/// pieces. Only pieces long enough to be a quote are kept.
pub(crate) fn quotations(reply: &str) -> Vec<String> {
    let chars: Vec<char> = reply.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let close = match chars[i] {
            '"' => '"',
            '\u{201C}' => '\u{201D}',
            '\u{00AB}' => '\u{00BB}',
            _ => {
                i += 1;
                continue;
            }
        };
        let Some(len) = chars[i + 1..].iter().position(|c| *c == close) else { break };
        let end = i + 1 + len;
        let inside: String = chars[i + 1..end].iter().collect();
        // A quotation stays within its paragraph: a mark with a blank line
        // before its partner is not the start of one.
        if inside.contains("\n\n") {
            i += 1;
            continue;
        }
        for piece in inside.split("...").flat_map(|p| p.split('\u{2026}')) {
            let piece = piece.trim().trim_end_matches(['.', ',', ';', ':', '!', '?']).trim();
            if piece.chars().count() >= QUOTE_AT_LEAST {
                out.push(piece.to_string());
            }
        }
        i = end + 1;
    }
    out
}

/// Is `needle` in `hay`, allowing `slips` single-character edits? (The
/// fewest edits over every place it could start.)
fn found_within(needle: &[char], hay: &[char], slips: usize) -> bool {
    if needle.is_empty() {
        return true;
    }
    if hay.len() + slips < needle.len() {
        return false;
    }
    // Sellers: a row per character of the needle, free to start anywhere.
    // A slip is a letter or a mark; a figure is never one ("$60" is not
    // "$90"), so an edit that touches a digit costs more than any quote
    // is allowed.
    let never = slips + 1;
    let cost = |c: char| if c.is_ascii_digit() { never } else { 1 };
    let mut prev = vec![0usize; hay.len() + 1];
    for (i, n) in needle.iter().enumerate() {
        let mut row = vec![(i + 1).min(never * 2); hay.len() + 1];
        row[0] = prev[0].saturating_add(cost(*n));
        for j in 1..=hay.len() {
            let h = hay[j - 1];
            let swap = if *n == h { 0 } else { cost(*n).max(cost(h)) };
            row[j] = (prev[j].saturating_add(cost(*n))).min(row[j - 1].saturating_add(cost(h))).min(prev[j - 1].saturating_add(swap));
        }
        prev = row;
    }
    prev.iter().min().copied().unwrap_or(usize::MAX) <= slips
}

/// How many slips a quotation of this length may hold: none in a short
/// one, one per forty characters after that, three at most.
fn slips_for(len: usize) -> usize {
    if len < 20 { 0 } else { (len / 40 + 1).min(3) }
}

/// Check a reply's quotations against the passages it was given (each
/// passage as the text the model saw).
pub(crate) fn check(reply: &str, given: &[String]) -> QuoteCheck {
    let passages: Vec<Vec<char>> = given.iter().map(|g| fold(g)).collect();
    let mut quoted = vec![false; given.len()];
    let mut not_given = Vec::new();
    let quotes = quotations(reply);
    for q in &quotes {
        let needle = fold(q);
        let slips = slips_for(needle.len());
        let mut anywhere = false;
        for (i, p) in passages.iter().enumerate() {
            if found_within(&needle, p, slips) {
                quoted[i] = true;
                anywhere = true;
            }
        }
        if !anywhere {
            not_given.push(q.clone());
        }
    }
    QuoteCheck { quoted, not_given, quotes: quotes.len() }
}

/// A quotation shorter than this (letters and figures, folded) keeps
/// nothing: a few words are not a decision or a detail.
const KEEP_AT_LEAST: usize = 20;

/// Are these words, wherever they stand in the conversation, a question
/// that was asked there? A question repeated back settles nothing and is
/// not kept: what is kept is read later as something that is so.
fn only_asked(needle: &[char], said: &[char]) -> bool {
    if needle.last() == Some(&'?') {
        return true;
    }
    let mut found = false;
    for at in 0..=said.len().saturating_sub(needle.len()) {
        if said[at..].starts_with(needle) {
            found = true;
            let after = said[at + needle.len()..].iter().find(|c| !matches!(c, '"' | '\'' | ' ' | ')' | '*' | '_'));
            if after != Some(&'?') {
                return false;
            }
        }
    }
    found
}

/// What a reply's quotations keep: for each exchange it was given and
/// quoted word for word (no slip at all), the longest such quotation and
/// the place of the found message. The words must be the conversation's
/// own: a quotation of the passage's heading (its date and title) keeps
/// nothing.
pub(crate) fn quoted_exactly(reply: &str, given: &GivenRecord, texts: &[String]) -> Vec<(crate::memory_block::Ptr, String)> {
    let quotes = quotations(reply);
    let mut out = Vec::new();
    for (e, text) in given.exchanges.iter().zip(texts) {
        let said = fold(text.split_once('\n').map_or(text.as_str(), |(_, lines)| lines));
        let best = quotes
            .iter()
            .filter(|q| {
                let needle = fold(q);
                needle.len() >= KEEP_AT_LEAST && found_within(&needle, &said, 0) && !only_asked(&needle, &said)
            })
            .max_by_key(|q| q.chars().count());
        if let Some(q) = best {
            out.push((e.hit, q.clone()));
        }
    }
    out
}

/// The page's door to the check, when a reply finishes.
#[tauri::command]
pub fn memory_check_quotes(reply: String, given: Vec<String>) -> QuoteCheck {
    check(&reply, &given)
}

/// A finished reply, checked: its quotations against what it was given,
/// the record with each quoted passage marked, and the line it gets.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    pub check: QuoteCheck,
    pub given: Option<GivenRecord>,
    pub line: Option<ReplyLine>,
    /// Offer "Look further": only the closest results were given, and
    /// the reply used none of them.
    pub look_further: bool,
}

/// Is "Look further" worth offering under this reply? Only the closest
/// of what was found was given (to keep the wait short), and either the
/// reply says the answer is not there (it was told to say so, and that
/// they can ask to look further), or it used none of what it was given.
pub(crate) fn offer_further(given: Option<&GivenRecord>, check: &QuoteCheck, reply: &str) -> bool {
    let Some(g) = given.filter(|g| g.search.ran && g.search.closest_only) else { return false };
    let said: String = fold(reply).into_iter().collect();
    // The reply says the answer is not there, in the words it was asked to
    // use or in its own ("there is no record in these exchanges"): a reply
    // that named figures from what it was given while saying so was
    // counted as having used them, and nothing was offered.
    let says_so = ["look further", "closest results", "closest result", "look deeper", "search further"].iter().any(|p| said.contains(p))
        || crate::memory_reply_check::says_not_there(reply);
    let used = check.quoted.iter().any(|q| *q) || g.more.get("used").and_then(serde_json::Value::as_bool) == Some(true);
    says_so || !used
}

/// The page's door when a reply finishes. `texts` are the passages as the
/// model saw them: one per exchange of the record, then the dated lines.
#[tauri::command]
pub fn memory_reply_checked(reply: String, given: Option<GivenRecord>, texts: Vec<String>, question: Option<String>) -> Checked {
    let check = check(&reply, &texts);
    // An answer in the reply's own words that carries a figure or names
    // from what it was given is from memory too: recorded, so the line is
    // the same when the conversation is opened again.
    let took = took_from(&reply, question.as_deref().unwrap_or(""), &texts);
    let given = given.map(|mut g| {
        for (e, q) in g.exchanges.iter_mut().zip(&check.quoted) {
            e.quoted = *q;
        }
        if took {
            g.more.insert("used".into(), serde_json::Value::Bool(true));
        }
        g
    });
    let line = line_for(given.as_ref(), &check, &reply);
    let look_further = offer_further(given.as_ref(), &check, &reply);
    Checked { check, given, line, look_further }
}

/// The words of a text that could only have come from somewhere: figures
/// ("$60", "12.5", "2019") and names (a capital inside a sentence, four
/// letters or more), folded.
fn telling_words(text: &str) -> (std::collections::BTreeSet<String>, std::collections::BTreeSet<String>) {
    let (mut figures, mut names) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    let mut starts_sentence = true;
    for raw in text.split_whitespace() {
        let word: String = raw.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        let ends = raw.ends_with(['.', '!', '?', ':']);
        if !word.is_empty() {
            let letters_and_figures = word.chars().filter(|c| c.is_alphanumeric()).count();
            if word.chars().any(|c| c.is_ascii_digit()) && letters_and_figures >= 2 {
                figures.insert(word.to_lowercase());
            } else if !starts_sentence && word.chars().next().is_some_and(char::is_uppercase) && word.chars().count() >= 4 && word.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '-') {
                names.insert(word.to_lowercase());
            }
        }
        starts_sentence = ends || word.is_empty() && starts_sentence;
    }
    (figures, names)
}

/// The whole date a passage's heading opens with ("[2026-03-02, ...").
fn heading_date(text: &str) -> Option<&str> {
    let d = text.strip_prefix('[')?.get(..10)?;
    let b = d.as_bytes();
    (b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())).then_some(d)
}

/// Did the reply take its answer from what it was given, without quoting
/// it? It did when it carries a figure, or two names, that stand in a
/// passage's own lines and that the question did not already hold; or
/// when it names the whole date of an exchange it was given ("From the
/// 2026-03-02 exchange, ..."), as the rule beside the question asks it to.
pub(crate) fn took_from(reply: &str, question: &str, texts: &[String]) -> bool {
    if texts.iter().filter_map(|t| heading_date(t)).any(|d| reply.contains(d) && !question.contains(d)) {
        return true;
    }
    let (figures, names) = telling_words(reply);
    let asked = question.to_lowercase();
    // The passage's own lines: its heading (date, title) is the app's, not the conversation's.
    let said: Vec<String> = texts.iter().map(|t| t.split_once('\n').map_or(t.as_str(), |(_, lines)| lines).to_lowercase()).collect();
    let stands = |w: &String| !asked.contains(w.as_str()) && said.iter().any(|s| s.split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '\'' || c == '-')).any(|x| x.trim_matches('.') == w));
    figures.iter().any(stands) || names.iter().filter(|n| stands(n)).count() >= 2 || repeats_a_pair(reply, &asked, &said)
}

/// Words of five letters or more that say nothing by themselves.
const PLAIN_WORDS: [&str; 42] = [
    "about", "above", "after", "again", "against", "along", "already", "always", "among", "around", "because", "before", "being", "below", "between", "could", "doing", "during", "every", "first", "going", "might", "never", "often", "other", "others", "really", "should", "since", "still", "their", "there", "these", "thing", "things", "those", "through", "under", "where", "which", "while", "would",
];

/// The words of a text that can tell something: five letters or more, not a
/// plain one; a word that cannot is an empty place, so two telling words
/// with one between them are not a pair.
fn telling_run(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).map(|w| if w.chars().count() >= 5 && !PLAIN_WORDS.contains(&w) { w } else { "" }).collect()
}

/// Does the reply repeat two telling words in a row that stand, in a row,
/// in a passage's own lines, neither of them in the question? ("You wanted
/// a morning train." after "I want a morning train", asked "what were my
/// preferences for the trip?": the answer came from memory though it
/// quotes nothing, 2026-12-09.) `asked` and `said` are lowercase.
fn repeats_a_pair(reply: &str, asked: &str, said: &[String]) -> bool {
    let reply = reply.to_lowercase();
    let asked: std::collections::BTreeSet<&str> = telling_run(asked).into_iter().collect();
    let given: std::collections::BTreeSet<(&str, &str)> = said.iter().flat_map(|s| telling_run(s).windows(2).map(|p| (p[0], p[1])).collect::<Vec<_>>()).filter(|(a, b)| !a.is_empty() && !b.is_empty()).collect();
    telling_run(&reply).windows(2).any(|p| !asked.contains(p[0]) && !asked.contains(p[1]) && given.contains(&(p[0], p[1])))
}

/// The line a recorded reply gets when its conversation is opened again:
/// from the record alone, whose passages carry whether they were quoted.
pub(crate) fn line_from_record(given: Option<&GivenRecord>, reply: &str) -> Option<ReplyLine> {
    let g = given?;
    let check = QuoteCheck { quoted: g.exchanges.iter().map(|e| e.quoted).collect(), not_given: Vec::new(), quotes: 0 };
    line_for(Some(g), &check, reply)
}

/// Does the reply say that a search was made? ("I searched your
/// conversations and found nothing that answers it.")
pub(crate) fn reports_a_search(reply: &str) -> bool {
    let r: String = fold(reply).into_iter().collect();
    ["i searched", "i looked through", "searched your conversations", "searched their conversations", "found nothing", "no conversation mentions", "did not find anything", "didn't find anything", "could not find anything", "couldn't find anything"].iter().any(|p| r.contains(p))
}

/// The line under a reply. One of these, or none.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ReplyLine {
    /// The reply quoted what it was given.
    Given { passages: u32 },
    /// The reply reports a search and quoted nothing.
    QuotedNone { passages: u32 },
    /// Not everything found could be given.
    DidNotFit { given: u32, found: u32 },
    /// Only part of the history is read so far.
    ReadSoFar { found: u32, percent: u8 },
    /// A name in the question is in no conversation.
    NoMention { names: Vec<String> },
    /// The AI answered without a search.
    DidNotLook { why: WhyNot },
    /// Conversations this AI may not use mention it.
    Withheld { conversations: u32 },
}

/// Which line a reply gets, from what it was given and what it quoted.
/// A reply that was given passages and quoted none, and says nothing of a
/// search, gets no line (an ordinary answer is not about memory); what it
/// was given is still one step away, in the reply's details.
pub(crate) fn line_for(given: Option<&GivenRecord>, check: &QuoteCheck, reply: &str) -> Option<ReplyLine> {
    let g = given?;
    let s = &g.search;
    if !s.ran {
        return s.why_not.map(|why| ReplyLine::DidNotLook { why });
    }
    if s.withheld > 0 {
        return Some(ReplyLine::Withheld { conversations: s.withheld });
    }
    if !s.absent_names.is_empty() {
        return Some(ReplyLine::NoMention { names: s.absent_names.clone() });
    }
    if s.read_share < 0.995 {
        return Some(ReplyLine::ReadSoFar { found: s.found, percent: (s.read_share * 100.0).floor().clamp(0.0, 99.0) as u8 });
    }
    if s.given < s.found {
        return Some(ReplyLine::DidNotFit { given: s.given, found: s.found });
    }
    if check.quoted.iter().any(|q| *q) || (s.given > 0 && g.more.get("used").and_then(serde_json::Value::as_bool) == Some(true)) {
        return Some(ReplyLine::Given { passages: s.given });
    }
    if s.given > 0 && reports_a_search(reply) {
        return Some(ReplyLine::QuotedNone { passages: s.given });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory_block::SearchReport;

    fn given() -> Vec<String> {
        vec![
            "[2026-01-20, conversation \"Flour supplier\"]\nAI: Dunmore Grain is the cheaper one, but their delivery is weekly.\nThey said: Then we go with Hartwell Mills. They deliver twice a week.\nAI: Noted: Hartwell Mills from now on.".to_string(),
            "[2026-03-02, conversation \"Delivery\"]\nThey said: Free delivery starts at $60 from Monday March 9.\nAI: Set: $60 from Monday March 9.".to_string(),
        ]
    }

    fn record(search: SearchReport) -> GivenRecord {
        GivenRecord { v: 1, search, ..Default::default() }
    }

    fn ran(found: u32, given: u32) -> SearchReport {
        SearchReport { ran: true, found, given, read_share: 1.0, ..Default::default() }
    }

    #[test]
    fn look_further_is_offered_when_only_the_closest_were_given_and_none_was_used() {
        let closest = |quoted: Vec<bool>| (record(SearchReport { closest_only: true, ..ran(12, 3) }), QuoteCheck { quoted, not_given: Vec::new(), quotes: 0 });
        let (g, c) = closest(vec![false, false, false]);
        assert!(offer_further(Some(&g), &c, "The oven goes on the left."));
        // The reply quoted one of them: it had what it needed.
        let (g, c) = closest(vec![false, true, false]);
        assert!(!offer_further(Some(&g), &c, "On 2026-01-12 you said \"the oven goes on the left\"."));
        // It quoted what it found and says the answer is not among it.
        assert!(offer_further(Some(&g), &c, "The answer is not in the closest results. I did find \"the oven goes on the left\". You can ask me to look further."));
        // Marked as used in the reply's own words.
        let (mut g, c) = closest(vec![false, false, false]);
        g.more.insert("used".into(), serde_json::Value::Bool(true));
        assert!(!offer_further(Some(&g), &c, "The oven goes on the left."));
        // It says the answer is not there in its own words, and names
        // figures from what it was given while saying so.
        let (mut g, c) = closest(vec![false, false, false]);
        g.more.insert("used".into(), serde_json::Value::Bool(true));
        assert!(offer_further(Some(&g), &c, "The search results do not mention a specific price for it. We discussed hot cross buns at $4.50 each, but there is no record in these exchanges of that price."));
        // Everything found was given: there is nothing further to look at.
        let all = record(ran(3, 3));
        assert!(!offer_further(Some(&all), &QuoteCheck { quoted: vec![false; 3], not_given: Vec::new(), quotes: 0 }, "You can ask me to look further."));
        // No search ran, or no record.
        assert!(!offer_further(None, &QuoteCheck { quoted: Vec::new(), not_given: Vec::new(), quotes: 0 }, "x"));
    }

    #[test]
    fn an_answer_in_the_replys_own_words_is_from_memory_when_it_carries_a_figure_or_names_from_it() {
        let g = given();
        assert!(took_from("The free delivery threshold is $60, effective from Monday, March 9.", "What is the free delivery threshold?", &g));
        assert!(took_from("You went with Hartwell Mills in the end, over Dunmore Grain.", "which supplier did we pick?", &g), "two names from a passage");
        assert!(!took_from("A sourdough starter needs feeding every day.", "how do I keep a starter?", &g), "an ordinary answer");
        assert!(!took_from("Yes, $60 is a common threshold.", "is $60 a normal threshold?", &g), "a figure the question already held is not from memory");
        assert!(!took_from("It is 2026 now.", "what year is it?", &g), "a passage's heading (its date and title) is the app's, not the conversation's");
        assert!(!took_from("I would ask Hartwell about it.", "who should I ask?", &g), "one name by itself is not enough");
        assert!(!took_from("", "anything", &g));
        // The whole date of an exchange it was given, in its own words.
        assert!(took_from("From the 2026-03-02 exchange, delivery is free above a set amount from the Monday after.", "when is delivery free?", &g), "the date of a given exchange");
        assert!(!took_from("That was on 2026-03-02.", "what did I say on 2026-03-02?", &g), "a date the question already held");
        assert!(!took_from("Today is 2026-05-01.", "what is the date?", &g), "a date of no exchange given");
        // Recorded on the reply's record, the line is the same when the conversation is opened again.
        let none = QuoteCheck { quoted: vec![false, false], ..Default::default() };
        let mut used = record(ran(2, 2));
        assert_eq!(line_for(Some(&used), &none, "x"), None);
        used.more.insert("used".into(), serde_json::Value::Bool(true));
        assert_eq!(line_for(Some(&used), &none, "x"), Some(ReplyLine::Given { passages: 2 }));
        assert_eq!(line_from_record(Some(&used), "x"), Some(ReplyLine::Given { passages: 2 }));
        let checked = memory_reply_checked("The threshold is $60.".into(), Some(record(ran(2, 2))), g, Some("What is the free delivery threshold?".into()));
        assert_eq!(checked.line, Some(ReplyLine::Given { passages: 2 }));
    }

    #[test]
    fn an_answer_that_repeats_two_telling_words_in_a_row_is_from_memory() {
        let g = vec!["[2026-05-02, Porto trip]\nUser: I'm planning a trip from Lisbon to Porto in May. Two things matter to me: I want a morning train, and I want a quiet hotel.\nAssistant: Here is a simple plan around those two things.".to_string()];
        let q = "What were my two preferences for the Porto trip? Just those two.";
        assert!(took_from("You wanted a morning train.", q, &g));
        assert!(took_from("A quiet hotel, and a train in the morning.", q, &g));
        assert!(!took_from("You wanted a train in the morning.", q, &g), "the two words are not in a row");
        assert!(!took_from("A trip to Porto needs two things planned.", q, &g), "words the question already held");
        assert!(!took_from("There are other things about which I could say more.", q, &g), "plain words tell nothing");
        assert!(!took_from("Trains leave Lisbon every hour.", "when do trains leave?", &g), "an ordinary answer");
    }

    #[test]
    fn quote_found() {
        let reply = "You chose Hartwell Mills. On 2026-01-20 you said: \"Then we go with Hartwell Mills. They deliver twice a week.\"";
        let c = check(reply, &given());
        assert_eq!(c, QuoteCheck { quoted: vec![true, false], not_given: vec![], quotes: 1 });
        assert_eq!(line_for(Some(&record(ran(2, 2))), &c, reply), Some(ReplyLine::Given { passages: 2 }));
    }

    #[test]
    fn quote_with_changed_spacing_found() {
        // Curly marks, another case, a line break, a dropped full stop, one slipped letter.
        let reply = "On March 2 you wrote \u{201C}free delivery  starts at\n$60 from monday march 9\u{201D}, and earlier: \"then we go with Hartwel Mills\".";
        let c = check(reply, &given());
        assert_eq!(c.quoted, vec![true, true]);
        assert!(c.not_given.is_empty(), "{:?}", c.not_given);
        // A quotation shortened in the middle is its two pieces.
        let c = check("\"Dunmore Grain is the cheaper one ... their delivery is weekly\"", &given());
        assert_eq!((c.quotes, c.quoted.clone(), c.not_given.len()), (2, vec![true, false], 0));
    }

    #[test]
    fn invented_quote_marked() {
        let reply = "You said \"we will switch to Brightloaf Mills in April\" on 2026-02-11.";
        let c = check(reply, &given());
        assert_eq!(c.quoted, vec![false, false]);
        assert_eq!(c.not_given, vec!["we will switch to Brightloaf Mills in April"]);
        // A real quote and an invented one in the same reply: each is told apart.
        let c = check("\"Noted: Hartwell Mills from now on.\" and also \"the contract runs for three years\"", &given());
        assert_eq!(c.quoted, vec![true, false]);
        assert_eq!(c.not_given, vec!["the contract runs for three years"]);
        // A short quotation is a name, not a quote; a changed number is not a slip.
        assert_eq!(check("the \"Delivery\" chat", &given()).quotes, 0);
        assert_eq!(check("\"Free delivery starts at $90\"", &given()).not_given.len(), 1);
    }

    #[test]
    fn no_quotes_means_no_line_for_a_local_ai() {
        let poem = "Rain on the bakery roof,\nflour dust in the morning light.";
        let c = check(poem, &given());
        assert_eq!(c, QuoteCheck { quoted: vec![false, false], not_given: vec![], quotes: 0 });
        assert_eq!(line_for(Some(&record(ran(12, 12))), &c, poem), None);
        // No record at all (a reply from before one was kept): no line.
        assert_eq!(line_for(None, &c, poem), None);
        // No block was given (an empty history): no line.
        assert_eq!(line_for(Some(&record(ran(0, 0))), &QuoteCheck::default(), poem), None);
    }

    #[test]
    fn a_reply_that_reports_a_search_and_quotes_nothing_says_so() {
        let reply = "I searched your conversations and found nothing that answers it. What I did find is about flour suppliers.";
        let c = check(reply, &given());
        assert_eq!(line_for(Some(&record(ran(9, 9))), &c, reply), Some(ReplyLine::QuotedNone { passages: 9 }));
        assert!(reports_a_search("I looked through your earlier conversations."));
        assert!(!reports_a_search("Here is a poem about rain."));
    }

    #[test]
    fn each_other_state_has_its_line() {
        let none = QuoteCheck::default();
        let not_run = record(SearchReport { ran: false, why_not: Some(WhyNot::NotEnoughMemory), ..Default::default() });
        assert_eq!(line_for(Some(&not_run), &none, "x"), Some(ReplyLine::DidNotLook { why: WhyNot::NotEnoughMemory }));
        assert_eq!(line_for(Some(&record(SearchReport { withheld: 3, ..ran(4, 4) })), &none, "x"), Some(ReplyLine::Withheld { conversations: 3 }));
        assert_eq!(line_for(Some(&record(SearchReport { absent_names: vec!["Brightloaf".into()], ..ran(4, 4) })), &none, "x"), Some(ReplyLine::NoMention { names: vec!["Brightloaf".into()] }));
        assert_eq!(line_for(Some(&record(SearchReport { read_share: 0.62, ..ran(4, 4) })), &none, "x"), Some(ReplyLine::ReadSoFar { found: 4, percent: 62 }));
        assert_eq!(line_for(Some(&record(ran(12, 2))), &none, "x"), Some(ReplyLine::DidNotFit { given: 2, found: 12 }));
        assert_eq!(serde_json::to_value(ReplyLine::DidNotFit { given: 2, found: 12 }).unwrap(), serde_json::json!({ "kind": "did-not-fit", "given": 2, "found": 12 }));
        assert_eq!(serde_json::to_value(ReplyLine::DidNotLook { why: WhyNot::VaultLocked }).unwrap(), serde_json::json!({ "kind": "did-not-look", "why": "vault_locked" }));
    }

    #[test]
    fn a_checked_reply_marks_the_quoted_passages_in_its_record() {
        use crate::memory_block::{GivenExchange, Ptr};
        let ptr = |s: u32| Ptr { c: 1, s, t: 2, a: 0, b: 10 };
        let mut rec = record(ran(2, 2));
        rec.exchanges = vec![GivenExchange { before: None, hit: ptr(2), after: None, score: 0.7, quoted: false }, GivenExchange { before: None, hit: ptr(0), after: None, score: 0.6, quoted: false }];
        let done = memory_reply_checked("As you said: \"Set: $60 from Monday March 9.\"".into(), Some(rec), given(), None);
        let g = done.given.unwrap();
        assert_eq!((g.exchanges[0].quoted, g.exchanges[1].quoted), (false, true));
        assert_eq!(done.line, Some(ReplyLine::Given { passages: 2 }));
        // More texts than exchanges (a saved note rode along): the record keeps its own length.
        let mut rec = record(ran(3, 3));
        rec.exchanges = vec![GivenExchange { before: None, hit: ptr(2), after: None, score: 0.7, quoted: false }];
        let done = memory_reply_checked("\"Free delivery starts at $60 from Monday March 9.\"".into(), Some(rec), given(), None);
        assert_eq!(done.given.unwrap().exchanges.len(), 1);
        assert_eq!(done.check.quoted, vec![false, true]);
        assert!(memory_reply_checked("no record".into(), None, vec![], None).line.is_none());
        // Opened again later: the same line, from the record alone.
        let done = memory_reply_checked("As you said: \"Set: $60 from Monday March 9.\"".into(), Some({ let mut r = record(ran(2, 2)); r.exchanges = vec![GivenExchange { before: None, hit: ptr(2), after: None, score: 0.7, quoted: false }, GivenExchange { before: None, hit: ptr(0), after: None, score: 0.6, quoted: false }]; r }), given(), None);
        assert_eq!(line_from_record(done.given.as_ref(), "As you said..."), done.line);
        assert_eq!(line_from_record(None, "x"), None);
    }

    #[test]
    fn a_near_match_far_from_the_text_is_not_found() {
        assert!(found_within(&fold("hartwell mills"), &fold("we go with Hartwell Mills now"), 0));
        assert!(found_within(&fold("hartwel mills"), &fold("we go with Hartwell Mills now"), 1));
        assert!(!found_within(&fold("hartwel mils"), &fold("we go with Hartwell Mills now"), 1));
        assert!(!found_within(&fold("a much longer needle than the hay"), &fold("short hay"), 2));
        assert_eq!((slips_for(15), slips_for(25), slips_for(60), slips_for(400)), (0, 1, 2, 3));
    }

    #[test]
    fn only_a_word_for_word_quotation_of_the_conversation_keeps_its_exchange() {
        use crate::memory_block::{GivenExchange, Ptr};
        let ptr = |s: u32| Ptr { c: 1, s, t: 2, a: 0, b: 10 };
        let mut rec = record(ran(2, 2));
        rec.exchanges = vec![GivenExchange { before: None, hit: ptr(2), after: None, score: 0.7, quoted: false }, GivenExchange { before: None, hit: ptr(0), after: None, score: 0.6, quoted: false }];
        let texts = given();
        // Word for word, from the second passage: kept, by its found message.
        let kept = quoted_exactly("You set it in March: \"Set: $60 from Monday March 9.\"", &rec, &texts);
        assert_eq!(kept, vec![(ptr(0), "Set: $60 from Monday March 9".to_string())]);
        // One letter off is still a quotation for the line under the reply, and keeps nothing.
        assert!(check("As you said: \"Set: $60 from Monday Marsh 9.\"", &texts).quoted[1]);
        assert!(quoted_exactly("As you said: \"Set: $60 from Monday Marsh 9.\"", &rec, &texts).is_empty());
        // A few words keep nothing; neither does a reply with no quotation.
        assert!(quoted_exactly("You said \"from Monday\" I think.", &rec, &texts).is_empty());
        assert!(quoted_exactly("The threshold is $60.", &rec, &texts).is_empty());
        // A question that was asked there, repeated back, keeps nothing;
        // the same words also said as a statement do.
        let asked = vec!["[2026-03-03, conversation \"Van\"]\nThey asked: \u{201C}did the free delivery threshold go up?\u{201D}\nAI: Not yet.".to_string()];
        let mut q = record(ran(1, 1));
        q.exchanges = vec![GivenExchange { before: None, hit: ptr(6), after: None, score: 0.7, quoted: false }];
        assert!(quoted_exactly("You asked \"did the free delivery threshold go up\" on March 3.", &q, &asked).is_empty());
        assert!(quoted_exactly("You asked \"did the free delivery threshold go up?\" on March 3.", &q, &asked).is_empty());
        let both = vec![format!("{}\nThey said: the free delivery threshold go up, yes.", asked[0])];
        assert_eq!(quoted_exactly("\"the free delivery threshold go up\"", &q, &both).len(), 1);
        // Words that are only in a passage's heading are not the conversation's.
        let headed = vec!["[2026-03-03, conversation \"Delivery threshold for the van\"]\nThey said: raise it".to_string()];
        let mut one = record(ran(1, 1));
        one.exchanges = vec![GivenExchange { before: None, hit: ptr(4), after: None, score: 0.7, quoted: false }];
        assert!(quoted_exactly("In \"Delivery threshold for the van\" you raised it.", &one, &headed).is_empty());
    }
}
