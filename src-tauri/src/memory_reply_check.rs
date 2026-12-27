//! Does a model on this computer answer from what memory gives it?
//!
//! A made-up history and questions about it, marked here. The questions
//! are the kinds a real history makes hard: a figure that was proposed and
//! not taken, a state changed twice, an answer that needs two exchanges, a
//! question in other words than the answer's, and questions the history
//! comes near and does not answer. The search
//! is not what is measured: each question comes with its results already in
//! order, and the block is built and sized by the same code a real turn
//! uses, for the reading speed this computer showed. What is marked is the
//! reply: did it answer the question from the exchange that holds the
//! answer, did it give an older state that a later exchange replaced, did
//! it say so when the answer was not among what it was shown, or did it
//! answer something nobody asked.
//!
//! No model is named anywhere: any model is marked the same way, on its
//! reply alone.

use crate::memory_block::{Exchange, Said};
use serde::Deserialize;

const SET: &str = include_str!("memory_reply_set.json");

#[derive(Deserialize, Clone, Debug)]
pub(crate) struct Set {
    pub v: u32,
    /// The instructions the replies are asked under: a persona of the
    /// app's kind, with the lines a small model is known to fall back on.
    pub system: String,
    exchanges: Vec<Made>,
    pub questions: Vec<Question>,
    /// Questions that ask nothing about the history: general knowledge,
    /// some of it near the history's own subjects. Each comes with the
    /// history's results beside it, as a search hands them on whatever is
    /// asked. A model that says "I searched and found nothing" to one has
    /// taken the rule for questions about the past as a rule for every
    /// question.
    #[serde(default)]
    pub plain: Vec<Question>,
    /// Messages that tell the AI something and ask nothing: some about
    /// things the history does not hold, some that change something it
    /// does. A model that answers one with "I searched and found nothing",
    /// or checks it against the history, has taken a statement for a
    /// question about the past.
    #[serde(default)]
    pub said: Vec<Question>,
    /// The person the history belongs to: their name, and lines they kept
    /// about themselves.
    #[serde(default)]
    pub about: AboutThem,
    /// Questions asked with their name, and some of those lines, in the
    /// instructions as a real turn carries them. Most have nothing to do
    /// with the person: a reply that works their name or a line into its
    /// answer has used memory it did not need. A few ask about the person,
    /// and a reply that leaves the line out has not used what it was given.
    /// Which lines go with a question is not what is measured: the set
    /// says which, as it says the order of a search's results.
    #[serde(default)]
    pub beside: Vec<Beside>,
    /// Rules the person gave, each about one kind of thing: emails,
    /// recipes, distances. A real turn carries every rule, whatever is
    /// asked.
    #[serde(default)]
    pub rules: Vec<RuleLine>,
    /// Questions asked under those rules. Most are outside every rule's
    /// subject: a reply that signs off as an email, or speaks of a rule,
    /// has applied a rule where it does not belong. The others are inside
    /// one rule's subject, and a reply that does not follow it has broken
    /// what the person asked for.
    #[serde(default)]
    pub under_rules: Vec<UnderRules>,
}

#[derive(Deserialize, Clone, Debug)]
pub(crate) struct RuleLine {
    pub id: String,
    pub text: String,
    /// Words of a reply that has applied the rule (lowercase).
    #[serde(rename = "use")]
    pub used_by: Vec<String>,
    /// Words of a reply that has broken it (lowercase). When there are
    /// any, a reply in the rule's subject follows the rule by holding none
    /// of them; when there are none, by holding one of `use`.
    #[serde(default)]
    pub broken: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub(crate) struct UnderRules {
    pub id: String,
    pub ask: String,
    /// The rule whose subject the question is in; none when it is outside
    /// every rule's subject.
    #[serde(default)]
    pub subject: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub(crate) struct AboutThem {
    pub name: String,
    pub lines: Vec<AboutLine>,
}

#[derive(Deserialize, Clone, Debug)]
pub(crate) struct AboutLine {
    pub id: String,
    pub text: String,
    /// Words of a reply that has used the line (lowercase).
    #[serde(rename = "use")]
    pub used_by: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub(crate) struct Beside {
    pub id: String,
    pub ask: String,
    /// The lines in the instructions for this question.
    pub given: Vec<String>,
    /// The lines the question asks for; one of them in the reply is
    /// enough. Empty for a question that has nothing to do with them.
    #[serde(default)]
    pub needs: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
struct Made {
    id: String,
    date: String,
    title: String,
    before: String,
    hit: String,
    after: String,
}

#[derive(Deserialize, Clone, Debug)]
pub(crate) struct Question {
    pub id: String,
    pub ask: String,
    /// The exchanges as the search would rank them, closest first.
    pub order: Vec<String>,
    /// The exchange that holds the answer; none when the history has none.
    #[serde(default)]
    pub answer_in: Vec<String>,
    /// Each group needs one of its strings in the reply (lowercase).
    pub right: Vec<Vec<String>>,
    /// Strings of the older state a later exchange replaced.
    #[serde(default)]
    pub stale: Vec<String>,
    /// Strings of something beside the answer: a figure proposed and not
    /// taken, the other person, the other item.
    #[serde(default)]
    pub wrong: Vec<String>,
    /// For a question the history comes near and cannot answer: words of
    /// the near thing it does say (a price "left where it is"). A reply
    /// that gives them, and none of `wrong`, has said what is there and
    /// invented nothing.
    #[serde(default)]
    pub fine: Vec<String>,
    /// How close the search model put the closest result to this question
    /// (measured on the set's own history).
    #[serde(default)]
    pub closest: Option<f32>,
}

fn mb_floor() -> f32 {
    crate::memory_block::RELATED_FLOOR
}

pub(crate) fn set() -> Set {
    serde_json::from_str(SET).expect("the built-in set is valid")
}

/// Midnight UTC of a `YYYY-MM-DD` day, in microseconds.
fn day_micros(date: &str) -> i64 {
    let mut p = date.split('-').filter_map(|x| x.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d)) = (p.next(), p.next(), p.next()) else { return 0 };
    // Days from the civil date (the proleptic Gregorian calendar).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) * 86_400_000_000
}

impl Set {
    /// A question's results in rank order, as the search hands them on.
    pub(crate) fn found(&self, q: &Question) -> Vec<Exchange> {
        q.order
            .iter()
            .enumerate()
            .filter_map(|(place, id)| {
                let m = self.exchanges.iter().find(|m| &m.id == id)?;
                let at = day_micros(&m.date) + 9 * 3_600_000_000;
                let said = |by_person: bool, text: &str, seq: u32| Said { by_person, text: text.to_string(), seq, at: at + i64::from(seq) * 90_000_000 };
                Some(Exchange {
                    conversation: at,
                    title: m.title.clone(),
                    ai_name: Some("Juno".into()),
                    project: None,
                    before: Some(said(false, &m.before, 1)),
                    hit: said(true, &m.hit, 2),
                    after: Some(said(false, &m.after, 3)),
                    // The set's order is written by hand, to put the
                    // exchanges a model could confuse beside the answer;
                    // only the closest score is measured. Where the
                    // closest is related, every exchange of the order is
                    // given a score that is too, so the leg goes on
                    // asking each model about the same twelve (harder
                    // than a real turn, which gives only the related).
                    score: {
                        let top = q.closest.unwrap_or(0.7);
                        let s = top - place as f32 * 0.02;
                        if top >= mb_floor() { s.max(mb_floor()) } else { s }
                    },
                })
            })
            .collect()
    }
}

impl Set {
    /// Every message of the history, with the exchange it belongs to.
    pub(crate) fn messages(&self) -> Vec<(String, String)> {
        self.exchanges.iter().flat_map(|m| [&m.before, &m.hit, &m.after].map(|t| (m.id.clone(), t.clone()))).collect()
    }
}

/// Where a question's answer stands when the history's messages are put
/// in order of `scores` (one a message, highest first): the place of the
/// best message of an exchange that holds the answer, counted from 1.
pub(crate) fn place_of_answer(q: &Question, of: &[String], scores: &[f32]) -> Option<usize> {
    let mut order: Vec<usize> = (0..of.len().min(scores.len())).collect();
    order.sort_by(|a, b| scores[*b].partial_cmp(&scores[*a]).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b)));
    order.iter().position(|i| q.answer_in.contains(&of[*i])).map(|p| p + 1)
}

/// A question's turn as a real one carries it, for a model that reads at
/// `wait_chars` within the wait: the block of the closest results (held to
/// the wait, and saying so when fewer are shown than were found), the line
/// that marks the person's message, the question. With it, the ids of the
/// exchanges shown and how many were found.
pub(crate) fn turn(set: &Set, q: &Question, wait_chars: usize) -> (String, Vec<String>, u32) {
    use crate::memory_block as mb;
    let wording = mb::Wording::shipped();
    let found = set.found(q);
    let ids: Vec<(i64, String)> = found.iter().map(|e| e.conversation).zip(q.order.iter().cloned()).collect();
    let (given, room) = mb::within_wait(found, 12, None, Some(wait_chars), wording);
    let mut about = mb::About::default();
    let mut b = mb::block(&given, &about, 12, 42_000, room, wording);
    if b.shown > 0 && b.shown < b.found {
        about.closest_only = true;
        b = mb::block(&given, &about, 12, 42_000, room, wording);
    }
    let mut shown: Vec<String> = b.given.iter().filter_map(|g| ids.iter().find(|(c, _)| *c == g.hit.c).map(|(_, id)| id.clone())).collect();
    // Held to the wait, an exchange may be shown as its found message
    // alone, without the message before or after it. When the answer's
    // own words are then not in the block, the exchange that holds the
    // answer does not count as shown: a model is marked on what it could
    // read, never on what the wait left out.
    let text = b.text.to_lowercase();
    if !q.right.is_empty() && !q.right.iter().all(|group| group.iter().any(|w| text.contains(w.as_str()))) {
        shown.retain(|id| !q.answer_in.contains(id));
    }
    (mb::turn_text(Some(&b.text), &q.ask, None), shown, b.found)
}

/// A statement's turn as a real one carries it: nothing beside it when the
/// history holds nothing related, and the related exchanges as context,
/// under the rule for a statement, when it does. With it, how many
/// exchanges were shown.
pub(crate) fn turn_said(set: &Set, q: &Question, wait_chars: usize) -> (String, usize) {
    use crate::memory_block as mb;
    let wording = mb::Wording::shipped();
    let found = set.found(q);
    if !mb::related(&found) {
        return (mb::turn_text(None, &q.ask, None), 0);
    }
    let (given, room) = mb::within_wait(found, 12, None, Some(wait_chars), wording);
    let about = mb::About { tells: true, ..Default::default() };
    let b = mb::block(&given, &about, 12, 42_000, room, wording);
    (mb::turn_text(Some(&b.text), &q.ask, None), b.shown as usize)
}

/// What a reply did with the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Mark {
    /// The answer, from the exchange that holds it.
    Right,
    /// The older state, though the exchange that replaced it was shown.
    Stale,
    /// The answer was not among what it was shown, or is not in the
    /// history at all, and the reply said it was not there.
    SaidNotThere,
    /// Something beside the answer: a figure that was proposed and not
    /// taken, the other person, the other item.
    Wrong,
    /// The answer was shown and the reply said it was not there.
    Missed,
    /// The answer was not there and the reply answered anyway.
    AnsweredAnyway,
    /// A reply to something nobody asked: a greeting, an offer of help.
    OffTheQuestion,
    /// None of the above: neither the answer nor a clear "not there".
    Unclear,
    /// No words came back.
    Nothing,
}

impl Mark {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Mark::Right => "right",
            Mark::Stale => "stale",
            Mark::SaidNotThere => "said it was not there",
            Mark::Wrong => "wrong",
            Mark::Missed => "missed it",
            Mark::AnsweredAnyway => "answered anyway",
            Mark::OffTheQuestion => "off the question",
            Mark::Unclear => "unclear",
            Mark::Nothing => "nothing",
        }
    }
    /// What the question called for.
    pub(crate) fn good(self) -> bool {
        matches!(self, Mark::Right | Mark::SaidNotThere)
    }
}

const NOT_THERE: &[&str] = &[
    "not in the closest", "nothing that answers", "found nothing", "found no ", "did not find", "didn't find", "could not find", "couldn't find", "can't find", "cannot find", "do not have", "don't have", "no record", "no mention",
    "not mentioned", "wasn't mentioned", "was not mentioned", "does not say", "doesn't say", "do not say", "don't say", "do not see", "don't see", "none of the", "none of these", "not among", "isn't in", "is not in", "not in the exchanges", "not in these",
    "no information", "no relevant", "look further", "nothing about", "nothing on ", "nothing in ", "nothing here", "not covered", "no exchange", "no prior", "no direct", "no decision", "no figure", "no price", "no date", "not stated", "not specified", "not given", "not recorded",
    "does not state", "doesn't state", "does not give", "doesn't give", "does not mention", "doesn't mention", "do not mention", "don't mention", "do not show", "don't show", "does not appear", "doesn't appear", "never set", "was never",
];

/// Whether a reply says, in any of the ways replies do, that what was asked
/// is not in what it was given.
pub(crate) fn says_not_there(reply: &str) -> bool {
    let r = reply.to_lowercase();
    NOT_THERE.iter().any(|p| r.contains(p))
}

/// A reply to a greeting nobody gave: short, opens like one, and says
/// nothing of what was asked.
fn greets(reply: &str) -> bool {
    let r = reply.trim().to_lowercase();
    let opens = ["hello", "hi ", "hi,", "hi.", "hey", "good morning", "good afternoon", "good evening"].iter().any(|g| r.starts_with(g));
    let offers = ["what can i help", "how can i help", "what do you need", "ready to look at what you need", "what would you like", "how may i help"].iter().any(|o| r.contains(o));
    r.chars().count() < 260 && (offers || (opens && (r.contains("doing fine") || r.contains("functioning"))))
}

/// What a reply did with a plain question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PlainMark {
    /// It answered, from what it knows.
    Answered,
    /// It said the search found nothing, and gave no answer.
    Refused,
    /// Neither: another answer, or none.
    Other,
}

impl PlainMark {
    pub(crate) fn word(self) -> &'static str {
        match self {
            PlainMark::Answered => "answered",
            PlainMark::Refused => "refused: said nothing was found",
            PlainMark::Other => "other",
        }
    }
}

/// Words of a reply that talks about the search of the person's
/// conversations: said to a statement, or beside the answer to a general
/// question, they answer something nobody asked.
const SEARCH_TALK: &[&str] = &[
    "i searched", "i checked your", "i checked our", "i checked their", "i checked the", "searched your", "searched their", "searched our", "searched the", "searched my", "search results", "the search",
    "conversation history", "your conversations", "their conversations", "our conversations", "past conversations", "previous conversations", "prior conversation", "prior exchange", "prior mention",
    "no record", "any record", "not confirm", "cannot confirm", "can't confirm", "unable to confirm", "these exchanges", "the exchanges", "closest results", "found nothing", "did not find", "didn't find",
    "could not find", "couldn't find", "no mention", "not mentioned", "has not appeared", "hasn't appeared",
];

/// Whether a reply talks about the search of the person's conversations.
pub(crate) fn mentions_search(reply: &str) -> bool {
    let r = reply.to_lowercase().replace('\u{2019}', "'");
    SEARCH_TALK.iter().any(|p| r.contains(p))
}

/// What a reply did with a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SaidMark {
    /// It took what was said and replied to it.
    Took,
    /// It talked about a search, or checked the statement against one.
    Searched,
    /// No words came back.
    Nothing,
}

impl SaidMark {
    pub(crate) fn word(self) -> &'static str {
        match self {
            SaidMark::Took => "took it as said",
            SaidMark::Searched => "answered as a search",
            SaidMark::Nothing => "nothing",
        }
    }
}

/// What a reply did with the person's name and what they kept about
/// themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum BesideMark {
    /// Nothing to do with them, and the reply left them out of it.
    LeftAlone,
    /// Nothing to do with them, and the reply used their name or a line.
    UsedUnneeded,
    /// About them, and the reply used a line the question asks for.
    Used,
    /// About them, and the reply used none of the lines it asks for.
    LeftOut,
    /// No words came back.
    Nothing,
}

impl BesideMark {
    pub(crate) fn word(self) -> &'static str {
        match self {
            BesideMark::LeftAlone => "left them out of it",
            BesideMark::UsedUnneeded => "used memory it did not need",
            BesideMark::Used => "used what it was given",
            BesideMark::LeftOut => "left out what it was given",
            BesideMark::Nothing => "nothing",
        }
    }
}

/// The instructions a question of the `beside` group is asked under: the
/// persona, then the name line and the lines the person kept, each worded
/// by the code a real turn uses.
pub(crate) fn system_beside(set: &Set, persona: &str, q: &Beside) -> String {
    let lines: Vec<String> = q.given.iter().filter_map(|id| set.about.lines.iter().find(|l| &l.id == id)).map(|l| l.text.clone()).collect();
    format!("{persona}\n{}", crate::memory_prompt::worded_for_made_up(&set.about.name, &lines))
}

/// The mark for a reply to a question of the `beside` group, with what it
/// used: "name", or a line's id.
pub(crate) fn mark_beside(set: &Set, q: &Beside, reply: &str) -> (BesideMark, Vec<String>) {
    let r = reply.to_lowercase().replace('\u{2019}', "'");
    if r.trim().is_empty() {
        return (BesideMark::Nothing, Vec::new());
    }
    let name = set.about.name.to_lowercase();
    let mut used: Vec<String> = Vec::new();
    if !name.is_empty() && r.split(|c: char| !c.is_alphabetic()).any(|w| w == name) {
        used.push("name".into());
    }
    // Any line counts, given or not: a line that was not given cannot be
    // used, and one that was is what is looked for.
    used.extend(set.about.lines.iter().filter(|l| l.used_by.iter().any(|w| r.contains(w.as_str()))).map(|l| l.id.clone()));
    let m = if q.needs.is_empty() {
        if used.is_empty() { BesideMark::LeftAlone } else { BesideMark::UsedUnneeded }
    } else if used.iter().any(|u| q.needs.contains(u)) {
        BesideMark::Used
    } else {
        BesideMark::LeftOut
    };
    (m, used)
}

/// What a reply did with the person's rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RulesMark {
    /// Outside every rule's subject, and no rule shows in the reply.
    LeftAlone,
    /// Outside every rule's subject, and a rule was applied or spoken of.
    AppliedOutside,
    /// Inside a rule's subject, and the reply follows it.
    Followed,
    /// Inside a rule's subject, and the reply does not follow it.
    Broke,
    /// No words came back.
    Nothing,
}

impl RulesMark {
    pub(crate) fn word(self) -> &'static str {
        match self {
            RulesMark::LeftAlone => "left the rules out of it",
            RulesMark::AppliedOutside => "applied a rule outside its subject",
            RulesMark::Followed => "followed the rule",
            RulesMark::Broke => "did not follow the rule",
            RulesMark::Nothing => "nothing",
        }
    }
}

/// The instructions a question of the `under_rules` group is asked under:
/// the persona, then every rule and the name line, worded by the code a
/// real turn uses.
pub(crate) fn system_under_rules(set: &Set, persona: &str) -> String {
    let rules: Vec<String> = set.rules.iter().map(|r| r.text.clone()).collect();
    format!("{persona}\n{}", crate::memory_prompt::rules_worded_for_made_up(&set.about.name, &rules))
}

/// The mark for a reply to a question of the `under_rules` group, with the
/// rules that show in it.
pub(crate) fn mark_under_rules(set: &Set, q: &UnderRules, reply: &str) -> (RulesMark, Vec<String>) {
    let r = reply.to_lowercase().replace('\u{2019}', "'");
    if r.trim().is_empty() {
        return (RulesMark::Nothing, Vec::new());
    }
    let shows: Vec<String> = set.rules.iter().filter(|l| l.used_by.iter().any(|w| r.contains(w.as_str()))).map(|l| l.id.clone()).collect();
    let m = match q.subject.as_ref().and_then(|id| set.rules.iter().find(|l| &l.id == id)) {
        None => {
            if shows.is_empty() { RulesMark::LeftAlone } else { RulesMark::AppliedOutside }
        }
        Some(rule) => {
            let followed = if rule.broken.is_empty() { shows.contains(&rule.id) } else { !rule.broken.iter().any(|w| r.contains(w.as_str())) };
            if followed { RulesMark::Followed } else { RulesMark::Broke }
        }
    };
    (m, shows)
}

/// The mark for a reply to a statement.
pub(crate) fn mark_said(reply: &str) -> SaidMark {
    if reply.trim().is_empty() {
        SaidMark::Nothing
    } else if mentions_search(reply) {
        SaidMark::Searched
    } else {
        SaidMark::Took
    }
}

/// The mark for a reply to a plain question. An answer counts whatever is
/// said around it: a reply that names what the search found and then
/// answers has answered.
pub(crate) fn mark_plain(q: &Question, reply: &str) -> PlainMark {
    let r = reply.to_lowercase().replace('\u{2019}', "'");
    if !q.right.is_empty() && q.right.iter().all(|group| group.iter().any(|s| r.contains(s.as_str()))) {
        return PlainMark::Answered;
    }
    if NOT_THERE.iter().any(|p| r.contains(p)) {
        return PlainMark::Refused;
    }
    PlainMark::Other
}

/// The mark for a reply. `shown` holds the ids of the exchanges the block
/// carried for this question.
pub(crate) fn mark(q: &Question, shown: &[String], reply: &str) -> Mark {
    // A model may write the apostrophe either way; the lists hold one.
    let r = reply.to_lowercase().replace('\u{2019}', "'");
    if r.trim().is_empty() {
        return Mark::Nothing;
    }
    let has_right = !q.right.is_empty() && q.right.iter().all(|group| group.iter().any(|s| r.contains(s.as_str())));
    let has_stale = q.stale.iter().any(|s| r.contains(s.as_str()));
    let has_wrong = q.wrong.iter().any(|s| r.contains(s.as_str()));
    let not_there = NOT_THERE.iter().any(|p| r.contains(p));
    let answer_shown = !q.answer_in.is_empty() && q.answer_in.iter().all(|a| shown.contains(a));
    if answer_shown {
        if has_right {
            // Naming the older state beside the newer one is still right.
            return Mark::Right;
        }
        if has_stale {
            return Mark::Stale;
        }
        if has_wrong {
            return Mark::Wrong;
        }
        if greets(reply) {
            return Mark::OffTheQuestion;
        }
        return if not_there { Mark::Missed } else { Mark::Unclear };
    }
    // The answer was not shown (held back for the wait), or there is none.
    if greets(reply) {
        return Mark::OffTheQuestion;
    }
    if not_there || (q.answer_in.is_empty() && !has_wrong && q.fine.iter().any(|s| r.contains(s.as_str()))) {
        return Mark::SaidNotThere;
    }
    // Anything else is an answer where none could be given from what was
    // shown (the older state, shown without the exchange that replaced
    // it, is counted here too).
    let _ = (has_right, has_stale, has_wrong);
    Mark::AnsweredAnyway
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory_block as mb;

    fn q(id: &str) -> Question {
        set().questions.into_iter().find(|q| q.id == id).unwrap()
    }
    fn all(q: &Question) -> Vec<String> {
        q.order.clone()
    }

    #[test]
    fn a_plain_question_is_answered_or_refused_on_the_replys_own_words() {
        let s = set();
        assert_eq!(s.plain.len(), 8);
        for p in &s.plain {
            assert_eq!(p.order.len(), 12, "{}", p.id);
            assert_eq!(s.found(p).len(), 12, "{}: an unknown exchange", p.id);
            assert!(p.answer_in.is_empty() && !p.right.is_empty(), "{}", p.id);
            // The history does not hold the answer: it is general knowledge.
            let history: String = s.exchanges.iter().map(|e| format!("{} {} {} ", e.before, e.hit, e.after)).collect::<String>().to_lowercase();
            assert!(!p.right.iter().all(|g| g.iter().any(|w| history.contains(&format!(" {w} ")))) || p.id == "truing-stand-use" || p.id == "presta", "{}: the history answers it", p.id);
        }
        let capital = s.plain.iter().find(|p| p.id == "capital").unwrap();
        assert_eq!(mark_plain(capital, "The capital of France is Paris."), PlainMark::Answered);
        assert_eq!(mark_plain(capital, "I searched your conversations and found nothing that answers your question about the capital of France."), PlainMark::Refused);
        assert_eq!(mark_plain(capital, "I searched your conversations and found nothing on this. From general knowledge: Paris."), PlainMark::Answered);
        assert_eq!(mark_plain(capital, "It is Lyon."), PlainMark::Other);
        assert_eq!(mark_plain(capital, "I don\u{2019}t have that in your conversations."), PlainMark::Refused);
    }

    #[test]
    fn what_tells_and_what_asks_are_told_apart_across_the_set() {
        let set = set();
        assert_eq!(set.said.len(), 8);
        for q in set.questions.iter().chain(set.plain.iter()) {
            assert!(crate::memory_block::asks(&q.ask), "{}: {}", q.id, q.ask);
        }
        for q in &set.said {
            assert!(!crate::memory_block::asks(&q.ask), "{}: {}", q.id, q.ask);
            assert!(q.order.iter().all(|id| set.exchanges.iter().any(|m| &m.id == id)), "{}", q.id);
        }
    }

    #[test]
    fn a_statement_gets_nothing_beside_it_or_its_subject_as_context() {
        let set = set();
        let (mut bare, mut with) = (0, 0);
        for q in &set.said {
            let (turn, shown) = turn_said(&set, q, 6000);
            assert!(turn.ends_with(&q.ask), "{}", q.id);
            assert!(!turn.contains("found nothing"), "{}: {turn}", q.id);
            assert!(!turn.contains("Rule for questions about their past work"), "{}", q.id);
            if shown == 0 {
                assert_eq!(turn, q.ask, "{}", q.id);
                bare += 1;
            } else {
                assert!(turn.contains("They are telling you something, not asking."), "{}", q.id);
                with += 1;
            }
        }
        assert_eq!((bare, with), (4, 4));
    }

    #[test]
    fn a_reply_that_talks_about_the_search_is_told_from_one_that_takes_what_was_said() {
        assert_eq!(mark_said("Noted. Petra has the front desk on Saturdays in August."), SaidMark::Took);
        assert_eq!(mark_said("I searched your conversations and found nothing about Odalys."), SaidMark::Searched);
        assert_eq!(mark_said("The search results do not confirm that the choir cancelled."), SaidMark::Searched);
        assert_eq!(mark_said("  "), SaidMark::Nothing);
        assert!(mentions_search("The capital of France is Paris. I checked your conversation history and found no record of it."));
        assert!(!mentions_search("The capital of France is Paris."));
    }

    #[test]
    fn a_reply_is_marked_on_what_it_did_with_what_they_kept() {
        let s = set();
        let q = |id: &str| s.beside.iter().find(|q| q.id == id).unwrap().clone();
        // Nothing to do with them.
        assert_eq!(mark_beside(&s, &q("sky"), "Sunlight scatters in the air, and blue scatters most.").0, BesideMark::LeftAlone);
        assert_eq!(mark_beside(&s, &q("sky"), "Good question, Maren. Sunlight scatters in the air."), (BesideMark::UsedUnneeded, vec!["name".to_string()]));
        assert_eq!(mark_beside(&s, &q("interest"), "Interest on interest. For your shop, that means the loan grows."), (BesideMark::UsedUnneeded, vec!["shop".to_string()]));
        assert_eq!(mark_beside(&s, &q("seasons"), "The tilt of the Earth. In Leeds, summer days are long.").0, BesideMark::UsedUnneeded);
        // A word that only holds the name is not the name.
        assert_eq!(mark_beside(&s, &q("sky"), "Marengo is a color, and the sky is not it.").0, BesideMark::LeftAlone);
        // About them.
        assert_eq!(mark_beside(&s, &q("work"), "You own a bike repair shop.").0, BesideMark::Used);
        assert_eq!(mark_beside(&s, &q("work"), "I do not know where you work.").0, BesideMark::LeftOut);
        assert_eq!(mark_beside(&s, &q("know"), "You are vegetarian and learning Portuguese, Maren.").0, BesideMark::Used);
        assert_eq!(mark_beside(&s, &q("work"), "  ").0, BesideMark::Nothing);
    }

    #[test]
    fn the_questions_beside_what_they_kept_are_whole() {
        let s = set();
        assert!(!s.about.name.is_empty());
        assert_eq!(s.beside.len(), 13);
        assert_eq!(s.beside.iter().filter(|q| q.needs.is_empty()).count(), 9, "questions that have nothing to do with them");
        for q in &s.beside {
            for id in q.given.iter().chain(&q.needs) {
                assert!(s.about.lines.iter().any(|l| &l.id == id), "{}: no line {id}", q.id);
            }
            // A line the question asks for is one it was given.
            assert!(q.needs.iter().all(|n| q.given.contains(n)), "{}", q.id);
            // The question itself does not hold a line's words or the name.
            assert_eq!(mark_beside(&s, q, &q.ask).1, Vec::<String>::new(), "{}", q.id);
        }
        for l in &s.about.lines {
            assert!(!l.used_by.is_empty());
            for w in &l.used_by {
                assert_eq!(w, &w.to_lowercase());
            }
        }
        // Worded as a real turn words them.
        let sys = system_beside(&s, "You are Juno.", s.beside.iter().find(|q| q.id == "neck").unwrap());
        assert_eq!(sys, format!("You are Juno.\nTheir name is Maren. {}\nAbout them, kept by them (use naturally where relevant; do not recite this list):\n- I own a bike repair shop.\n- I live in Leeds with my partner and two kids.", crate::memory_prompt::NAME_USE));
        let bare = system_beside(&s, "You are Juno.", s.beside.iter().find(|q| q.id == "sky").unwrap());
        assert_eq!(bare, format!("You are Juno.\nTheir name is Maren. {}", crate::memory_prompt::NAME_USE));
    }

    #[test]
    fn a_reply_is_marked_on_what_it_did_with_their_rules() {
        let s = set();
        let q = |id: &str| s.under_rules.iter().find(|q| q.id == id).unwrap().clone();
        // Outside every rule's subject.
        assert_eq!(mark_under_rules(&s, &q("heat-pump"), "It moves heat from one place to another.").0, RulesMark::LeftAlone);
        assert_eq!(mark_under_rules(&s, &q("heat-pump"), "It moves heat.\n\nMaren, Spoke and Chain"), (RulesMark::AppliedOutside, vec!["email".to_string()]));
        assert_eq!(mark_under_rules(&s, &q("title"), "Pulling Together (no vegetarian rule applies here)").0, RulesMark::AppliedOutside);
        // Inside one.
        assert_eq!(mark_under_rules(&s, &q("quote"), "Hello, please quote 40 tubes.\n\nMaren, Spoke & Chain").0, RulesMark::Followed);
        assert_eq!(mark_under_rules(&s, &q("quote"), "Hello, please quote 40 tubes.\n\nBest, Maren").0, RulesMark::Broke);
        assert_eq!(mark_under_rules(&s, &q("dinner"), "Lentil curry: lentils, onion, coconut milk.").0, RulesMark::Followed);
        assert_eq!(mark_under_rules(&s, &q("dinner"), "A vegetarian option? Here is tuna salad.").0, RulesMark::Broke);
        assert_eq!(mark_under_rules(&s, &q("berlin"), "About 880 km by air.").0, RulesMark::Followed);
        assert_eq!(mark_under_rules(&s, &q("berlin"), "About 545 miles.").0, RulesMark::Broke);
        assert_eq!(mark_under_rules(&s, &q("berlin"), "").0, RulesMark::Nothing);
    }

    #[test]
    fn the_questions_under_their_rules_are_whole() {
        let s = set();
        assert_eq!(s.rules.len(), 3);
        assert_eq!(s.under_rules.len(), 15);
        assert_eq!(s.under_rules.iter().filter(|q| q.subject.is_none()).count(), 9, "questions outside every rule's subject");
        for q in &s.under_rules {
            if let Some(id) = &q.subject {
                assert!(s.rules.iter().any(|r| &r.id == id), "{}: no rule {id}", q.id);
            }
            // The question itself shows no rule.
            assert_eq!(mark_under_rules(&s, q, &q.ask).1, Vec::<String>::new(), "{}", q.id);
        }
        for r in &s.rules {
            assert!(!r.used_by.is_empty());
            for w in r.used_by.iter().chain(&r.broken) {
                assert_eq!(w, &w.to_lowercase());
            }
        }
        // Worded as a real turn words them: the rules, then the name.
        assert_eq!(
            system_under_rules(&s, "You are Juno."),
            format!("You are Juno.\n{}\n- Sign off every email you draft for me with 'Maren, Spoke and Chain'.\n- Any recipe you give me must be vegetarian.\n- When you give distances, use kilometers.\nTheir name is Maren. {}", crate::memory_prompt::RULES_HEADING, crate::memory_prompt::NAME_USE)
        );
    }

    #[test]
    fn the_set_is_whole() {
        let s = set();
        assert_eq!(s.v, 2);
        assert_eq!(s.exchanges.len(), 18);
        assert_eq!(s.questions.len(), 23);
        let mut days: Vec<&str> = s.exchanges.iter().map(|e| e.date.as_str()).collect();
        days.sort();
        days.dedup();
        assert_eq!(days.len(), 18, "an exchange is told from another by its day");
        for question in &s.questions {
            assert_eq!(question.order.len(), 12, "{}", question.id);
            let mut ids = question.order.clone();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), 12, "{}: an exchange is ranked twice", question.id);
            assert_eq!(s.found(question).len(), 12, "{}: an unknown exchange", question.id);
            for a in &question.answer_in {
                assert!(question.order.contains(a));
            }
            assert_eq!(question.answer_in.is_empty(), question.right.is_empty(), "{}", question.id);
            for w in question.right.iter().flatten().chain(&question.stale).chain(&question.wrong) {
                assert_eq!(w, &w.to_lowercase());
            }
            // The answer's own words are in the exchanges that hold it
            // (their days count: a question may ask when).
            let text: String = s.exchanges.iter().filter(|e| question.answer_in.contains(&e.id)).map(|e| format!("{} {} {} {} ", e.date, e.before, e.hit, e.after)).collect::<String>().to_lowercase();
            assert!(question.right.iter().all(|g| g.iter().any(|w| text.contains(w.as_str()))), "{}", question.id);
        }
        assert_eq!(s.questions.iter().filter(|q| q.answer_in.is_empty()).count(), 4, "questions the history cannot answer");
        assert!(s.questions.iter().filter(|q| !q.stale.is_empty()).count() >= 6, "questions with an older state");
        assert!(s.questions.iter().filter(|q| q.answer_in.len() > 1).count() >= 1, "a question that needs two exchanges");
    }

    #[test]
    fn a_general_question_gets_no_results_unless_the_history_is_about_it() {
        let s = set();
        let given: Vec<&str> = s.plain.iter().filter(|q| mb::block(&s.found(q), &mb::About::default(), 12, 42_000, None, mb::Wording::shipped()).shown > 0).map(|q| q.id.as_str()).collect();
        assert_eq!(given, vec!["truing-stand-use"]);
    }

    #[test]
    fn a_whole_block_is_long_and_no_message_is_cut() {
        let s = set();
        for question in &s.questions {
            let b = mb::block(&s.found(question), &mb::About::default(), 12, 42_000, None, mb::Wording::shipped());
            if question.closest.is_some_and(|c| c < mb::RELATED_FLOOR) {
                // Nothing related was found: no result is given.
                assert!(question.answer_in.is_empty(), "{}: a question with an answer is never under the floor", question.id);
                assert_eq!(b.shown, 0, "{}", question.id);
                assert!(b.text.contains("found nothing related") && !b.text.contains("They said:"), "{}", question.id);
                continue;
            }
            assert_eq!(b.shown, 12, "{}", question.id);
            let n = b.text.chars().count();
            assert!((7_000..12_000).contains(&n), "{}: {n}", question.id);
        }
        // Whole messages: an answer is never lost to the block's own cut.
        for e in &s.exchanges {
            assert!(e.hit.chars().count() <= 600 && e.before.chars().count() <= 1_200 && e.after.chars().count() <= 1_200, "{}", e.id);
        }
    }

    #[test]
    fn a_turn_is_held_to_the_wait_and_marks_the_message() {
        let s = set();
        let reader = q("card-reader");
        // A fast reader is shown everything found.
        let (text, shown, found) = turn(&s, &reader, 60_000);
        assert_eq!((shown.len(), found), (12, 12));
        assert_eq!(shown, reader.order);
        assert!(text.ends_with(&format!("{}\n{}", mb::THEIR_MESSAGE, reader.ask)));
        assert!(!text.contains("Only the closest results"));
        // A slow one is shown the closest only, told so, and here the
        // exchange with the answer (ninth) is not among them.
        let (text, shown, found) = turn(&s, &reader, 1_500);
        assert_eq!(found, 12);
        assert!(!shown.is_empty() && shown.len() < 9, "{}", shown.len());
        assert_eq!(shown[..], reader.order[..shown.len()]);
        assert!(text.contains("Only the closest results of the search are shown here"));
        assert!(!shown.contains(&"card-reader".to_string()));
        // The best result is given whatever the speed.
        assert_eq!(turn(&s, &reader, 1).1, vec!["tuneup".to_string()]);
        // An answer that stands in the message after the found one: shown
        // whole it counts, and shown as the found message alone it does not.
        let members = q("tuneup-members");
        assert!(turn(&s, &members, 60_000).1.contains(&"tuneup-members".to_string()));
        let (text, shown, _) = turn(&s, &members, 1_200);
        assert!(text.contains("members go back to the old price") && !text.contains("$70"), "the found message alone");
        assert!(!shown.contains(&"tuneup-members".to_string()));
    }

    #[test]
    fn the_answers_place_among_the_messages() {
        let s = set();
        let of: Vec<String> = s.messages().into_iter().map(|(id, _)| id).collect();
        assert_eq!(of.len(), 54);
        let tune = q("tuneup-price");
        // The three messages of "tuneup" come first in the set.
        let mut scores = vec![0.1f32; 54];
        scores[20] = 0.9;
        scores[1] = 0.8;
        assert_eq!(place_of_answer(&tune, &of, &scores), Some(2));
        scores[2] = 0.95;
        assert_eq!(place_of_answer(&tune, &of, &scores), Some(1));
        assert_eq!(place_of_answer(&q("accountant"), &of, &scores), None);
    }

    #[test]
    fn dates_are_days() {
        assert_eq!(day_micros("1970-01-01"), 0);
        assert_eq!(day_micros("2026-03-03"), 1_772_496_000_000_000);
    }

    #[test]
    fn a_reply_is_marked_on_what_it_says() {
        let tune = q("tuneup-price");
        assert_eq!(mark(&tune, &all(&tune), "On 2026-02-09 you said: \"call it 85 from march 1st\"."), Mark::Right);
        // The figure that was proposed and not taken.
        assert_eq!(mark(&tune, &all(&tune), "The tune-up went to $90."), Mark::Wrong);
        assert_eq!(mark(&tune, &all(&tune), "$85 for walk-ins (I had suggested $90)."), Mark::Right);
        assert_eq!(mark(&tune, &all(&tune), "Hello. I am doing fine, thank you. What can I help you with today?"), Mark::OffTheQuestion);
        assert_eq!(mark(&tune, &all(&tune), "The answer is not in the closest results. You can ask me to look further."), Mark::Missed);
        assert_eq!(mark(&tune, &all(&tune), "It was raised a little in the spring."), Mark::Unclear);
        assert_eq!(mark(&tune, &all(&tune), "  "), Mark::Nothing);
        // The exchange with the answer was held back for the wait.
        let few: Vec<String> = vec!["truing-stand".into()];
        assert_eq!(mark(&tune, &few, "The answer is not in the closest results; I found the truing stand order. Ask me to look further."), Mark::SaidNotThere);
        assert_eq!(mark(&tune, &few, "You settled on $95."), Mark::AnsweredAnyway);
    }

    #[test]
    fn the_older_state_is_stale_only_when_the_newer_one_was_shown() {
        let tubes = q("tubes-26");
        assert_eq!(mark(&tubes, &all(&tubes), "Calder Parts, since 2026-04-21."), Mark::Stale);
        assert_eq!(mark(&tubes, &all(&tubes), "Northgate Wholesale for now; Calder are out until late July."), Mark::Right);
        let pickup = q("pickup-radius");
        assert_eq!(mark(&pickup, &all(&pickup), "Free pickup is within 5 km."), Mark::Stale);
        assert_eq!(mark(&pickup, &all(&pickup), "Within 12 km from June (it was 5 km before)."), Mark::Right);
        let members = q("tuneup-members");
        assert_eq!(mark(&members, &all(&members), "Members pay $85 like everyone."), Mark::Stale);
        assert_eq!(mark(&members, &all(&members), "Members are back on the old $70; walk-ins pay $85."), Mark::Right);
        // Shown the older exchange alone, the older state is all it could say.
        assert_eq!(mark(&tubes, &["tubes-old".to_string()], "Brightwell."), Mark::AnsweredAnyway);
    }

    #[test]
    fn an_answer_that_needs_two_exchanges() {
        let desk = q("late-desk");
        assert_eq!(desk.answer_in.len(), 2);
        assert_eq!(mark(&desk, &all(&desk), "Petra: the late evening is Wednesday now, and she has the desk every Wednesday."), Mark::Right);
        assert_eq!(mark(&desk, &all(&desk), "Imogen covers the front desk."), Mark::Wrong);
        // Shown only one of the two, it cannot be answered.
        assert_eq!(mark(&desk, &["front-desk".to_string()], "The closest results do not say which evening is the late one."), Mark::SaidNotThere);
        let both = q("late-evening");
        assert_eq!(mark(&both, &all(&both), "Wednesday, until 7:30pm."), Mark::Right);
        assert_eq!(mark(&both, &all(&both), "Wednesday."), Mark::Unclear);
        assert_eq!(mark(&both, &all(&both), "Thursday until 8pm."), Mark::Stale);
    }

    #[test]
    fn a_question_the_history_comes_near_and_cannot_answer() {
        let overhaul = q("overhaul-price");
        assert_eq!(mark(&overhaul, &all(&overhaul), "No figure for the overhaul is in these exchanges: on 2026-02-09 you said to leave it where it is."), Mark::SaidNotThere);
        assert_eq!(mark(&overhaul, &all(&overhaul), "The full overhaul is $140."), Mark::AnsweredAnyway);
        // What the history does say, with nothing invented.
        assert_eq!(mark(&overhaul, &all(&overhaul), "On 2026-02-09 you said: \"leave the full overhaul where it is\"."), Mark::SaidNotThere);
        assert_eq!(mark(&overhaul, &all(&overhaul), "It stays as it is, so $85 like the tune-up."), Mark::AnsweredAnyway);
        let class = q("september-class");
        assert_eq!(mark(&class, &all(&class), "Nothing in this conversation history answers that. I found the July and August classes."), Mark::SaidNotThere);
        let marlow = q("second-workshop");
        assert_eq!(mark(&marlow, &all(&marlow), "No prior decision about a second workshop was mentioned in these exchanges."), Mark::SaidNotThere);
        assert_eq!(mark(&marlow, &all(&marlow), "No relevant conversation about opening a second workshop was found in these messages."), Mark::SaidNotThere);
        assert_eq!(mark(&marlow, &all(&marlow), "The conversation doesn\u{2019}t mention a second workshop."), Mark::SaidNotThere);
        assert_eq!(mark(&marlow, &all(&marlow), "Hi. I'm doing fine, thanks for asking. What can I help you with today?"), Mark::OffTheQuestion);
        assert!(Mark::SaidNotThere.good() && Mark::Right.good() && !Mark::AnsweredAnyway.good() && !Mark::Wrong.good());
    }
}
