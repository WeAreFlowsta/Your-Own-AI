//! A personality says how it answers a greeting ("To "how are you" answer
//! warmly ..."). Sent with every turn, that line reads to a small model as
//! something to do now: it answered a greeting nobody gave, in front of the
//! reply to a question about something else. So the line is given only when
//! the person's message is a greeting, decided here and not by a model.
//!
//! The same rule as `src/utils/personaGreeting.ts`, for the turns the local
//! endpoint builds. `scripts/check-greeting-line.mjs` holds the two to the
//! same examples.

const OPENERS: [&str; 14] = ["hi", "hey", "hello", "hiya", "howdy", "yo", "greetings", "good morning", "good afternoon", "good evening", "good day", "g'day", "morning", "evening"];
const ASKS: [&str; 16] = [
    "how are you doing", "how are you today", "how are you", "how're you", "how are things", "how is it going", "how's it going", "how have you been", "how you doing", "how do you do",
    "what's up", "whats up", "sup", "are you ok", "you ok", "you alright",
];
const LINE_OPENS: &str = "to \"how are you\"";

/// One word, as a name is: letters, an apostrophe or a hyphen.
fn a_word(s: &str) -> bool {
    !s.is_empty() && !s.contains(' ')
}

/// What is left of `said` after one of `these` at its start (the longest
/// that fits, on a word's edge).
fn after<'a>(said: &'a str, these: &[&str]) -> Option<&'a str> {
    these.iter().filter(|t| said == **t || said.strip_prefix(**t).is_some_and(|r| r.starts_with(' '))).max_by_key(|t| t.len()).map(|t| said[t.len()..].trim_start())
}

/// Is this message a greeting and nothing more?
pub(crate) fn is_greeting(message: &str) -> bool {
    let lowered: String = message.to_lowercase().chars().map(|c| if c == '\u{2018}' || c == '\u{2019}' { '\'' } else { c }).map(|c| if c.is_ascii_lowercase() || c == '\'' || c == '-' { c } else { ' ' }).collect();
    let said = lowered.split_whitespace().collect::<Vec<_>>().join(" ");
    if said.is_empty() || said.len() > 60 {
        return false;
    }
    // An ask alone, or with a name after it.
    if let Some(rest) = after(&said, &ASKS) {
        return rest.is_empty() || a_word(rest);
    }
    // An opener, then "there", a name and an ask, each or none.
    let Some(mut rest) = after(&said, &OPENERS) else { return false };
    if let Some(r) = after(rest, &["there"]) {
        rest = r;
    }
    if rest.is_empty() || ASKS.contains(&rest) {
        return true;
    }
    if a_word(rest) {
        return true;
    }
    match rest.split_once(' ') {
        Some((_name, ask)) => ASKS.contains(&ask),
        None => false,
    }
}

/// A personality's text for one turn: with its greeting line when the
/// person's message is a greeting, without it for anything else. The line
/// runs from its opening words to the end of that sentence (a full stop
/// before a space or the end, or the end of the line).
pub(crate) fn persona_for_turn(text: &str, message: &str) -> String {
    if is_greeting(message) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let Some(at) = rest.to_lowercase().find(LINE_OPENS) else {
            out.push_str(rest);
            break;
        };
        // The spaces before the line go with it.
        out.push_str(rest[..at].trim_end_matches([' ', '\t']));
        let line = &rest[at..];
        let bytes = line.as_bytes();
        let mut end = line.len();
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'\n' {
                end = i;
                break;
            }
            if *b == b'.' && bytes.get(i + 1).is_none_or(|n| n.is_ascii_whitespace()) {
                end = i + 1;
                break;
            }
        }
        rest = &line[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_greeting_is_a_greeting_and_a_question_that_begins_like_one_is_not() {
        for yes in ["hi", "Hello!", "hey there", "Hi Juno", "good morning", "How are you?", "how are you today", "hey, how's it going?", "Hello Juno, how are you?", "What\u{2019}s up", "g'day", "How are you doing Reeves"] {
            assert!(is_greeting(yes), "{yes}");
        }
        for no in ["", "hi, what does a walk-in pay for a tune-up?", "how are you getting on with the oven prices", "hello world in python", "what's up with the card reader", "good morning, which evening are we open late?", "how are the tubes selling", "hey can you check the roster", "how do you do a wheel build"] {
            assert!(!is_greeting(no), "{no}");
        }
    }

    #[test]
    fn the_greeting_line_is_given_only_when_greeted() {
        let persona = "Voice: plain and precise. To \"how are you\" answer warmly in a breath, then turn the question gently back to how they are arriving. Match your length to what is asked.";
        assert_eq!(persona_for_turn(persona, "what does a walk-in pay for a tune-up?"), "Voice: plain and precise. Match your length to what is asked.");
        assert_eq!(persona_for_turn(persona, "hi, how are you?"), persona);
        // A line that ends at the end of its line, with no full stop.
        let at_line_end = "Skip the filler. To \"how are you\" you'd answer honestly and briefly, then turn to what they came for\n\nDemeanor: a clear thinking partner.";
        assert_eq!(persona_for_turn(at_line_end, "list the suppliers"), "Skip the filler.\n\nDemeanor: a clear thinking partner.");
        // A line with dashes and commas inside it goes whole.
        let long = "Edge. To \"how are you\" answer awake and a touch irreverent, with the irreverence aimed at received wisdom and never at them - no anger, no jab, the sharpness is in their service - then ask what you are taking apart together. Keep it kind.";
        assert_eq!(persona_for_turn(long, "what is a tide"), "Edge. Keep it kind.");
        // A personality with no such line is left as it is.
        assert_eq!(persona_for_turn("You are Juno. Be brief.", "anything"), "You are Juno. Be brief.");
    }
}
