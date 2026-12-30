//! AI configs across the person's devices (the design notes §3.4,
//! phase 4): each device's `manifest` backup already carries its
//! `ai-data.json`; the Vault copies every sibling's manifest here (1.6.0+).
//! A round reads each copy and merges the AIs by FOUNDING KEY - the newest
//! edit wins, whole config, by `updatedAt`; an AI this device does not have
//! yet is added and gets its own agent at the front end's next provisioning
//! pass. What is per device never travels: the model file an AI is pinned
//! to, this device's agent key, its starter slot.

use crate::flowsta::{self, http, VAULT_ORIGIN, YOAI_HOLOCHAIN_CLIENT_ID};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};

/// The editable, person-owned fields of an AI - what follows the identity.
const SYNCED_FIELDS: &[&str] = &[
    "name",
    "description",
    "baseArchetypeId",
    "systemPrompt",
    "emoji",
    "askBlurb",
    "status",
    "lengthDisposition",
    "defaultMode",
    "useEmojis",
    "skills",
    "mcp",
    "mcpOff",
    "skillsOff",
    "sampling",
    "archivedAt",
    "updatedAt",
];

/// Whether an AI has a picture of its own here. A character's default face
/// (saved at start for an AI with none, marked `<id>.default`) does not
/// count: a picture from the AI's other devices or a restore replaces it.
/// 10-17: default faces saved before a joining Mac's restore covered every
/// AI's own picture, and nothing replaced them.
pub(crate) fn has_own_picture(thumb_dir: &std::path::Path, id: &str) -> bool {
    thumb_dir.join(format!("{}.jpg", id)).exists() && !thumb_dir.join(format!("{}.default", id)).exists()
}

/// Mark the picture just written for `id` as a default face, or as the AI's own.
pub(crate) fn mark_picture(thumb_dir: &std::path::Path, id: &str, is_default: bool) {
    let marker = thumb_dir.join(format!("{}.default", id));
    if is_default {
        let _ = std::fs::write(&marker, b"");
    } else {
        let _ = std::fs::remove_file(&marker);
    }
}

/// A sibling's AI ids → this device's ids for the same AIs, by founding
/// key (the address an AI keeps on every device). An AI not here yet is
/// absent from the map.
pub(crate) fn sibling_ai_map(sibling: &[serde_json::Value], local: &[serde_json::Value]) -> std::collections::HashMap<String, String> {
    let here: std::collections::HashMap<String, String> = local
        .iter()
        .filter_map(|l| Some((founding_of(l)?, l["id"].as_str()?.to_string())))
        .collect();
    sibling
        .iter()
        .filter_map(|s| {
            let sid = s["id"].as_str()?.to_string();
            let local_id = here.get(&founding_of(s)?)?.clone();
            Some((sid, local_id))
        })
        .collect()
}

/// The store key holding the AIs deleted on any of the person's devices:
/// `[{ founding, at }]`. It rides in `ai-data.json`, so it reaches the other
/// devices with the AI list.
pub(crate) const DELETED_AIS_KEY: &str = "deleted-ais";

/// The founding keys in a `deleted-ais` list, with when each was deleted.
/// Anything that is not a real key (empty, short) is left out: a delete is
/// never acted on from a malformed entry.
pub(crate) fn deleted_foundings(list: &serde_json::Value) -> Vec<(String, u64)> {
    let parsed;
    let items = match list {
        serde_json::Value::Array(a) => a,
        serde_json::Value::String(raw) => {
            parsed = serde_json::from_str::<Vec<serde_json::Value>>(raw).unwrap_or_default();
            &parsed
        }
        _ => return Vec::new(),
    };
    items
        .iter()
        .filter_map(|d| {
            let founding = d["founding"].as_str().filter(|f| f.len() >= 32)?;
            Some((founding.to_string(), d["at"].as_u64().unwrap_or(0)))
        })
        .collect()
}

/// What a round does about deleted AIs, once every device has been read.
/// An AI that only just arrived here (no agent of its own yet) is dropped
/// from the list; an AI this device runs is named for the front end, which
/// erases it the way a delete here does. Returns (the list, how many were
/// dropped, the ids to erase).
pub(crate) fn apply_deleted(
    local: Vec<serde_json::Value>,
    deleted: &std::collections::HashMap<String, u64>,
) -> (Vec<serde_json::Value>, u32, Vec<String>) {
    let mut dropped = 0u32;
    let mut erase = Vec::new();
    let kept = local
        .into_iter()
        .filter(|l| {
            let Some(founding) = founding_of(l) else { return true };
            if !deleted.contains_key(&founding) {
                return true;
            }
            if l["agentPubKey"].as_str().map(|a| !a.is_empty()).unwrap_or(false) {
                if let Some(id) = l["id"].as_str() {
                    erase.push(id.to_string());
                }
                true
            } else {
                dropped += 1;
                false
            }
        })
        .collect();
    (kept, dropped, erase)
}

fn founding_of(ai: &serde_json::Value) -> Option<String> {
    ai["foundingKey"]
        .as_str()
        .filter(|f| !f.is_empty())
        .or_else(|| ai["agentPubKey"].as_str().filter(|a| !a.is_empty()))
        .map(String::from)
}

fn updated_at(ai: &serde_json::Value) -> i64 {
    ai["updatedAt"].as_i64().unwrap_or(0)
}

/// The three starter personalities in slot order (the same on every
/// install), and the ids that shipped as their duplicates until 2026-10-08.
const STARTER_ARCHETYPES: [&str; 3] = ["veebo", "teresa", "reeves"];
const RETIRED_STARTER_IDS: [(&str, &str); 3] = [("a7ov7JfOR6rOW3SPKJHt", "veebo"), ("mhJ4WU8bn34In1lJUuHH", "teresa"), ("teJ8K9PHyejIYmdZj8wk", "reeves")];

/// Each AI's starter slot (1 to 3), as the app reads it: the stamp when the
/// AI carries one, else the slot of its starter personality, first come
/// first served. Starters seeded before the stamp existed carry none in the
/// stored list (the app adds it when it reads), so a merge that looked only
/// at the stored field found no slot on either side and stood two Veebos,
/// two Teresas and two Reeveses beside each other.
pub(crate) fn starter_slots(list: &[serde_json::Value]) -> Vec<Option<u64>> {
    let mut taken: Vec<u64> = list.iter().filter_map(|ai| ai["seedSlot"].as_u64()).collect();
    list.iter()
        .map(|ai| {
            if let Some(slot) = ai["seedSlot"].as_u64() {
                return Some(slot);
            }
            let base = ai["baseArchetypeId"].as_str()?;
            let base = RETIRED_STARTER_IDS.iter().find(|(old, _)| *old == base).map(|(_, twin)| *twin).unwrap_or(base);
            let slot = STARTER_ARCHETYPES.iter().position(|a| *a == base)? as u64 + 1;
            if taken.contains(&slot) {
                return None;
            }
            taken.push(slot);
            Some(slot)
        })
        .collect()
}

/// The settings of an AI that follow the newest edit when twins fold: the
/// synced fields less the three that make it the AI it is (those are equal
/// in a group by definition) and its status.
const FOLDED_SETTINGS: &[&str] = &["description", "emoji", "askBlurb", "lengthDisposition", "defaultMode", "useEmojis", "skills", "mcp", "mcpOff", "skillsOff", "sampling"];

/// The starter an AI is, by its personality (a retired duplicate id counts
/// as its twin).
fn starter_of(ai: &serde_json::Value) -> Option<&'static str> {
    let base = ai["baseArchetypeId"].as_str()?;
    let base = RETIRED_STARTER_IDS.iter().find(|(old, _)| *old == base).map(|(_, twin)| *twin).unwrap_or(base);
    STARTER_ARCHETYPES.iter().find(|a| **a == base).copied()
}

/// Whether two entries look like one AI: the same starter under the same
/// name, and either neither was ever edited or their instructions are the
/// same. Since 2026-11-17 this joins nothing by itself: it is what makes two
/// AIs look-alikes the person is asked about (`lookalikes`).
fn same_ai(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    starter_of(a).is_some()
        && starter_of(a) == starter_of(b)
        && a["name"].as_str().is_some()
        && a["name"] == b["name"]
        && ((updated_at(a) == 0 && updated_at(b) == 0) || a["systemPrompt"] == b["systemPrompt"])
}

fn is_active(ai: &serde_json::Value) -> bool {
    ai["status"].as_str().map(|s| s == "active").unwrap_or(true)
}

// --- The person's answer about two AIs that look alike --------------------
//
// Two AIs are shown as one only when the person said they are one. The
// answer lives on the AIs and travels with them, so it is asked once for
// all their devices:
//   `mergedWith`: the founding key of the AI this one is one with;
//   `apartFrom`: the founding keys of AIs this one is NOT one with;
//   `pairAnswerAt`: when that was last said (ms; the newer answer wins when
//     two devices disagree).
// Starters an earlier version already showed as one (`foldedInto`, the
// 11-13 fold of starters doubled by 0.9.0 to 0.9.1-beta.7) keep standing as
// one: the first run here writes that fold down as an answer.

fn merged_with(ai: &serde_json::Value) -> Option<&str> {
    ai["mergedWith"].as_str().filter(|f| !f.is_empty())
}

fn is_apart_from(ai: &serde_json::Value, founding: &str) -> bool {
    ai["apartFrom"].as_array().is_some_and(|l| l.iter().any(|f| f.as_str() == Some(founding)))
}

fn answer_at(ai: &serde_json::Value) -> i64 {
    ai["pairAnswerAt"].as_i64().unwrap_or(0)
}

/// The answer fields of an AI, taken from another device's copy of it when
/// that one's answer is the newer.
const ANSWER_FIELDS: &[&str] = &["mergedWith", "apartFrom", "pairAnswerAt"];

/// AIs the person said are one become one in what they see. Of each group
/// linked by `mergedWith`, the one with the smallest founding key leads, on
/// every device alike; each other takes `foldedInto: <the leader's founding
/// key>`. A folded entry stays in the list with its cell, so the move, the
/// backup and the restore treat it as before; what the person sees leaves
/// it out, and the leader's lists and memory read it too (`folded_into`).
/// The newest settings of the group go to the leader. An entry no longer
/// linked loses the mark. Returns how many marks changed.
pub(crate) fn fold_twins(list: &mut [serde_json::Value]) -> u32 {
    let mut changed = 0u32;
    // A fold from before the answer existed is the answer.
    for ai in list.iter_mut() {
        if merged_with(ai).is_none() {
            if let Some(leader) = ai["foldedInto"].as_str().filter(|f| !f.is_empty()).map(String::from) {
                if !is_apart_from(ai, &leader) {
                    ai["mergedWith"] = serde_json::json!(leader);
                    if answer_at(ai) == 0 {
                        ai["pairAnswerAt"] = serde_json::json!(1);
                    }
                    changed += 1; // written down once, so it is stored and travels
                }
            }
        }
    }
    // Groups: the entries joined by a link, either way round.
    let n = list.len();
    let live: Vec<bool> = list.iter().map(|ai| is_active(ai) && founding_of(ai).is_some()).collect();
    let mut group: Vec<usize> = (0..n).collect();
    fn root(group: &mut Vec<usize>, mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for i in 0..n {
        if !live[i] {
            continue;
        }
        let Some(other) = merged_with(&list[i]).map(String::from) else { continue };
        let Some(j) = (0..n).find(|j| *j != i && live[*j] && founding_of(&list[*j]).as_deref() == Some(other.as_str())) else { continue };
        // "Not one", said on either, stands against a link (an answer is
        // written to both, and the newer one is taken whole from another
        // device, so the two only disagree for a round).
        let me = founding_of(&list[i]).unwrap_or_default();
        if is_apart_from(&list[i], &other) || is_apart_from(&list[j], &me) {
            continue;
        }
        let (a, b) = (root(&mut group, i), root(&mut group, j));
        if a != b {
            group[a] = b;
        }
    }
    let mut lead_of: Vec<Option<String>> = vec![None; n];
    let roots: Vec<usize> = (0..n).map(|i| root(&mut group, i)).collect();
    for r in 0..n {
        let members: Vec<usize> = (0..n).filter(|i| live[*i] && roots[*i] == r).collect();
        if members.len() < 2 {
            continue;
        }
        let leader = *members.iter().min_by_key(|j| founding_of(&list[**j]).unwrap_or_default()).expect("not empty");
        // The starter's place in the list (a per-device stamp a follower
        // may hold alone) goes with the AI the person sees.
        if list[leader]["seedSlot"].is_null() {
            if let Some(slot) = members.iter().find_map(|j| list[*j]["seedSlot"].as_u64()) {
                list[leader]["seedSlot"] = serde_json::json!(slot);
            }
        }
        // The newest settings of the group, once per group.
        let newest = *members.iter().max_by_key(|j| updated_at(&list[**j])).expect("not empty");
        if newest != leader && updated_at(&list[newest]) > updated_at(&list[leader]) {
            let from = list[newest].clone();
            for f in FOLDED_SETTINGS {
                match from.get(*f) {
                    Some(v) => list[leader][*f] = v.clone(),
                    None => {
                        if let Some(obj) = list[leader].as_object_mut() {
                            obj.remove(*f);
                        }
                    }
                }
            }
            list[leader]["updatedAt"] = from["updatedAt"].clone();
        }
        let lead_founding = founding_of(&list[leader]);
        for m in members {
            if m != leader {
                lead_of[m] = lead_founding.clone();
            }
        }
    }
    for (ai, lead) in list.iter_mut().zip(lead_of) {
        let now = ai["foldedInto"].as_str().map(String::from);
        if now != lead {
            match lead {
                Some(l) => ai["foldedInto"] = serde_json::json!(l),
                None => {
                    if let Some(obj) = ai.as_object_mut() {
                        obj.remove("foldedInto");
                    }
                }
            }
            changed += 1;
        }
    }
    changed
}

/// Two listed AIs that look like one, with no answer between them yet.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Lookalike {
    /// Founding keys of the two.
    pub a: String,
    pub b: String,
    pub name: String,
    /// "starter": the same starter under the same name (the person is asked
    /// with a card). "own": two AIs the person made under the same name (a
    /// quiet line on Your AIs only).
    pub kind: &'static str,
}

/// The pairs the person has not been asked about, or has not answered.
pub(crate) fn lookalikes(list: &[serde_json::Value]) -> Vec<Lookalike> {
    let shown: Vec<&serde_json::Value> = list.iter().filter(|ai| is_active(ai) && founding_of(ai).is_some() && !ai["foldedInto"].is_string()).collect();
    let mut out = Vec::new();
    for (i, a) in shown.iter().enumerate() {
        for b in shown.iter().skip(i + 1) {
            let (fa, fb) = (founding_of(a).unwrap_or_default(), founding_of(b).unwrap_or_default());
            if fa == fb || is_apart_from(a, &fb) || is_apart_from(b, &fa) || merged_with(a) == Some(fb.as_str()) || merged_with(b) == Some(fa.as_str()) {
                continue;
            }
            let (Some(na), Some(nb)) = (a["name"].as_str(), b["name"].as_str()) else { continue };
            if na.trim().is_empty() || na.trim().to_lowercase() != nb.trim().to_lowercase() {
                continue;
            }
            // The same starter: by the personality they still share, or by
            // the slot both were seeded into (the Work set gives all three
            // one personality; the slot tells Assistant from Coder).
            let same_slot = a["seedSlot"].as_u64().is_some() && a["seedSlot"].as_u64() == b["seedSlot"].as_u64();
            let kind = if same_ai(a, b) || same_slot { "starter" } else { "own" };
            out.push(Lookalike { a: fa, b: fb, name: na.to_string(), kind });
        }
    }
    out
}

/// `fold_twins` on a stored list, and what a new fold brings with it on this
/// device: the documents the twin may read, the leader may read; a picture
/// the person gave the twin shows on a leader that has none of its own; and
/// the leader's search and recall index is rebuilt once, so it takes in the
/// twin's earlier conversations. Returns how many marks changed.
pub(crate) fn fold_and_carry(app: &tauri::AppHandle, list: &mut [serde_json::Value]) -> u32 {
    let already: std::collections::HashSet<String> = list.iter().filter(|ai| ai["foldedInto"].is_string()).filter_map(|ai| ai["id"].as_str().map(String::from)).collect();
    let changed = fold_twins(list);
    if changed == 0 {
        return 0;
    }
    let thumb_dir = crate::profile::root(app).ok().map(|r| r.join("thumbnails"));
    let mut new_folds = 0;
    for twin in list.iter().filter(|ai| ai["foldedInto"].is_string()) {
        let (Some(twin_id), Some(lead_founding)) = (twin["id"].as_str(), twin["foldedInto"].as_str()) else { continue };
        if already.contains(twin_id) {
            continue;
        }
        let Some(leader_id) = list.iter().find(|ai| !ai["foldedInto"].is_string() && founding_of(ai).as_deref() == Some(lead_founding)).and_then(|ai| ai["id"].as_str()) else { continue };
        new_folds += 1;
        match crate::corpus::share_grants(app, twin_id, leader_id) {
            Ok(n) if n > 0 => log::info!("[config-sync] {} document(s) its twin could read, {} can read", n, crate::report_scrub::nth("AI", twin["name"].as_str().unwrap_or("the AI"))),
            Ok(_) => {}
            Err(e) => log::warn!("[config-sync] the twin's documents could not be shared: {e}"),
        }
        if let Some(dir) = &thumb_dir {
            if has_own_picture(dir, twin_id) && !has_own_picture(dir, leader_id) && std::fs::copy(dir.join(format!("{twin_id}.jpg")), dir.join(format!("{leader_id}.jpg"))).is_ok() {
                mark_picture(dir, leader_id, false);
            }
        }
    }
    if new_folds > 0 {
        crate::vault_escrow::set_reembed_pending(app);
    }
    // Which conversations are an AI's just changed (a twin's are now the
    // leader's, or no longer): the next list read of each must be live. A
    // list read a moment before the fold was otherwise given again, without
    // the twin's conversations (the twins test, 2026-12-09: 2 runs of 4).
    for ai in list.iter() {
        if let Some(key) = ai["agentPubKey"].as_str().filter(|k| !k.is_empty()) {
            crate::conversation_cache::mark_stale(app, key);
        }
    }
    let names: Vec<String> = list.iter().filter(|ai| ai["foldedInto"].is_string()).filter_map(|ai| ai["name"].as_str().map(String::from)).collect();
    log::info!("[config-sync] {} mark(s) changed: {} AI(s) stand as one with their twin ({})", changed, names.len(), names.iter().map(|n| crate::report_scrub::nth("AI", n)).collect::<Vec<_>>().join(", "));
    changed
}

/// The entries folded into the AI whose founding key is `leader`.
pub(crate) fn folded_into<'a>(list: &'a [serde_json::Value], leader: &str) -> Vec<&'a serde_json::Value> {
    list.iter().filter(|ai| ai["foldedInto"].as_str() == Some(leader)).collect()
}

/// Which AIs have been talked to, as far as this device knows: its own (by
/// agent key) and the other devices' (by the founding key their
/// conversation lists carry). What decides whether a starter gives way.
#[derive(Default)]
pub(crate) struct Used {
    pub local_agents: std::collections::HashSet<String>,
    pub sibling_founding: std::collections::HashSet<String>,
}

impl Used {
    fn local(&self, ai: &serde_json::Value) -> bool {
        ai["agentPubKey"].as_str().is_some_and(|a| self.local_agents.contains(a))
            || founding_of(ai).is_some_and(|f| self.local_agents.contains(&f))
    }
    fn sibling(&self, ai: &serde_json::Value) -> bool {
        founding_of(ai).is_some_and(|f| self.sibling_founding.contains(&f))
    }
}

/// Does this device's starter give way to another device's AI in the same
/// starter slot (take its founding key and its settings)?
///
/// Every install seeds its own three starters before it can know the
/// identity has them already, and the wizard lets a person rename them or
/// swap the set before sign-in. So:
///   - a starter that has been talked to here never gives way: it is this
///     person's AI, with a history, and stays its own AI beside the other;
///   - an unused one gives way to one that has been talked to;
///   - of two unused ones, the one seeded first leads (`seededAt`; a
///     starter from before that stamp existed counts as the earliest), and
///     the smaller founding key between two seeded together. Both devices
///     read the same two stamps and keys, so exactly one of them gives
///     way, whichever reads the other first, and it is the newer install:
///     a second computer's wizard never renames the first computer's AIs,
///     talked to or not.
/// What was done to an unused starter in the wizard does not count: it is
/// minutes old, on a device that had not met the identity's AIs yet.
pub(crate) fn starter_gives_way(local: &serde_json::Value, sibling: &serde_json::Value, used: &Used) -> bool {
    if used.local(local) {
        return false;
    }
    if used.sibling(sibling) {
        return true;
    }
    match (founding_of(sibling), founding_of(local)) {
        (Some(theirs), Some(ours)) => (seeded_at(sibling), theirs) < (seeded_at(local), ours),
        _ => false,
    }
}

/// When a starter was seeded (ms epoch), 0 for one seeded before the stamp
/// existed: the earliest there is.
fn seeded_at(ai: &serde_json::Value) -> i64 {
    ai["seededAt"].as_i64().unwrap_or(0)
}

/// The same rule from the other side: will the sibling's starter give way
/// to this device's in the same slot? As far as this device knows: the
/// sibling's own view of what it has been talked to is the newer one, so a
/// starter held back here on a guess is added on a later round once its
/// conversations are listed.
pub(crate) fn sibling_starter_gives_way(local: &serde_json::Value, sibling: &serde_json::Value, used: &Used) -> bool {
    if used.sibling(sibling) {
        return false;
    }
    if used.local(local) {
        return true;
    }
    match (founding_of(sibling), founding_of(local)) {
        (Some(theirs), Some(ours)) => (seeded_at(local), ours) < (seeded_at(sibling), theirs),
        _ => false,
    }
}

/// Merge one sibling's AI list into ours. Returns the merged list, how many
/// were updated, how many added, and (sibling id → local id) for every AI
/// that was updated or added - the key the sibling's thumbnails are under.
pub(crate) fn merge_sibling_configs(
    local: Vec<serde_json::Value>,
    sibling: &[serde_json::Value],
    used: &Used,
) -> (Vec<serde_json::Value>, u32, u32, Vec<(String, String)>) {
    let mut merged = local;
    let (mut updated, mut added) = (0u32, 0u32);
    let mut touched: Vec<(String, String)> = Vec::new();
    let sibling_slots = starter_slots(sibling);
    for (s, s_slot) in sibling.iter().zip(sibling_slots) {
        let Some(founding) = founding_of(s) else { continue };
        let s_id = s["id"].as_str().unwrap_or("").to_string();
        let pos = merged.iter().position(|l| {
            founding_of(l).as_deref() == Some(founding.as_str())
                || l["id"] == founding.as_str()
                || (!s_id.is_empty() && l["restoredFromId"] == s_id.as_str())
        });
        // This device's own starter in the same slot, when it gives way
        // (`starter_gives_way`): it becomes the identity's slot-N AI (takes
        // its founding key and its settings, keeps this device's agent). One
        // that does not give way stays its own AI, and the sibling's is
        // added beside it below.
        let local_slots = starter_slots(&merged);
        let fold = pos.is_none()
            && s_slot.is_some()
            && merged.iter().zip(&local_slots).position(|(l, l_slot)| {
                *l_slot == s_slot
                    && founding_of(l).as_deref() == l["agentPubKey"].as_str()
                    && starter_gives_way(l, s, used)
            }).map(|i| { merged[i]["foundingKey"] = serde_json::json!(founding); i }).is_some();
        let pos = if fold {
            merged.iter().position(|l| founding_of(l).as_deref() == Some(founding.as_str()))
        } else {
            pos
        };
        match pos {
            Some(i) => {
                // The newer edit wins the fields (and the picture). A starter
                // that just gave way takes them whatever the times say: what
                // it carried was a seed, or a wizard's edit of one.
                let take_fields = fold || updated_at(s) > updated_at(&merged[i]);
                if take_fields {
                    for f in SYNCED_FIELDS {
                        match s.get(*f) {
                            Some(v) => merged[i][*f] = v.clone(),
                            None => {
                                if let Some(obj) = merged[i].as_object_mut() {
                                    obj.remove(*f);
                                }
                            }
                        }
                    }
                    if let Some(local_id) = merged[i]["id"].as_str() {
                        touched.push((s_id.clone(), local_id.to_string()));
                    }
                }
                // The person's answer about look-alikes: the newer one, whole,
                // whatever else was or was not edited since.
                if answer_at(s) > answer_at(&merged[i]) {
                    for f in ANSWER_FIELDS {
                        match s.get(*f) {
                            Some(v) => merged[i][*f] = v.clone(),
                            None => {
                                if let Some(obj) = merged[i].as_object_mut() {
                                    obj.remove(*f);
                                }
                            }
                        }
                    }
                    updated += 1;
                }
                if take_fields || fold {
                    if merged[i]["foundingKey"].as_str().map(|f| f.is_empty()).unwrap_or(true) {
                        merged[i]["foundingKey"] = serde_json::json!(founding);
                    }
                    updated += 1;
                }
            }
            // The sibling's own starter, which is about to give way to ours
            // on its device (the same rule, read from its side): not added
            // here in the meantime. Added, it would be left behind as an AI
            // no device lists once the sibling has taken our founding key.
            None if s_slot.is_some()
                && merged.iter().zip(&local_slots).any(|(l, l_slot)| {
                    *l_slot == s_slot
                        && founding_of(l).as_deref() == l["agentPubKey"].as_str()
                        && sibling_starter_gives_way(l, s, used)
                }) => {}
            None => {
                // New here: the founding key stands in as the id until this
                // device provisions its own agent for it (the front end's
                // provisioning pass re-keys it, keeping foundingKey).
                let mut entry = serde_json::json!({ "id": founding, "foundingKey": founding, "model": "auto:offline" });
                for f in SYNCED_FIELDS {
                    if let Some(v) = s.get(*f) {
                        entry[*f] = v.clone();
                    }
                }
                for f in ANSWER_FIELDS {
                    if let Some(v) = s.get(*f) {
                        entry[*f] = v.clone();
                    }
                }
                if !s_id.is_empty() {
                    entry["restoredFromId"] = serde_json::json!(s_id);
                }
                if entry["status"].is_null() {
                    entry["status"] = serde_json::json!("active");
                }
                merged.push(entry);
                added += 1;
                touched.push((s_id.clone(), founding.clone()));
            }
        }
    }
    (merged, updated, added, touched)
}

/// (local id, picture) for every local AI with no picture file whose
/// founding key has a picture on another device.
pub(crate) fn missing_pictures(
    local: &[serde_json::Value],
    sibling_pictures: &std::collections::HashMap<String, String>,
    has_file: impl Fn(&str) -> bool,
) -> Vec<(String, String)> {
    local
        .iter()
        .filter_map(|l| {
            let id = l["id"].as_str().filter(|i| !i.is_empty())?;
            if has_file(id) {
                return None;
            }
            let b64 = sibling_pictures.get(&founding_of(l)?)?;
            Some((id.to_string(), b64.clone()))
        })
        .collect()
}

/// One sibling's copy of a named object (Vault 1.6.1 reads the named
/// device's; a 1.6.0 Vault answers with the newest copy across devices).
async fn sibling_label(port: u16, device: &str, label: &str) -> Result<Option<serde_json::Value>, String> {
    let resp = http()
        .post(format!("http://127.0.0.1:{}/backup/retrieve", port))
        .header("Origin", VAULT_ORIGIN)
        .json(&crate::flowsta::with_identity(serde_json::json!({
            "client_id": YOAI_HOLOCHAIN_CLIENT_ID,
            "label": label,
            "across": "devices",
            "device": device,
        })))
        .send()
        .await
        .map_err(|e| format!("vault unreachable: {}", e))?;
    match resp.status() {
        reqwest::StatusCode::NOT_FOUND => return Ok(None),
        s if s.is_success() => {}
        _ => {
            let body: serde_json::Value = resp.json().await.unwrap_or_default();
            return Err(body["error"].as_str().unwrap_or("retrieve_failed").to_string());
        }
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| format!("bad retrieve response: {}", e))?;
    // Only a copy from another device counts; our own slot is not a sibling.
    if v["from_device"].is_null() {
        return Ok(None);
    }
    Ok(Some(v["data"].clone()))
}

fn ai_list(v: &serde_json::Value) -> Vec<serde_json::Value> {
    match &v["ai_configs"]["data"]["custom-ais"] {
        serde_json::Value::Array(a) => a.clone(),
        serde_json::Value::String(raw) => serde_json::from_str(raw).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// What the last round found - the Settings line reads this.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ConfigSyncState {
    /// ms epoch of the last completed round.
    pub checked_at: u64,
    /// The other devices holding copies here, as the Vault names them.
    pub devices: Vec<SyncedDevice>,
    /// This round's changes.
    pub updated: u32,
    pub added: u32,
    /// Every round's changes on this profile, added up.
    #[serde(default)]
    pub total_updated: u32,
    #[serde(default)]
    pub total_added: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct SyncedDevice {
    pub id: String,
    pub name: Option<String>,
    /// The device runs another Holochain generation: its configs still
    /// merge (they are JSON), but its conversations cannot reach this
    /// device until one of them updates - the Vault's own rule and words.
    pub needs_update: bool,
}

const STATE_FILE: &str = "config-sync.json";
const SIBLING_CONVERSATIONS_FILE: &str = "sibling-conversations.json";

/// One conversation another device backed up, as its manifest lists it -
/// enough to show it in the drawer before its records arrive here and to
/// fetch the copy for a read-only view (the design notes §3.3).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub(crate) struct SiblingConversation {
    pub device: String,
    pub device_name: Option<String>,
    /// `conv-<first 24 hex of the conversation hash>`.
    pub label: String,
    /// The object(s) holding its records (one, or parts).
    pub labels: Vec<String>,
    /// `transcript_v1_<the AI's original local id on that device>` - not
    /// meaningful here; `agent` is.
    pub role_name: String,
    /// The cell's agent on the authoring device = the AI's founding key
    /// when that device founded it (0.9.0 manifests; None before).
    pub agent: Option<String>,
    pub title: Option<String>,
    pub started_at: i64,
    pub records: u64,
}

fn sibling_conversations_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    crate::profile::root(app).ok().map(|r| r.join(SIBLING_CONVERSATIONS_FILE))
}

/// The other devices' conversation index as of the last round (empty
/// before one), without the conversations this device deleted: another
/// device's backup can still list one until its own next backup.
pub(crate) fn sibling_conversations(app: &tauri::AppHandle) -> Vec<SiblingConversation> {
    let ledger = crate::conversation_cache::deleted_ledger(app);
    let mut all: Vec<SiblingConversation> = sibling_conversations_path(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    all.retain(|c| !crate::conversation_cache::names_deleted(&ledger, &c.label, c.started_at));
    all
}

fn index_of(manifest: &serde_json::Value, device: &crate::vault_escrow::SiblingDevice) -> Vec<SiblingConversation> {
    // The manifest's own list of deletions outranks its list of
    // conversations (a backup that still lists one it names as deleted).
    let deleted: Vec<crate::conversation_cache::DeletedConversation> = serde_json::from_value(manifest["deleted"].clone()).unwrap_or_default();
    manifest["conversations"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    let label = c["label"].as_str()?.to_string();
                    if crate::conversation_cache::names_deleted(&deleted, &label, c["started_at"].as_i64().unwrap_or(0)) {
                        return None;
                    }
                    Some(SiblingConversation {
                        device: device.id.clone(),
                        device_name: device.name.clone(),
                        labels: c["labels"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_else(|| vec![label.clone()]),
                        label,
                        role_name: c["role_name"].as_str().unwrap_or("").to_string(),
                        agent: c["agent"].as_str().map(String::from),
                        title: c["title"].as_str().map(String::from),
                        started_at: c["started_at"].as_i64().unwrap_or(0),
                        records: c["records"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn state_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    crate::profile::root(app).ok().map(|r| r.join(STATE_FILE))
}

/// A round has saved its state in this run of the app. The state file
/// outlives the process, so without this a report read right after a start
/// showed the previous run's time as the last check (beta.15 matrices,
/// 10-20: "3 h ago" on all three machines, a minute after the update).
static CHECKED_THIS_RUN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Has a round checked the other devices since this run started?
pub fn checked_this_run() -> bool {
    CHECKED_THIS_RUN.load(std::sync::atomic::Ordering::Relaxed)
}

fn save_state(app: &tauri::AppHandle, state: &ConfigSyncState) {
    CHECKED_THIS_RUN.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut state = state.clone();
    if let Some(prev) = config_sync_status(app.clone()) {
        state.total_updated = prev.total_updated + state.updated;
        state.total_added = prev.total_added + state.added;
    } else {
        state.total_updated = state.updated;
        state.total_added = state.added;
    }
    if let Some(p) = state_path(app) {
        if let Ok(json) = serde_json::to_vec(&state) {
            let _ = std::fs::write(p, json);
        }
    }
}

/// The last round's result, for Settings → Flowsta Identity. `None` until a
/// round has completed on this profile.
#[tauri::command]
pub fn config_sync_status(app: tauri::AppHandle) -> Option<ConfigSyncState> {
    let p = state_path(&app)?;
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// One of the identity's devices, for Settings > Devices.
#[derive(Serialize, Clone, Debug)]
pub struct DeviceView {
    pub id: String,
    pub name: Option<String>,
    pub platform: Option<String>,
    pub this_device: bool,
    /// Its Vault was heard from in the last few minutes: unlocked and
    /// reachable. None when the Vault cannot say (an older Vault).
    pub here: Option<bool>,
    /// Seconds since this Vault last copied a change from it.
    pub last_change_secs_ago: Option<u64>,
    pub needs_update: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct DevicesView {
    /// "none" (no Vault found), "unlocked", "syncing" (locked and still
    /// syncing: backups keep passing and the devices are listed), "stopped"
    /// (locked with syncing stopped), "locked" (a Vault from before 1.8.0,
    /// which does not say).
    pub vault: String,
    pub devices: Vec<DeviceView>,
    /// The Vault is still reading the identity's devices (just started or
    /// unlocked): a short list is not the whole picture yet.
    pub catching_up: bool,
}

/// Catching up, not alone: the Vault says so, or it lists only this device
/// while this app already knows of others (copies from them, or an earlier
/// sync round named them) - an older Vault does not say (10-20).
pub(crate) fn catching_up(vault_says: Option<bool>, others_listed: usize, others_known_here: usize) -> bool {
    vault_says.unwrap_or(false) || (others_listed == 0 && others_known_here > 0)
}

/// The Vault's state as Settings names it, and whether it lists the
/// identity's devices in that state (a locked, still-syncing Vault does).
pub(crate) fn vault_state_of(unlocked: bool, syncing_while_locked: Option<bool>) -> (&'static str, bool) {
    match (unlocked, syncing_while_locked) {
        (true, _) => ("unlocked", true),
        (false, Some(true)) => ("syncing", true),
        (false, Some(false)) => ("stopped", false),
        (false, None) => ("locked", false),
    }
}

/// A device heard within this many announcement periods is "here".
pub(crate) fn is_here(heard_secs_ago: Option<u64>, announce_every_secs: u64) -> bool {
    heard_secs_ago.map(|s| s <= announce_every_secs * 2 + 60).unwrap_or(false)
}

/// The identity's devices as Settings shows them: the Vault's list (who is
/// there right now), when this device last took a change from each, and
/// which needs the update. Read-only, a second or so.
#[tauri::command]
pub async fn devices_view(app: tauri::AppHandle) -> DevicesView {
    let vault = flowsta::find_vault().await;
    let Some(port) = vault.port else {
        return DevicesView { vault: "none".into(), devices: Vec::new(), catching_up: false };
    };
    let (vault_state, lists_devices) = vault_state_of(vault.unlocked, vault.syncing_while_locked);
    if !lists_devices {
        return DevicesView { vault: vault_state.into(), devices: Vec::new(), catching_up: false };
    }
    let now = now_ms() / 1000;
    let listed: Option<serde_json::Value> = match http()
        .get(crate::flowsta::identity_query(format!("http://127.0.0.1:{}/devices", port)))
        .header("Origin", VAULT_ORIGIN)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r.json().await.ok(),
        _ => None,
    };
    let siblings = crate::vault_escrow::sibling_devices(port).await.unwrap_or_default();
    let status = config_sync_status(app.clone());
    let stale = |id: &str| status.as_ref().map(|s| s.devices.iter().any(|d| d.id == id && d.needs_update)).unwrap_or(false);
    let last_change = |id: &str| -> Option<u64> {
        let d = siblings.iter().find(|d| d.id == id)?;
        [d.ais_at.as_deref(), d.manifest_at.as_deref()]
            .into_iter()
            .flatten()
            .filter_map(|v| v.trim_matches('"').parse::<u64>().ok())
            .max()
            .map(|t| now.saturating_sub(t))
    };
    let vault_says = listed.as_ref().and_then(|v| v["catching_up"].as_bool());
    let devices = match listed {
        Some(v) => {
            let every = v["announce_every_secs"].as_u64().unwrap_or(120);
            v["devices"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|d| {
                    let id = d["device"].as_str()?.to_string();
                    let this_device = d["this_device"].as_bool().unwrap_or(false);
                    let heard = d["heard_at"].as_u64().map(|t| now.saturating_sub(t));
                    Some(DeviceView {
                        name: d["name"].as_str().map(str::to_string),
                        platform: d["platform"].as_str().map(str::to_string),
                        here: if this_device { Some(true) } else { Some(is_here(heard, every)) },
                        last_change_secs_ago: if this_device { None } else { last_change(&id) },
                        needs_update: !this_device && stale(&id),
                        this_device,
                        id,
                    })
                })
                .collect()
        }
        // An older Vault without the list: the devices this one holds copies
        // of, with no word on who is there now.
        None => {
            let mut out = vec![DeviceView { id: "this".into(), name: None, platform: None, this_device: true, here: Some(true), last_change_secs_ago: None, needs_update: false }];
            out.extend(siblings.iter().map(|d| DeviceView {
                id: d.id.clone(),
                name: d.name.clone(),
                platform: d.platform.clone(),
                this_device: false,
                here: None,
                last_change_secs_ago: last_change(&d.id),
                needs_update: stale(&d.id),
            }));
            out
        }
    };
    let others_listed = devices.iter().filter(|d| !d.this_device).count();
    let others_known_here = siblings.len().max(status.as_ref().map(|s| s.devices.len()).unwrap_or(0));
    DevicesView { vault: vault_state.into(), catching_up: catching_up(vault_says, others_listed, others_known_here), devices }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// One round: every sibling's manifest copy, merged into this device's AI
/// list. Returns (updated, added). Silent when not signed in or no Vault.
/// The manifest stamps the last completed round saw, per sibling. Reading a
/// sibling's manifest is the cost of a round; the stamps are free (they ride
/// the backup list), so a round that would read the same manifests again is
/// skipped - which is what lets the rounds run every minute.
static LAST_STAMPS: std::sync::Mutex<Option<Vec<(String, crate::line_facts::Stamps)>>> = std::sync::Mutex::new(None);

fn stamps_of(devices: &[crate::vault_escrow::SiblingDevice]) -> Vec<(String, crate::line_facts::Stamps)> {
    devices.iter().map(|d| (d.id.clone(), crate::line_facts::Stamps::of(d))).collect()
}

/// Did this sibling's manifest move since the last round? (Unknown = yes.)
/// The Vault holds a newer copy of the sibling's manifest than of its small
/// `ais` object. The small object is fetched on its own and can lag (a copy
/// replaced on the other device while it was being fetched); an older one
/// must not hide a newer edit.
fn manifest_newer(device: &crate::vault_escrow::SiblingDevice) -> bool {
    use crate::line_facts::stamp_ms;
    match (stamp_ms(&device.manifest_at), stamp_ms(&device.ais_at)) {
        (Some(m), Some(a)) => m > a,
        (Some(_), None) => true,
        _ => false,
    }
}

fn manifest_moved(last: Option<&Vec<(String, crate::line_facts::Stamps)>>, device: &crate::vault_escrow::SiblingDevice) -> bool {
    last.and_then(|l| l.iter().find(|(id, _)| *id == device.id))
        .map(|(_, s)| s.manifest_at != device.manifest_at)
        .unwrap_or(true)
}

/// Where the other devices are on the move, read alone, merging nothing:
/// the same reads as a round's. A profile that knows nothing of them yet
/// (its first start) asks this before its lines start, so a new computer on
/// an identity whose devices have moved starts on the 0.7 line, not on 0.6
/// alone, and one beside a device still on 0.6 starts with it. Returns
/// whether the facts were taken (a Vault still reading the identity's
/// records says nothing yet).
pub(crate) async fn facts_round(app: &tauri::AppHandle) -> Result<bool, String> {
    let port = crate::vault_escrow::escrow_port(app, true).await.map_err(|s| s.error.unwrap_or(s.state))?;
    let devices = crate::vault_escrow::sibling_devices(port).await?;
    if crate::line_facts::vault_catching_up(port).await {
        return Ok(false);
    }
    let root = crate::profile::root(app)?;
    let prior = crate::line_facts::LineFacts::load(&root).unwrap_or_default();
    let local_material = crate::vault_escrow::local_recovery(app).ok();
    let mut seen: Vec<crate::line_facts::KnownSibling> = Vec::new();
    for device in &devices {
        let fast = sibling_label(port, &device.id, crate::vault_escrow::AIS_LABEL).await.ok().flatten();
        let newer = manifest_newer(device);
        let manifest = if fast.is_none() || newer {
            sibling_label(port, &device.id, crate::vault_escrow::MANIFEST_LABEL).await.ok().flatten()
        } else {
            None
        };
        let newest = if newer { manifest.as_ref().or(fast.as_ref()) } else { fast.as_ref().or(manifest.as_ref()) };
        let generation = newest.and_then(|m| m["network_generation"].as_str()).map(String::from);
        seen.push(crate::line_facts::observe(port, device, prior.siblings.iter().find(|s| s.id == device.id), generation, local_material.as_ref()).await);
    }
    crate::line_facts::take_round(&root, seen)?;
    Ok(true)
}

/// `force`: read every manifest even when no sibling's has moved (Settings'
/// "sync now", and every fifth background round, so a stamp the list did
/// not carry cannot hide a change for long).
pub(crate) async fn sync_from_siblings(app: &tauri::AppHandle, force: bool) -> Result<(u32, u32), String> {
    use tauri_plugin_store::StoreExt;
    let port = crate::vault_escrow::escrow_port(app, true).await.map_err(|s| s.error.unwrap_or(s.state))?;
    let devices = crate::vault_escrow::sibling_devices(port).await?;
    let stamps = stamps_of(&devices);
    let last_stamps = LAST_STAMPS.lock().unwrap().clone();
    if !force && last_stamps.as_ref() == Some(&stamps) {
        return Ok((0, 0));
    }
    // Where each device is on the move (`line_facts`). A Vault still reading
    // the identity's records may list too few devices: then this round says
    // nothing about them and the facts last known stand.
    let root = crate::profile::root(app)?;
    let catching_up = crate::line_facts::vault_catching_up(port).await;
    let prior = crate::line_facts::LineFacts::load(&root).unwrap_or_default();
    let local_material = crate::vault_escrow::local_recovery(app).ok();
    let mut seen: Vec<crate::line_facts::KnownSibling> = Vec::new();
    if devices.is_empty() {
        if !catching_up {
            crate::line_facts::take_round(&root, seen)?;
        }
        save_state(app, &ConfigSyncState { checked_at: now_ms(), ..Default::default() });
        *LAST_STAMPS.lock().unwrap() = Some(stamps);
        return Ok((0, 0));
    }
    let mut synced: Vec<SyncedDevice> = Vec::new();
    // The siblings' conversation lists: kept from the last round for every
    // device whose manifest is not read this time.
    let mut sibling_index: Vec<SiblingConversation> = sibling_conversations_path(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let store = app
        .store(crate::profile::store_path(app, "ai-data.json"))
        .map_err(|e| e.to_string())?;
    let mut local: Vec<serde_json::Value> = match store.get("custom-ais") {
        Some(serde_json::Value::Array(a)) => a,
        Some(serde_json::Value::String(raw)) => serde_json::from_str(&raw).unwrap_or_default(),
        _ => Vec::new(),
    };
    let (mut total_updated, mut total_added) = (0u32, 0u32);
    // The AIs deleted on any device: the ones noted here, and below the
    // ones each other device has noted.
    let mut deleted: std::collections::HashMap<String, u64> =
        store.get(DELETED_AIS_KEY).map(|v| deleted_foundings(&v)).unwrap_or_default().into_iter().collect();
    let deleted_before = deleted.len();
    let thumb_dir = crate::profile::root(app).map_err(|e| e.to_string())?.join("thumbnails");
    // Every sibling AI's picture by founding key, first device first.
    let mut sibling_pictures: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for device in &devices {
        let short = &device.id[..device.id.len().min(8)];
        // The small object carries the AIs, pictures, knowledge and cards
        // (~400 KB, written when they change); the manifest (~2 MB) is read
        // only when it moved, or when the sibling writes no small object yet.
        let fast = match sibling_label(port, &device.id, crate::vault_escrow::AIS_LABEL).await {
            Ok(v) => v,
            Err(e) => {
                log::warn!("[config-sync] ais from {}: {}", short, e);
                None
            }
        };
        let manifest_newer = manifest_newer(device);
        let manifest = if force || fast.is_none() || manifest_newer || manifest_moved(last_stamps.as_ref(), device) {
            match sibling_label(port, &device.id, crate::vault_escrow::MANIFEST_LABEL).await {
                Ok(m) => m,
                Err(e) => {
                    log::warn!("[config-sync] manifest from {}: {}", short, e);
                    None
                }
            }
        } else {
            None
        };
        let newest = if manifest_newer { manifest.as_ref().or(fast.as_ref()) } else { fast.as_ref().or(manifest.as_ref()) };
        let generation = newest.and_then(|m| m["network_generation"].as_str()).map(String::from);
        let known = crate::line_facts::observe(port, device, prior.siblings.iter().find(|s| s.id == device.id), generation, local_material.as_ref()).await;
        synced.push(SyncedDevice {
            id: device.id.clone(),
            name: device.name.clone(),
            needs_update: known.needs_update(),
        });
        seen.push(known);
        if let Some(manifest) = &manifest {
            sibling_index.retain(|c| c.device != device.id);
            sibling_index.extend(index_of(manifest, device));
            // What that device deleted stays deleted here as well.
            let theirs: Vec<crate::conversation_cache::DeletedConversation> = serde_json::from_value(manifest["deleted"].clone()).unwrap_or_default();
            let noted = crate::conversation_cache::fold_deleted(app, theirs);
            if noted > 0 {
                log::info!("[config-sync] {} deleted conversation(s) noted from {}", noted, crate::report_scrub::nth("device", device.name.as_deref().unwrap_or("another device")));
            }
            // The sibling's memory while it is off: its facts and its rows.
            if let Some(hc) = app.try_state::<std::sync::Arc<crate::commands_holochain::HolochainState>>() {
                if let Ok(key) = hc.get().and_then(|m| m.data_key()) {
                    let (f, r) = crate::memory_rows::fold_sibling_person_memory(app, &key, manifest);
                    // What that device changed in memory, for Recently here:
                    // said to be made there, and undone from here like any other.
                    let c = manifest["memory_changes"]["raw_b64"]
                        .as_str()
                        .and_then(|b| {
                            use base64::Engine;
                            base64::engine::general_purpose::STANDARD.decode(b).ok()
                        })
                        .map(|raw| crate::memory_items::fold_changes(app, &key, &raw, Some(device.name.as_deref().unwrap_or("another device"))))
                        .unwrap_or(0);
                    if f + r + c > 0 {
                        log::info!("[config-sync] memory from {}: {} fact(s), {} row(s), {} change(s) folded in", crate::report_scrub::nth("device", device.name.as_deref().unwrap_or("another device")), f, r, c);
                    }
                }
            }
        }
        let Some(manifest) = (if manifest_newer { manifest.or(fast) } else { fast.or(manifest) }) else { continue };
        // What that device deleted is read before its list: a device that
        // deleted its last AI has an empty list and still has this to say.
        for (founding, at) in deleted_foundings(&manifest["ai_configs"]["data"][DELETED_AIS_KEY]) {
            deleted.entry(founding).or_insert(at);
        }
        // A deleted AI is not taken from a device that still lists it.
        let sibling: Vec<serde_json::Value> = ai_list(&manifest)
            .into_iter()
            .filter(|s| founding_of(s).map(|f| !deleted.contains_key(&f)).unwrap_or(true))
            .collect();
        if sibling.is_empty() {
            continue;
        }
        if let Some(thumbs) = manifest["thumbnails"]["data"].as_object() {
            for s in &sibling {
                let (Some(founding), Some(b64)) = (founding_of(s), s["id"].as_str().and_then(|id| thumbs.get(id)).and_then(|v| v.as_str())) else { continue };
                sibling_pictures.entry(founding).or_insert_with(|| b64.to_string());
            }
        }
        let used = Used {
            local_agents: local
                .iter()
                .filter_map(|l| l["agentPubKey"].as_str())
                .filter(|a| crate::conversation_cache::read_cache(app, a).map(|c| !c.is_empty()).unwrap_or(false))
                .map(String::from)
                .collect(),
            sibling_founding: sibling_index.iter().filter_map(|c| c.agent.clone()).collect(),
        };
        let (merged, updated, added, touched) = merge_sibling_configs(local, &sibling, &used);
        local = merged;
        total_updated += updated;
        total_added += added;
        // The sibling's document cards: listed here, marked with the device,
        // grants mapped to this device's ids for the same AIs.
        if let Some(corpus) = manifest.get("corpus").and_then(|c| c.get("data")).cloned() {
            if let Ok(mut records) = serde_json::from_value::<crate::corpus::CorpusRecords>(corpus) {
                let ids = sibling_ai_map(&sibling, &local);
                for d in records.documents.iter_mut() {
                    d.ai_ids = d.ai_ids.iter().filter_map(|id| ids.get(id).cloned()).collect();
                }
                records.documents.retain(|d| !d.ai_ids.is_empty());
                if !records.documents.is_empty() {
                    if let Some(hc) = app.try_state::<std::sync::Arc<crate::commands_holochain::HolochainState>>() {
                        if let Ok(key) = hc.get().and_then(|m| m.data_key()) {
                            let name = device.name.clone().unwrap_or_else(|| "another device".to_string());
                            match crate::corpus::fold_sibling_records(app, &key, &records, &name) {
                                Ok(n) if n > 0 => {
                                    log::info!("[config-sync] {} document card(s) listed from {}", n, crate::report_scrub::nth("device", &name));
                                    let _ = app.emit("knowledge-documents-changed", serde_json::json!({ "device": name, "listed": n }));
                                }
                                Ok(_) => {}
                                Err(e) => log::warn!("[config-sync] document cards from {}: {}", crate::report_scrub::nth("device", &name), e),
                            }
                        }
                    }
                }
            }
        }
        // The sibling's thumbnails for every AI that just took its config.
        if let Some(thumbs) = manifest["thumbnails"]["data"].as_object() {
            let _ = std::fs::create_dir_all(&thumb_dir);
            for (sibling_id, local_id) in &touched {
                let Some(b64) = thumbs.get(sibling_id).and_then(|v| v.as_str()) else { continue };
                use base64::Engine;
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                    if std::fs::write(thumb_dir.join(format!("{}.jpg", local_id)), bytes).is_ok() {
                        mark_picture(&thumb_dir, local_id, false);
                    }
                }
            }
        }
    }
    // Deletes, now that every device has been read (a device read early in
    // the round may have handed over an AI a later one says was deleted).
    let (kept, dropped, erase) = apply_deleted(local, &deleted);
    local = kept;
    total_added = total_added.saturating_sub(dropped);
    if deleted.len() != deleted_before {
        let mut list: Vec<(&String, &u64)> = deleted.iter().collect();
        list.sort_by_key(|(_, at)| **at);
        let list: Vec<serde_json::Value> = list.into_iter().rev().take(500).rev().map(|(f, at)| serde_json::json!({ "founding": f, "at": at })).collect();
        store.set(DELETED_AIS_KEY, serde_json::json!(list));
        if dropped > 0 {
            store.set("custom-ais", serde_json::json!(local));
        }
        store.save().map_err(|e| e.to_string())?;
        log::info!("[config-sync] {} AI delete(s) learned from the other devices", deleted.len() - deleted_before);
    }
    if !erase.is_empty() {
        log::info!("[config-sync] {} AI(s) here were deleted on another device: erasing them here", erase.len());
        let _ = app.emit("ais-deleted-elsewhere", serde_json::json!({ "ids": erase }));
    }
    // An AI here with no picture at all takes the one its other devices
    // have: whatever step lost or never wrote it, the pictures converge.
    let missing = missing_pictures(&local, &sibling_pictures, |id| has_own_picture(&thumb_dir, id));
    if !missing.is_empty() {
        use base64::Engine;
        let _ = std::fs::create_dir_all(&thumb_dir);
        let mut filled = 0;
        for (local_id, b64) in &missing {
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                let path = thumb_dir.join(format!("{}.jpg", local_id));
                // A starter wearing its character's face is marked a stand-in
                // on every start, and the other device's copy is the same
                // face: nothing to fill (three writes and a refresh of every
                // card each start, 10-19). It stays a stand-in, so a picture
                // the person chooses on another device still replaces it.
                if std::fs::read(&path).map(|have| have == bytes).unwrap_or(false) {
                    continue;
                }
                if std::fs::write(&path, bytes).is_ok() {
                    mark_picture(&thumb_dir, local_id, false);
                    filled += 1;
                }
            }
        }
        if filled > 0 {
            log::info!("[config-sync] {} picture(s) filled in from the other devices", filled);
            let _ = app.emit("ai-configs-changed", serde_json::json!({ "updated": 0, "added": 0, "pictures": filled }));
        }
    }
    if let Some(p) = sibling_conversations_path(app) {
        if let Ok(json) = serde_json::to_vec(&sibling_index) {
            let _ = std::fs::write(p, json);
        }
    }
    if !catching_up {
        crate::line_facts::take_round(&root, seen)?;
    }
    save_state(app, &ConfigSyncState { checked_at: now_ms(), devices: synced, updated: total_updated, added: total_added, ..Default::default() });
    // Starters that stand twice (a second computer added before joins
    // folded) become one, the same one on every device.
    let folded = fold_and_carry(app, &mut local);
    if total_updated + total_added + folded > 0 {
        store.set("custom-ais", serde_json::json!(local));
        store.save().map_err(|e| e.to_string())?;
        if total_updated + total_added > 0 {
            log::info!("[config-sync] AIs from the other devices: {} updated, {} added", total_updated, total_added);
        }
        let _ = app.emit("ai-configs-changed", serde_json::json!({ "updated": total_updated, "added": total_added, "folded": folded }));
    }
    *LAST_STAMPS.lock().unwrap() = Some(stamps);
    Ok((total_updated, total_added))
}

/// Fold the stored list's twins with no other device asked: the doubles are
/// in this device's own list, and the other computer may be off or gone.
/// Returns how many marks changed.
pub(crate) fn fold_stored_twins(app: &tauri::AppHandle) -> Result<u32, String> {
    use tauri_plugin_store::StoreExt;
    let store = app.store(crate::profile::store_path(app, "ai-data.json")).map_err(|e| e.to_string())?;
    let mut list = match store.get("custom-ais") {
        Some(serde_json::Value::Array(a)) => a,
        Some(serde_json::Value::String(raw)) => serde_json::from_str::<Vec<serde_json::Value>>(&raw).unwrap_or_default(),
        _ => return Ok(0),
    };
    let folded = fold_and_carry(app, &mut list);
    if folded > 0 {
        store.set("custom-ais", serde_json::json!(list));
        store.save().map_err(|e| e.to_string())?;
        let _ = app.emit("ai-configs-changed", serde_json::json!({ "updated": 0, "added": 0, "folded": folded }));
    }
    Ok(folded)
}

// --- Look-alikes: what the person is asked, and their answer --------------

/// A look-alike pair as the page shows it: who each is, where it came from
/// and how much it holds.
#[derive(Serialize, Clone, Debug)]
pub struct LookalikeView {
    pub a: String,
    pub b: String,
    pub name: String,
    /// "starter" (asked with a card) or "own" (a quiet line on Your AIs).
    pub kind: &'static str,
    pub a_conversations: u64,
    pub b_conversations: u64,
    /// None: made on this computer. Some(name): from that device (empty
    /// when the Vault has no name for it).
    pub a_from: Option<String>,
    pub b_from: Option<String>,
}

/// Conversations an AI holds as far as this device knows: this device's
/// list for its agent, or the other devices' lists for its founding key,
/// whichever is longer (they overlap once the records have arrived).
fn conversations_known(app: &tauri::AppHandle, ai: &serde_json::Value, siblings: &[SiblingConversation]) -> u64 {
    let here = ai["agentPubKey"].as_str().and_then(|a| crate::conversation_cache::read_cache(app, a).ok()).map(|c| c.len() as u64).unwrap_or(0);
    let there = founding_of(ai).map(|f| siblings.iter().filter(|c| c.agent.as_deref() == Some(f.as_str())).count() as u64).unwrap_or(0);
    here.max(there)
}

/// Where an AI came from: None when this computer made it.
fn origin_of(ai: &serde_json::Value, siblings: &[SiblingConversation]) -> Option<String> {
    let founding = founding_of(ai)?;
    if ai["agentPubKey"].as_str() == Some(founding.as_str()) {
        return None;
    }
    Some(siblings.iter().find(|c| c.agent.as_deref() == Some(founding.as_str())).and_then(|c| c.device_name.clone()).unwrap_or_default())
}

fn stored_ais(app: &tauri::AppHandle) -> Result<(std::sync::Arc<tauri_plugin_store::Store<tauri::Wry>>, Vec<serde_json::Value>), String> {
    use tauri_plugin_store::StoreExt;
    let store = app.store(crate::profile::store_path(app, "ai-data.json")).map_err(|e| e.to_string())?;
    let list = match store.get("custom-ais") {
        Some(serde_json::Value::Array(a)) => a,
        Some(serde_json::Value::String(raw)) => serde_json::from_str::<Vec<serde_json::Value>>(&raw).unwrap_or_default(),
        _ => Vec::new(),
    };
    Ok((store, list))
}

/// The pairs of listed AIs that look like one AI and have no answer yet.
#[tauri::command]
pub fn ai_lookalikes(app: tauri::AppHandle) -> Vec<LookalikeView> {
    let Ok((_, list)) = stored_ais(&app) else { return Vec::new() };
    let siblings = sibling_conversations(&app);
    lookalikes(&list)
        .into_iter()
        .filter_map(|p| {
            let a = list.iter().find(|ai| founding_of(ai).as_deref() == Some(p.a.as_str()))?;
            let b = list.iter().find(|ai| founding_of(ai).as_deref() == Some(p.b.as_str()))?;
            Some(LookalikeView {
                a_conversations: conversations_known(&app, a, &siblings),
                b_conversations: conversations_known(&app, b, &siblings),
                a_from: origin_of(a, &siblings),
                b_from: origin_of(b, &siblings),
                a: p.a,
                b: p.b,
                name: p.name,
                kind: p.kind,
            })
        })
        .collect()
}

/// One AI that stands as part of another since the person said they are one.
#[derive(Serialize, Clone, Debug)]
pub struct MergedView {
    /// The AI the person sees.
    pub leader: String,
    /// The one standing as part of it.
    pub other: String,
    pub other_from: Option<String>,
    pub other_conversations: u64,
}

/// Everything the page needs about AIs that look alike or were joined: the
/// pairs still to ask about, the ones joined (to offer "Separate them
/// again"), and where each listed AI came from (the tag two AIs of one name
/// carry so the person can tell them apart).
#[derive(Serialize, Clone, Debug, Default)]
pub struct PairingView {
    pub lookalikes: Vec<LookalikeView>,
    pub merged: Vec<MergedView>,
    /// founding key -> None (made on this computer) or the device it came from.
    pub origins: std::collections::HashMap<String, Option<String>>,
}

#[tauri::command]
pub fn ai_pairing(app: tauri::AppHandle) -> PairingView {
    let Ok((_, list)) = stored_ais(&app) else { return PairingView::default() };
    let siblings = sibling_conversations(&app);
    let merged = list
        .iter()
        .filter(|ai| is_active(ai))
        .filter_map(|ai| {
            Some(MergedView {
                leader: ai["foldedInto"].as_str().filter(|f| !f.is_empty())?.to_string(),
                other: founding_of(ai)?,
                other_from: origin_of(ai, &siblings),
                other_conversations: conversations_known(&app, ai, &siblings),
            })
        })
        .collect();
    let origins = list.iter().filter_map(|ai| Some((founding_of(ai)?, origin_of(ai, &siblings)))).collect();
    PairingView { lookalikes: ai_lookalikes(app), merged, origins }
}

/// Settings that add up when two AIs become one: what either carried, the
/// one AI carries.
const COMBINED_LISTS: &[&str] = &["skills", "mcp"];
/// Their "switched off for now" lists: off on the one AI only when no side
/// had it on.
const OFF_LISTS: &[(&str, &str)] = &[("skillsOff", "skills"), ("mcpOff", "mcp")];
/// Settings that hold one value: the one AI takes them from the side with
/// more conversations (the one the person knows best).
const SINGLE_SETTINGS: &[&str] = &["description", "emoji", "askBlurb", "lengthDisposition", "defaultMode", "useEmojis", "sampling", "baseArchetypeId", "systemPrompt"];

fn strings(v: &serde_json::Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// The settings of the one AI two become (`a` holds `a_conversations`).
/// Nothing a person added disappears: lists are combined; a single value
/// comes from the side with more conversations (`a` on a tie).
pub(crate) fn combined_settings(a: &serde_json::Value, a_conversations: u64, b: &serde_json::Value, b_conversations: u64) -> serde_json::Map<String, serde_json::Value> {
    let (richer, other) = if b_conversations > a_conversations { (b, a) } else { (a, b) };
    let mut out = serde_json::Map::new();
    for f in SINGLE_SETTINGS {
        match richer.get(*f).filter(|v| !v.is_null()).or_else(|| other.get(*f).filter(|v| !v.is_null())) {
            Some(v) => { out.insert(f.to_string(), v.clone()); }
            None => {}
        }
    }
    for f in COMBINED_LISTS {
        let mut all = strings(&richer[*f]);
        for x in strings(&other[*f]) {
            if !all.contains(&x) {
                all.push(x);
            }
        }
        if !all.is_empty() || richer.get(*f).is_some() || other.get(*f).is_some() {
            out.insert(f.to_string(), serde_json::json!(all));
        }
    }
    for (off, carried) in OFF_LISTS {
        // On for a side: it carries it and has not switched it off.
        let on = |side: &serde_json::Value, x: &String| strings(&side[*carried]).contains(x) && !strings(&side[*off]).contains(x);
        let mut all: Vec<String> = Vec::new();
        for x in strings(&richer[*off]).into_iter().chain(strings(&other[*off])) {
            if !all.contains(&x) && !on(richer, &x) && !on(other, &x) {
                all.push(x);
            }
        }
        if !all.is_empty() || richer.get(*off).is_some() || other.get(*off).is_some() {
            out.insert(off.to_string(), serde_json::json!(all));
        }
    }
    out
}

/// Write the person's answer about a pair onto both, in a list. `merge`:
/// they are one (each links the other, and both take `settings`); else
/// they are two, and are not asked about again.
pub(crate) fn answer_pair(list: &mut [serde_json::Value], a: &str, b: &str, merge: bool, settings: Option<&serde_json::Map<String, serde_json::Value>>, now: i64) -> Result<(), String> {
    for (me, other) in [(a, b), (b, a)] {
        let ai = list.iter_mut().find(|ai| founding_of(ai).as_deref() == Some(me)).ok_or("that AI is not on this computer")?;
        let mut apart: Vec<String> = strings(&ai["apartFrom"]).into_iter().filter(|f| f != other).collect();
        if merge {
            ai["mergedWith"] = serde_json::json!(other);
            if let Some(settings) = settings {
                for (k, v) in settings {
                    ai[k.as_str()] = v.clone();
                }
                ai["updatedAt"] = serde_json::json!(now);
            }
        } else {
            apart.push(other.to_string());
            if merged_with(ai) == Some(other) {
                if let Some(obj) = ai.as_object_mut() {
                    obj.remove("mergedWith");
                }
            }
        }
        if let Some(obj) = ai.as_object_mut() {
            if apart.is_empty() {
                obj.remove("apartFrom");
            } else {
                obj.insert("apartFrom".into(), serde_json::json!(apart));
            }
            // A fold mark from before stands as nothing by itself now.
            if !merge && obj.get("foldedInto").and_then(|f| f.as_str()) == Some(other) {
                obj.remove("foldedInto");
            }
        }
        ai["pairAnswerAt"] = serde_json::json!(now);
    }
    Ok(())
}

/// The person's answer, stored, applied to what they see and sent on its
/// way to their other devices.
fn store_answer(app: &tauri::AppHandle, a: &str, b: &str, merge: bool) -> Result<(), String> {
    let (store, mut list) = stored_ais(app)?;
    let settings = if merge {
        let siblings = sibling_conversations(app);
        let find = |f: &str| list.iter().find(|ai| founding_of(ai).as_deref() == Some(f)).cloned().ok_or("that AI is not on this computer");
        let (ai_a, ai_b) = (find(a)?, find(b)?);
        let (ca, cb) = (conversations_known(app, &ai_a, &siblings), conversations_known(app, &ai_b, &siblings));
        // The picture of the side with more conversations shows on both,
        // when the person gave it one.
        if let (Ok(root), Some(ia), Some(ib)) = (crate::profile::root(app), ai_a["id"].as_str(), ai_b["id"].as_str()) {
            let dir = root.join("thumbnails");
            let (from, to) = if cb > ca { (ib, ia) } else { (ia, ib) };
            if has_own_picture(&dir, from) && std::fs::copy(dir.join(format!("{from}.jpg")), dir.join(format!("{to}.jpg"))).is_ok() {
                mark_picture(&dir, to, false);
            }
        }
        Some(combined_settings(&ai_a, ca, &ai_b, cb))
    } else {
        None
    };
    answer_pair(&mut list, a, b, merge, settings.as_ref(), now_ms() as i64)?;
    let folded = fold_and_carry(app, &mut list);
    store.set("custom-ais", serde_json::json!(list));
    store.save().map_err(|e| e.to_string())?;
    log::info!("[config-sync] the person said two AIs named alike are {}", if merge { "one AI" } else { "two AIs" });
    let _ = app.emit("ai-configs-changed", serde_json::json!({ "updated": 0, "added": 0, "folded": folded, "answered": true }));
    crate::vault_escrow::schedule_ai_backup(app);
    Ok(())
}

/// "Merge them": the two are one AI from now on, on every device.
#[tauri::command]
pub fn ai_pair_merge(app: tauri::AppHandle, a: String, b: String) -> Result<(), String> {
    store_answer(&app, &a, &b, true)
}

/// "Keep both" and "Separate them again": the two are two AIs, and the
/// question is not asked again.
#[tauri::command]
pub fn ai_pair_keep_apart(app: tauri::AppHandle, a: String, b: String) -> Result<(), String> {
    store_answer(&app, &a, &b, false)
}

/// `fold_stored_twins` now (the start of the app, tests).
#[tauri::command]
pub fn fold_twins_now(app: tauri::AppHandle) -> Result<u32, String> {
    fold_stored_twins(&app)
}

/// One round now (Settings, tests). The same answer the background round
/// records.
#[tauri::command]
pub async fn config_sync_now(app: tauri::AppHandle) -> Result<ConfigSyncState, String> {
    sync_from_siblings(&app, true).await?;
    Ok(config_sync_status(app).unwrap_or_default())
}

/// Rounds: the first shortly after start, then every minute while the app
/// is open. A round reads the siblings' manifests only when one of them
/// moved (the stamps on the backup list say so), and in full every fifth
/// minute regardless - so a change on another device shows here within a
/// minute or two, at the cost of one cheap list call a minute.
pub fn start_config_sync_rounds(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut wait = std::time::Duration::from_secs(40);
        let mut pass: u32 = 0;
        loop {
            tokio::time::sleep(wait).await;
            wait = std::time::Duration::from_secs(60);
            // With or without a Vault: this device's own list.
            if let Err(e) = fold_stored_twins(&app) {
                log::warn!("[config-sync] the stored AIs could not be checked for twins: {e}");
            }
            if flowsta::find_vault().await.port.is_none() {
                continue;
            }
            let force = pass % 5 == 0;
            pass += 1;
            // This device's own word first, so the others learn of a move
            // even while its backups are held.
            match crate::line_facts::report(&app).await {
                Ok(_) => {}
                Err(e) if e == "unlinked" || e == "vault_unavailable" || e == "vault_locked" || e == "identity_switched" || e == "identity_mismatch" => {}
                Err(e) => log::warn!("[line] could not tell the other devices: {}", e),
            }
            match sync_from_siblings(&app, force).await {
                Ok((0, 0)) => {}
                Ok((u, a)) => log::info!("[config-sync] round: {} updated, {} added", u, a),
                Err(e) if e == "unlinked" || e == "vault_unavailable" || e == "vault_locked" || e == "identity_switched" || e == "identity_mismatch" => {}
                Err(e) => log::warn!("[config-sync] round failed: {}", e),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    // A delete is carried between the person's devices: an AI deleted on
    // one is never taken back from another, and a device that still runs
    // it is told to erase it. Before 2026-12-15 a delete left no record,
    // and the next sync added the AI back from any device that had it
    // (seven came back at one start).
    const KEY_A: &str = "uhCAk_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const KEY_B: &str = "uhCAk_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn a_deleted_list_is_read_in_both_stored_forms_and_skips_what_is_not_a_key() {
        use super::deleted_foundings;
        let list = serde_json::json!([{ "founding": KEY_A, "at": 5 }, { "founding": "", "at": 6 }, { "founding": "short" }, { "at": 7 }, "junk"]);
        assert_eq!(deleted_foundings(&list), vec![(KEY_A.to_string(), 5)]);
        let as_text = serde_json::json!(list.to_string());
        assert_eq!(deleted_foundings(&as_text), vec![(KEY_A.to_string(), 5)]);
        assert!(deleted_foundings(&serde_json::Value::Null).is_empty());
    }

    #[test]
    fn a_deleted_ai_that_only_just_arrived_is_dropped_and_one_this_device_runs_is_named() {
        use super::apply_deleted;
        let deleted: std::collections::HashMap<String, u64> = [(KEY_A.to_string(), 1)].into_iter().collect();
        let local = vec![
            // Arrived from another device this round: no agent of its own yet.
            serde_json::json!({ "id": KEY_A, "foundingKey": KEY_A, "name": "Luna" }),
            // Not deleted anywhere.
            serde_json::json!({ "id": "dev-1", "agentPubKey": KEY_B, "name": "Reeves" }),
        ];
        let (kept, dropped, erase) = apply_deleted(local, &deleted);
        assert_eq!(dropped, 1);
        assert!(erase.is_empty());
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0]["name"], "Reeves");

        // The same AI, run by this device under its own agent: it stays in
        // the list for the front end to erase (records, memory, picture).
        let local = vec![serde_json::json!({ "id": "dev-2", "agentPubKey": KEY_B, "foundingKey": KEY_A, "name": "Luna" })];
        let (kept, dropped, erase) = apply_deleted(local, &deleted);
        assert_eq!((kept.len(), dropped), (1, 0));
        assert_eq!(erase, vec!["dev-2".to_string()]);

        // An AI founded here (no founding key of its own): known by its agent.
        let own = vec![serde_json::json!({ "id": "dev-3", "agentPubKey": KEY_A, "name": "Luna" })];
        assert_eq!(apply_deleted(own, &deleted).2, vec!["dev-3".to_string()]);

        // Nothing deleted: nothing changes.
        let none = std::collections::HashMap::new();
        let local = vec![serde_json::json!({ "id": KEY_A, "foundingKey": KEY_A })];
        let (kept, dropped, erase) = apply_deleted(local, &none);
        assert_eq!((kept.len(), dropped, erase.len()), (1, 0, 0));
    }

    #[test]
    fn the_newer_copy_of_a_siblings_ais_wins() {
        use super::manifest_newer;
        let d = |m: Option<&str>, a: Option<&str>| crate::vault_escrow::SiblingDevice {
            id: "d".into(),
            manifest_at: m.map(String::from),
            ais_at: a.map(String::from),
            ..Default::default()
        };
        // The small object lagged: the manifest was copied after the edit.
        assert!(manifest_newer(&d(Some("1794124570000"), Some("1794124508000"))));
        assert!(!manifest_newer(&d(Some("1794124508000"), Some("1794124570000"))), "the small object is the newer");
        assert!(!manifest_newer(&d(Some("5"), Some("5"))), "the same round: the small object");
        assert!(manifest_newer(&d(Some("5"), None)), "no small object held");
        assert!(!manifest_newer(&d(None, Some("5"))));
        assert!(!manifest_newer(&d(Some("x"), Some("5"))), "an unreadable stamp changes nothing");
    }

    #[test]
    fn an_empty_list_is_catching_up_when_others_are_known_here() {
        use super::catching_up;
        assert!(catching_up(Some(true), 2, 2), "the Vault says so");
        assert!(catching_up(None, 0, 2), "an older Vault lists only this device, copies from two others here");
        assert!(!catching_up(None, 0, 0), "nothing known of any other: the first device");
        assert!(!catching_up(Some(false), 2, 2));
    }

    #[test]
    fn a_device_heard_in_the_last_two_announcements_is_here() {
        use super::is_here;
        assert!(is_here(Some(30), 120));
        assert!(is_here(Some(290), 120), "two periods and a minute of slack");
        assert!(!is_here(Some(301), 120), "missed two announcements: locked, asleep or off");
        assert!(!is_here(None, 120), "never heard this session");
    }

    use super::{has_own_picture, mark_picture, merge_sibling_configs, missing_pictures, sibling_starter_gives_way, starter_gives_way, Used};
    use crate::vault_escrow::SiblingDevice;

    #[test]
    fn a_siblings_manifest_index_lists_its_conversations_with_their_objects() {
        let dev = SiblingDevice { id: "dev-a".into(), name: Some("Office PC".into()), ..Default::default() };
        let manifest = serde_json::json!({ "conversations": [
            { "label": "conv-aaaa", "role_name": "transcript_v1_local-1", "agent": "agentA", "title": "Hello", "started_at": 5, "records": 4, "labels": ["conv-aaaa", "conv-aaaa.2"] },
            { "label": "conv-bbbb", "role_name": "transcript_v1_agentA", "started_at": 6, "records": 2 },
            { "role_name": "no label - skipped" }
        ]});
        let idx = super::index_of(&manifest, &dev);
        assert_eq!(idx.len(), 2);
        assert_eq!(idx[0].labels, vec!["conv-aaaa", "conv-aaaa.2"]);
        assert_eq!(idx[1].labels, vec!["conv-bbbb"], "one object when the manifest names none");
        assert_eq!(idx[1].device_name.as_deref(), Some("Office PC"));
        assert_eq!(idx[0].agent.as_deref(), Some("agentA"));
        assert_eq!(idx[0].title.as_deref(), Some("Hello"));
        assert!(idx[1].agent.is_none(), "an older manifest names no agent");
        // A conversation the manifest names as deleted is not listed.
        let mut with_delete = manifest.clone();
        with_delete["deleted"] = serde_json::json!([{ "hash": "zz", "started_at": 6, "deleted_at": 9 }]);
        let idx = super::index_of(&with_delete, &dev);
        assert_eq!(idx.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), vec!["conv-aaaa"]);
    }

    fn ai(id: &str, founding: &str, name: &str, updated: i64) -> serde_json::Value {
        serde_json::json!({ "id": id, "agentPubKey": id, "foundingKey": founding, "name": name, "model": "LFM.gguf", "seedSlot": 1, "updatedAt": updated, "status": "active" })
    }

    #[test]
    fn a_locked_vault_that_still_syncs_lists_the_devices() {
        assert_eq!(super::vault_state_of(true, None), ("unlocked", true));
        assert_eq!(super::vault_state_of(false, Some(true)), ("syncing", true));
        assert_eq!(super::vault_state_of(false, Some(false)), ("stopped", false));
        assert_eq!(super::vault_state_of(false, None), ("locked", false), "a Vault before 1.8.0 does not say");
    }

    #[test]
    fn starters_seeded_before_the_slot_stamp_still_fold_into_one() {
        // Both lists as an older install stored them: no seedSlot, the
        // sibling still on a retired duplicate id for Teresa.
        let starter = |id: &str, base: &str, name: &str| serde_json::json!({ "id": id, "agentPubKey": id, "baseArchetypeId": base, "name": name, "model": "auto:offline", "status": "active" });
        let local = vec![starter("b-veebo", "veebo", "Veebo"), starter("b-teresa", "teresa", "Teresa"), starter("b-reeves", "reeves", "Reeves")];
        let sibling = vec![starter("a-veebo", "veebo", "Veebo"), starter("a-teresa", "mhJ4WU8bn34In1lJUuHH", "Teresa"), starter("a-reeves", "reeves", "Reeves")];
        let (merged, _updated, added, _touched) = merge_sibling_configs(local, &sibling, &Used::default());
        assert_eq!(added, 0, "no twin is added");
        assert_eq!(merged.len(), 3, "three starters, once each");
        assert_eq!(merged[1]["id"], "b-teresa", "this device's agent stays");
        assert_eq!(merged[1]["foundingKey"], "a-teresa", "and takes the identity's founding key");
        // A second round finds them by founding key and adds nothing.
        let (again, _, added, _) = merge_sibling_configs(merged, &sibling, &Used::default());
        assert_eq!((again.len(), added), (3, 0));
    }

    fn twin(id: &str, founding: &str, base: &str, name: &str) -> serde_json::Value {
        serde_json::json!({ "id": id, "agentPubKey": id, "foundingKey": founding, "baseArchetypeId": base, "name": name, "systemPrompt": "p", "status": "active", "model": format!("{id}.gguf") })
    }

    #[test]
    fn two_ais_that_look_alike_are_two_until_the_person_says_they_are_one() {
        use super::{answer_pair, fold_twins, folded_into, lookalikes};
        // This device's own Veebo and Teresa, and another device's, each
        // provisioned here under an agent of its own.
        let mut list = vec![
            twin("b-veebo", "b-veebo", "veebo", "Veebo"),
            twin("b-teresa", "b-teresa", "teresa", "Teresa"),
            twin("k1", "a-veebo", "veebo", "Veebo"),
            twin("k2", "a-teresa", "mhJ4WU8bn34In1lJUuHH", "Teresa"),
        ];
        assert_eq!(fold_twins(&mut list), 0, "nothing is joined on a guess");
        let pairs = lookalikes(&list);
        assert_eq!(pairs.len(), 2, "the person is asked about each pair");
        assert!(pairs.iter().all(|p| p.kind == "starter"));
        assert_eq!((pairs[0].a.as_str(), pairs[0].b.as_str(), pairs[0].name.as_str()), ("b-veebo", "a-veebo", "Veebo"));

        // "Merge them" for Veebo: one AI, the smaller founding key leads.
        answer_pair(&mut list, "b-veebo", "a-veebo", true, None, 500).unwrap();
        assert_eq!(fold_twins(&mut list), 1);
        assert_eq!(list[0]["foldedInto"], "a-veebo");
        assert!(list[2].get("foldedInto").is_none());
        assert_eq!(folded_into(&list, "a-veebo").len(), 1);
        assert_eq!(lookalikes(&list).len(), 1, "only Teresa is still asked about");
        assert_eq!(fold_twins(&mut list), 0, "a second round changes nothing");
        // Renaming the one AI does not pull it apart again.
        list[2]["name"] = serde_json::json!("Vee");
        assert_eq!(fold_twins(&mut list), 0);
        assert_eq!(list[0]["foldedInto"], "a-veebo");

        // "Keep both" for Teresa: two AIs, and the question is not asked again.
        answer_pair(&mut list, "b-teresa", "a-teresa", false, None, 600).unwrap();
        assert_eq!(fold_twins(&mut list), 0);
        assert!(lookalikes(&list).is_empty());

        // "Separate them again" for Veebo: the other comes back as it was.
        answer_pair(&mut list, "a-veebo", "b-veebo", false, None, 700).unwrap();
        fold_twins(&mut list);
        assert!(list[0].get("foldedInto").is_none() && list[0].get("mergedWith").is_none());
        assert!(lookalikes(&list).is_empty(), "and they are not asked about again");

        // The other device, holding the same pair under its own agents with
        // the same answer, makes the same choice of leader.
        let mut other = vec![twin("a-veebo", "a-veebo", "veebo", "Veebo"), twin("k3", "b-veebo", "veebo", "Veebo")];
        answer_pair(&mut other, "a-veebo", "b-veebo", true, None, 500).unwrap();
        fold_twins(&mut other);
        assert_eq!(other[1]["foldedInto"], "a-veebo");
        // The starter's place in the list goes to the AI the person sees.
        let mut stamped = vec![{ let mut t = twin("b-veebo", "b-veebo", "veebo", "Veebo"); t["seedSlot"] = serde_json::json!(1); t }, twin("k1", "a-veebo", "veebo", "Veebo")];
        answer_pair(&mut stamped, "a-veebo", "b-veebo", true, None, 500).unwrap();
        fold_twins(&mut stamped);
        assert_eq!(stamped[1]["seedSlot"], 1);
    }

    #[test]
    fn starters_an_earlier_version_already_showed_as_one_stay_one() {
        use super::{fold_twins, lookalikes};
        // As the 11-13 fold left a household's doubled starters: the mark,
        // and no answer (nobody was asked then).
        let mut list = vec![{ let mut t = twin("b-veebo", "b-veebo", "veebo", "Veebo"); t["foldedInto"] = serde_json::json!("a-veebo"); t }, twin("k1", "a-veebo", "veebo", "Veebo")];
        assert_eq!(fold_twins(&mut list), 1, "the fold is written down as the answer, once");
        assert_eq!(list[0]["foldedInto"], "a-veebo");
        assert_eq!(list[0]["mergedWith"], "a-veebo");
        assert_eq!(list[0]["pairAnswerAt"], 1, "older than any answer a person gives");
        assert!(lookalikes(&list).is_empty(), "nobody is asked about something already settled");
        assert_eq!(fold_twins(&mut list), 0);
        // An archived one is left alone, and so is its pair.
        let mut archived = vec![{ let mut t = twin("b", "b", "veebo", "Veebo"); t["foldedInto"] = serde_json::json!("a"); t["status"] = serde_json::json!("archived"); t }, twin("a", "a", "veebo", "Veebo")];
        fold_twins(&mut archived);
        assert!(lookalikes(&archived).is_empty());
    }

    #[test]
    fn what_looks_alike_and_how_the_person_is_asked() {
        use super::lookalikes;
        let own = |id: &str, name: &str, base: &str| serde_json::json!({ "id": id, "agentPubKey": id, "foundingKey": id, "baseArchetypeId": base, "name": name, "systemPrompt": name, "updatedAt": 3, "status": "active" });
        // Two AIs the person made under one name: the quiet line, not the card.
        let pairs = lookalikes(&[own("l1", "Luna", "custom-1"), own("l2", " luna ", "custom-2"), own("s", "Sterling", "custom-1")]);
        assert_eq!(pairs.len(), 1);
        assert_eq!((pairs[0].kind, pairs[0].name.as_str()), ("own", "Luna"));
        // The Work set on two computers: one personality for all three, so
        // the slot tells which is which, and each pair is a starter pair.
        let work = |id: &str, slot: u64, name: &str| { let mut a = own(id, name, "reeves"); a["seedSlot"] = serde_json::json!(slot); a };
        let pairs = lookalikes(&[work("a1", 1, "Assistant"), work("a2", 2, "Coder"), work("b1", 1, "Assistant"), work("b2", 2, "Coder")]);
        assert_eq!(pairs.iter().map(|p| (p.name.as_str(), p.kind)).collect::<Vec<_>>(), vec![("Assistant", "starter"), ("Coder", "starter")]);
        // Renamed on one computer: plainly two AIs, nobody is asked.
        assert!(lookalikes(&[twin("a", "a", "veebo", "Veebo"), twin("b", "b", "veebo", "Max")]).is_empty());
    }

    #[test]
    fn the_newest_settings_of_a_group_go_to_the_leader() {
        use super::{answer_pair, fold_twins};
        let starter = |id: &str, updated: i64, length: &str| serde_json::json!({ "id": id, "agentPubKey": id, "foundingKey": id, "baseArchetypeId": "veebo", "name": "Veebo", "systemPrompt": "p", "updatedAt": updated, "lengthDisposition": length, "status": "active", "model": format!("{id}.gguf") });
        let mut list = vec![starter("a", 10, "conversational"), starter("b", 20, "brief")];
        answer_pair(&mut list, "a", "b", true, None, 5).unwrap();
        fold_twins(&mut list);
        assert_eq!(list[1]["foldedInto"], "a");
        assert_eq!(list[0]["lengthDisposition"], "brief", "the other's newer setting");
        assert_eq!(list[0]["updatedAt"], 20);
        assert_eq!(list[0]["model"], "a.gguf", "the model file is per device and per entry");
        assert_eq!(list[0]["foundingKey"], "a");
    }

    #[test]
    fn on_a_merge_nothing_the_person_added_disappears() {
        use super::combined_settings;
        let a = serde_json::json!({ "description": "the long-used one", "lengthDisposition": "brief", "skills": ["notes", "search"], "skillsOff": ["search"], "mcp": ["files"], "systemPrompt": "A" });
        let b = serde_json::json!({ "description": "the new one", "defaultMode": "report", "skills": ["search", "calendar"], "mcp": ["git"], "mcpOff": ["git"], "systemPrompt": "B" });
        // `a` has more conversations: its single values stay; what it lacks
        // comes from the other; the lists are combined.
        let m = combined_settings(&a, 240, &b, 12);
        assert_eq!(m["description"], "the long-used one");
        assert_eq!(m["systemPrompt"], "A");
        assert_eq!(m["lengthDisposition"], "brief");
        assert_eq!(m["defaultMode"], "report", "a value only the other had is kept");
        assert_eq!(m["skills"], serde_json::json!(["notes", "search", "calendar"]));
        assert_eq!(m["mcp"], serde_json::json!(["files", "git"]));
        // "search" was off on one and on on the other: on. "git" was off on
        // the only side that carried it: still off.
        assert_eq!(m["skillsOff"], serde_json::json!([]));
        assert_eq!(m["mcpOff"], serde_json::json!(["git"]));
        // The other way round, the other's single values lead.
        let m = combined_settings(&a, 3, &b, 12);
        assert_eq!((m["description"].as_str(), m["systemPrompt"].as_str()), (Some("the new one"), Some("B")));
        assert_eq!(m["lengthDisposition"], "brief");
    }

    #[test]
    fn the_answer_travels_to_the_other_devices_and_the_newer_one_wins() {
        // Device A said "Merge them" at 500. Device B holds the same two AIs
        // with no answer, then with an older "Keep both".
        let a_side = |answer: i64| { let mut t = ai("a-agent", "F1", "Teresa", 10); t["mergedWith"] = serde_json::json!("F2"); t["pairAnswerAt"] = serde_json::json!(answer); t };
        let local = vec![ai("b-agent", "F1", "Teresa", 10)];
        let (merged, updated, _, _) = merge_sibling_configs(local, &[a_side(500)], &Used::default());
        assert_eq!(updated, 1);
        assert_eq!((merged[0]["mergedWith"].as_str(), merged[0]["pairAnswerAt"].as_i64()), (Some("F2"), Some(500)));
        assert_eq!(merged[0]["agentPubKey"], "b-agent");
        let mut kept = ai("b-agent", "F1", "Teresa", 10);
        kept["apartFrom"] = serde_json::json!(["F2"]);
        kept["pairAnswerAt"] = serde_json::json!(900);
        let (merged, updated, _, _) = merge_sibling_configs(vec![kept], &[a_side(500)], &Used::default());
        assert_eq!(updated, 0, "this device's newer answer stands");
        assert!(merged[0].get("mergedWith").is_none());
        assert_eq!(merged[0]["apartFrom"], serde_json::json!(["F2"]));
    }

    #[test]
    fn a_slot_is_read_from_the_stamp_first_then_the_personality_once() {
        let list = vec![
            serde_json::json!({ "id": "x", "seedSlot": 2, "baseArchetypeId": "veebo" }),
            serde_json::json!({ "id": "y", "baseArchetypeId": "teresa" }),
            serde_json::json!({ "id": "z", "baseArchetypeId": "veebo" }),
            serde_json::json!({ "id": "w", "baseArchetypeId": "veebo" }),
            serde_json::json!({ "id": "own", "baseArchetypeId": "custom-1" }),
        ];
        assert_eq!(super::starter_slots(&list), vec![Some(2), None, Some(1), None, None], "slot 2 is taken by the stamp; one Veebo takes slot 1");
    }

    #[test]
    fn the_newest_edit_wins_by_founding_key_and_never_the_model_or_the_keys() {
        let local = vec![ai("dev-b", "found-1", "Teresa", 10), ai("dev-b2", "found-2", "Max", 50)];
        let sibling = vec![
            { let mut s = ai("dev-a", "found-1", "Tessa", 20); s["model"] = serde_json::json!("other.gguf"); s },
            ai("dev-a2", "found-2", "Maximilian", 40),
        ];
        let (merged, updated, added, touched) = merge_sibling_configs(local, &sibling, &Used::default());
        assert_eq!((updated, added), (1, 0));
        let t = &merged[0];
        assert_eq!(t["name"], "Tessa", "the sibling's newer edit wins");
        assert_eq!(t["id"], "dev-b", "this device's agent stays");
        assert_eq!(t["agentPubKey"], "dev-b");
        assert_eq!(t["model"], "LFM.gguf", "the model file is per device");
        assert_eq!(t["seedSlot"], 1);
        assert_eq!(merged[1]["name"], "Max", "an older sibling edit loses");
        assert_eq!(touched, vec![("dev-a".to_string(), "dev-b".to_string())]);
    }

    #[test]
    fn an_ai_made_elsewhere_arrives_without_an_agent_and_a_seeded_starter_takes_an_edit() {
        let mut seeded = ai("dev-b", "found-1", "Veebo", 0);
        seeded.as_object_mut().unwrap().remove("updatedAt");
        let local = vec![seeded];
        let sibling = vec![ai("dev-a", "found-1", "Vee", 5), ai("dev-a3", "found-3", "Luna", 7)];
        let (merged, updated, added, _) = merge_sibling_configs(local, &sibling, &Used::default());
        assert_eq!((updated, added), (1, 1));
        assert_eq!(merged[0]["name"], "Vee", "a never-edited starter takes any edit");
        let luna = &merged[1];
        assert_eq!(luna["id"], "found-3", "the founding key stands in as the id until provisioned");
        assert!(luna["agentPubKey"].is_null(), "no agent yet on this device");
        assert_eq!(luna["model"], "auto:offline");
        assert_eq!(luna["restoredFromId"], "dev-a3");
        // Again: nothing changes.
        let (again, u2, a2, _) = merge_sibling_configs(merged.clone(), &sibling, &Used::default());
        assert_eq!((u2, a2), (0, 0));
        assert_eq!(again.len(), 2);
    }

    #[test]
    fn a_siblings_ai_ids_map_to_this_devices_by_founding_key() {
        let sibling = vec![ai("mac-1", "F1", "Teresa", 1), ai("mac-2", "F2", "Rook", 1), ai("mac-3", "F3", "New", 1)];
        let local = vec![ai("lin-1", "F1", "Teresa", 1), ai("lin-2", "F2", "Rook", 1)];
        let map = super::sibling_ai_map(&sibling, &local);
        assert_eq!(map.get("mac-1").map(String::as_str), Some("lin-1"));
        assert_eq!(map.get("mac-2").map(String::as_str), Some("lin-2"));
        assert!(map.get("mac-3").is_none(), "an AI not here yet has no local id");
    }

    #[test]
    fn an_ai_with_no_picture_takes_the_one_its_other_devices_have() {
        let pics: std::collections::HashMap<String, String> =
            [("found-1".to_string(), "PIC1".to_string()), ("found-2".to_string(), "PIC2".to_string())].into_iter().collect();
        let local = vec![
            ai("here-1", "found-1", "Has none", 0),   // no file: takes PIC1
            ai("here-2", "found-2", "Has its own", 0), // a file already: left alone
            ai("here-3", "found-3", "Nobody has one", 0),
        ];
        let missing = missing_pictures(&local, &pics, |id| id == "here-2");
        assert_eq!(missing, vec![("here-1".to_string(), "PIC1".to_string())]);
    }

    /// A character's default face does not count as the AI's own picture:
    /// the picture its other devices have replaces it, and once replaced (or
    /// chosen by the person) it is the AI's own.
    #[test]
    fn a_default_face_gives_way_to_the_ais_own_picture() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert!(!has_own_picture(d, "teresa"), "no file at all");
        std::fs::write(d.join("teresa.jpg"), b"default face").unwrap();
        mark_picture(d, "teresa", true);
        assert!(!has_own_picture(d, "teresa"), "the default face is not her own");
        let pics: std::collections::HashMap<String, String> = [("found-t".to_string(), "HERS".to_string())].into_iter().collect();
        let missing = missing_pictures(&[ai("teresa", "found-t", "Teresa", 0)], &pics, |id| has_own_picture(d, id));
        assert_eq!(missing, vec![("teresa".to_string(), "HERS".to_string())]);
        std::fs::write(d.join("teresa.jpg"), b"her own").unwrap();
        mark_picture(d, "teresa", false);
        assert!(has_own_picture(d, "teresa"));
        assert!(missing_pictures(&[ai("teresa", "found-t", "Teresa", 0)], &pics, |id| has_own_picture(d, id)).is_empty());
    }

    fn starter(agent: &str, slot: u64, name: &str, base: &str, updated: Option<i64>) -> serde_json::Value {
        let mut v = serde_json::json!({ "id": agent, "agentPubKey": agent, "foundingKey": agent, "name": name, "baseArchetypeId": base, "model": "auto:offline", "seedSlot": slot, "status": "active" });
        if let Some(u) = updated {
            v["updatedAt"] = serde_json::json!(u);
        }
        v
    }

    fn used(local: &[&str], sibling: &[&str]) -> Used {
        Used { local_agents: local.iter().map(|s| s.to_string()).collect(), sibling_founding: sibling.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn an_unused_starter_gives_way_to_the_identitys_ai_in_its_slot_whatever_the_wizard_did_to_it() {
        // B is a second computer: nothing talked to yet, but its wizard
        // renamed slot 1 a minute ago (the Work set). A's slot 1 has been
        // talked to, and was renamed there long ago. B takes A's AI as it
        // is; B's own key is the larger one, so the key order agrees, and
        // the answer is the same when it does not (below).
        let b = vec![starter("b-1", 1, "Assistant", "reeves", Some(900)), starter("b-2", 2, "Teresa", "teresa", None)];
        let a = vec![starter("a-1", 1, "Maya", "veebo", Some(100)), starter("a-2", 2, "Teresa Two", "teresa", Some(30))];
        let (merged, updated, added, touched) = merge_sibling_configs(b, &a, &used(&[], &["a-1", "a-2"]));
        assert_eq!((updated, added, merged.len()), (2, 0, 2), "both slots give way, nothing is added");
        assert_eq!(merged[0]["name"], "Maya", "the identity's name, not the wizard's newer one");
        assert_eq!(merged[0]["baseArchetypeId"], "veebo");
        assert_eq!(merged[0]["foundingKey"], "a-1", "the identity's founding key");
        assert_eq!(merged[0]["agentPubKey"], "b-1", "this device's agent stays");
        assert_eq!(merged[1]["name"], "Teresa Two");
        assert_eq!(touched.len(), 2, "and the identity's pictures follow");

        // The same with the keys the other way round: a used AI is given way
        // to whichever key is smaller.
        let z = vec![starter("z-1", 1, "Maya", "veebo", Some(100))];
        let (merged, _, added, _) = merge_sibling_configs(vec![starter("b-1", 1, "Assistant", "reeves", Some(900))], &z, &used(&[], &["z-1"]));
        assert_eq!((added, merged[0]["foundingKey"].as_str(), merged[0]["name"].as_str()), (0, Some("z-1"), Some("Maya")));
    }

    #[test]
    fn the_first_computer_never_takes_a_second_computers_fresh_starters() {
        // A has been used. It reads B's list before B has read A's: B's
        // starters still carry B's own keys and the wizard's Work names.
        let a = vec![starter("a-1", 1, "Maya", "veebo", Some(100)), starter("a-2", 2, "Teresa", "teresa", None)];
        let b_fresh = vec![starter("0b-1", 1, "Assistant", "reeves", Some(900)), starter("0b-2", 2, "Coder", "reeves", Some(900))];
        let u = used(&["a-1", "a-2"], &[]);
        let (merged, updated, added, _) = merge_sibling_configs(a.clone(), &b_fresh, &u);
        assert_eq!((updated, added), (0, 0), "nothing taken, and B's starters are not stood beside A's: they are about to give way on B");
        assert_eq!(merged, a, "A's AIs are as they were, though B's keys are the smaller ones and B's edits the newer");

        // Then B's list after it gave way: A's keys and A's settings.
        let mut b_folded = a.clone();
        for (e, agent) in b_folded.iter_mut().zip(["0b-1", "0b-2"]) {
            e["id"] = serde_json::json!(agent);
            e["agentPubKey"] = serde_json::json!(agent);
        }
        let (merged, updated, added, _) = merge_sibling_configs(a.clone(), &b_folded, &u);
        assert_eq!((updated, added), (0, 0));
        assert_eq!(merged, a);
    }

    #[test]
    fn a_starter_that_has_been_talked_to_stays_its_own_ai() {
        // B was used before it met the identity's AIs: its slot 1 has a
        // history. It keeps its key, name and settings; A's slot-1 AI
        // arrives beside it. Neither is changed.
        let b = vec![starter("b-1", 1, "Veebo", "veebo", None)];
        let a = vec![starter("a-1", 1, "Veebo", "veebo", None)];
        let (merged, updated, added, _) = merge_sibling_configs(b.clone(), &a, &used(&["b-1"], &["a-1"]));
        assert_eq!((updated, added, merged.len()), (0, 1, 2));
        assert_eq!(merged[0], b[0], "this device's AI is untouched");
        assert_eq!(merged[1]["foundingKey"], "a-1");
        assert!(merged[1]["agentPubKey"].is_null(), "the identity's AI arrives as its own");
    }

    #[test]
    fn of_two_unused_starters_exactly_one_gives_way_on_both_devices_alike() {
        // Two computers set up side by side, nothing talked to on either.
        let a = starter("a-1", 1, "Veebo", "veebo", None);
        let b = starter("b-1", 1, "Assistant", "reeves", Some(900));
        let nobody = Used::default();
        // On B: A's key is the smaller, B gives way and takes A's settings.
        let (on_b, updated, added, _) = merge_sibling_configs(vec![b.clone()], &[a.clone()], &nobody);
        assert_eq!((updated, added), (1, 0));
        assert_eq!((on_b[0]["foundingKey"].as_str(), on_b[0]["name"].as_str()), (Some("a-1"), Some("Veebo")));
        // On A: it leads, and does not stand B's starter beside its own.
        let (on_a, updated, added, _) = merge_sibling_configs(vec![a.clone()], &[b.clone()], &nobody);
        assert_eq!((updated, added), (0, 0));
        assert_eq!(on_a, vec![a.clone()]);
        assert!(starter_gives_way(&b, &a, &nobody) && !starter_gives_way(&a, &b, &nobody));
        assert!(sibling_starter_gives_way(&a, &b, &nobody) && !sibling_starter_gives_way(&b, &a, &nobody));

        // The earlier install leads whatever the keys are: the first
        // computer's starter (seeded long ago, or before the stamp existed)
        // against a second computer's with the smaller key and a wizard's
        // Work name. The first computer keeps its AI as it is.
        let first = starter("z-1", 1, "Veebo", "veebo", None);
        let mut first_stamped = first.clone();
        first_stamped["seededAt"] = serde_json::json!(1_000);
        let mut second = starter("0b-1", 1, "Assistant", "reeves", Some(900_000));
        second["seededAt"] = serde_json::json!(800_000);
        for first in [first, first_stamped] {
            assert!(starter_gives_way(&second, &first, &nobody) && !starter_gives_way(&first, &second, &nobody));
            let (on_first, updated, added, _) = merge_sibling_configs(vec![first.clone()], &[second.clone()], &nobody);
            assert_eq!((updated, added), (0, 0));
            assert_eq!(on_first, vec![first.clone()], "the first computer's unused AI is not renamed by the second's wizard");
            let (on_second, _, added, _) = merge_sibling_configs(vec![second.clone()], &[first.clone()], &nobody);
            assert_eq!((added, on_second[0]["foundingKey"].as_str(), on_second[0]["name"].as_str()), (0, Some("z-1"), Some("Veebo")));
        }
    }
}
