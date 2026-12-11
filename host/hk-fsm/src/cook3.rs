//! The HKFSM03 cooker: original PlayMaker trees to checked banks (docs/FSM-V2-DESIGN.md).
//!
//! `v3.rs` lowers one FSM and serializes a tree. This file adds what a shipped bank needs on top:
//! every action type must have a measured operand count, the actions with a contract the handlers
//! rely on are checked against it, the delayed-event queue is sized from the bank, and the result is
//! parsed back with the guest's own `Bank::parse`.
use crate::v3::*;
use hk_format::fsm3::{ops, Bank};
use hk_unity::Value;

/// A cooked tree: the bank and the names its ids stand for.
pub struct Cooked {
    pub bank: Vec<u8>,
    pub events: Vec<String>,
    pub strings: Vec<String>,
    pub irs: Vec<FsmIr>,
    /// FSM names in bank order.
    pub names: Vec<String>,
    /// The entity handle of each scene object (by path id) the tree names.
    pub entities: std::collections::HashMap<i64, u8>,
    /// The actor's descendants the tree names, as `(entity handle, offset from the actor)` in handle order: the light tier's
    /// `Env::points`. Empty when the cook was given no hierarchy.
    pub points: Vec<(u8, [i32; 2])>,
    /// Which of `points` are active as authored, a bit per point.
    pub points_on: u32,
}

/// The scene around an actor, for the actions that name its children: each object's direct children by name, and each
/// descendant's offset from the actor (Q16.16, in world units through the actor's and its ancestors' scales; the actor's
/// mirror is left out, as the light tier's `Env::points` are in its unturned, unmirrored frame).
#[derive(Clone, Debug, Default)]
pub struct Hierarchy {
    pub kids: std::collections::HashMap<i64, Vec<(String, i64)>>,
    pub offsets: std::collections::HashMap<i64, [i32; 2]>,
    /// The descendants that are active as authored (`m_IsActive`).
    pub active: std::collections::HashSet<i64>,
}

impl Hierarchy {
    /// The object `path` ('/'-separated child names, as `Transform.Find`) names under `from`.
    pub fn find(&self, from: i64, path: &str) -> Option<i64> {
        path.split('/').try_fold(from, |at, name| self.kids.get(&at)?.iter().find(|k| k.0 == name).map(|k| k.1))
    }
}

impl Cooked {
    /// The id of a tree event by name.
    pub fn event(&self, name: &str) -> Option<u8> {
        self.events.iter().position(|e| e == name).map(|i| i as u8)
    }
    pub fn string_id(&self, text: &str) -> Option<u32> {
        self.strings.iter().position(|s| s == text).map(|i| i as u32)
    }
    /// State id by name in FSM `f`.
    pub fn state(&self, f: usize, name: &str) -> Option<u8> {
        self.irs[f].state_names.iter().position(|s| s == name).map(|i| i as u8)
    }
    /// The first slot of a declared variable in FSM `f`.
    pub fn var(&self, f: usize, name: &str) -> Option<u16> {
        self.irs[f].vars.iter().find(|v| v.0 == name).map(|v| v.2)
    }
}

/// Action types that queue an event for later or for another FSM; each site may have one pending.
/// The iTween ease types the light tier's `ease` knows: 14 easeInOutSine, 19 easeOutCirc, 20 easeInOutCirc, 21 linear.
const LIGHT_EASES: [u32; 4] = [14, 19, 20, 21];
const SENDERS: &[&str] = &["SendEventByName", "SendEvent", "SendRandomEvent", "SendTrigger2DEventByName"];

/// Lower and serialize the FSMs of one actor tree. `owners` gives each FSM's GameObject path id (the
/// first entity is the actor itself).
pub fn cook_tree(fsms: &[(i64, &Value)]) -> Result<Cooked> {
    cook_tree_with(fsms, None)
}

/// `cook_tree` with the PlayerData field list (name -> slot is the position) that the player-data actions
/// resolve their field names against.
pub fn cook_tree_with(fsms: &[(i64, &Value)], fields: Option<&[String]>) -> Result<Cooked> {
    cook_tree_zeroed(fsms, fields, &[])
}

/// `cook_tree_with` with the initial values of the named float or int variables of every FSM left at zero: a family whose
/// placements differ only there cooks to one bank, and the actor's adapter writes each placement's value (enemy_family.rs).
pub fn cook_tree_zeroed(fsms: &[(i64, &Value)], fields: Option<&[String]>, zeroed: &[String]) -> Result<Cooked> {
    cook_tree_in(fsms, fields, zeroed, None)
}

/// `cook_tree_zeroed` with the actor's hierarchy: FindChild resolves its child's name to the child's entity handle, and the
/// tree's named descendants come back as `Cooked::points`. Without one, a FindChild is refused.
///
/// Every FSM runs as its own GameObject: the bank records each one's owner, which an owner-default operand names (a child's
/// FSM acts on the child, not the actor).
pub fn cook_tree_in(fsms: &[(i64, &Value)], fields: Option<&[String]>, zeroed: &[String], hier: Option<&Hierarchy>) -> Result<Cooked> {
    let mut ctx = TreeCtx::new();
    let mut stats = Stats::default();
    for (go, _) in fsms {
        ctx.entity(*go);
    }
    let mut irs = vec![];
    let mut names = vec![];
    for (go, fsm) in fsms {
        ctx.owner = ctx.entity(*go);
        let mut ir = Enc::new(&mut ctx, &mut stats, fsm)?.encode()?;
        ir.owner = ctx.owner;
        names.push(ir.name.clone());
        irs.push(ir);
    }
    ctx.owner = 0;
    resolve_find_child(&mut irs, &mut ctx, fsms, hier)?;
    for name in zeroed {
        for ir in &mut irs {
            let Some(&(_, tag, slot)) = ir.vars.iter().find(|v| v.0 == *name) else { continue };
            if tag != T_CELL {
                return Err(format!("variable {name} is not a float or an int, so its initial value cannot be a placement's").into());
            }
            ir.init.retain(|(s, _)| *s != slot);
        }
    }
    if !stats.unsupported.is_empty() {
        return Err(format!("unsupported parameter forms: {:?}", stats.unsupported).into());
    }
    // The handles from ENT_CAGE_CHILD up are the cage's children and the fixed objects, never a tree's own.
    if ctx.entities.len() >= hk_format::fsm3::ENT_CAGE_CHILD as usize {
        return Err("a tree naming more objects than the light tier has handles for".into());
    }
    if stats.string_const_vars > 0 && stats.string_writers > 0 {
        return Err("a string variable is written, so it cannot be folded to its initial text".into());
    }
    if stats.class_mismatch != 0 || stats.float_overflow != 0 {
        return Err(format!("{} variable class mismatches, {} Q16.16 overflows {:?}", stats.class_mismatch, stats.float_overflow, stats.overflowed).into());
    }
    for ir in &irs {
        for st in &ir.states {
            for a in &st.actions {
                if !ops::known(a.family, a.op) {
                    return Err(format!("FSM {}: an action type without a measured operand count (family {}, op {})", ir.name, a.family, a.op).into());
                }
            }
        }
    }
    // FindGameObject by the tag "Player" is the hero (HeroController's GameObject carries the tag): the tag operand becomes
    // INLINE 1, which the handlers read as the hero; the main camera query keeps its string.
    let player = ctx.strings.get("Player").copied();
    // FindGameObject by the tag "Extra Tag" is the scene's Hatcher cage (the one object that carries it in every scene that has
    // one): INLINE 2, which the handlers read as `ENT_CAGE`.
    let extra = ctx.strings.get("Extra Tag").copied();
    let empty = ctx.strings.get("").copied();
    let nail = ctx.strings.get("Nail Attack").copied();
    let layer_event = op_of("Trigger2dEventLayer");
    let collision = op_of("Collision2dEvent");
    let by_name = op_of("SendTrigger2DEventByName");
    let texts: std::collections::HashMap<u32, String> = ctx.strings.iter().map(|(s, i)| (*i, s.clone())).collect();
    let find = op_of("FindGameObject");
    let call = op_of("CallMethodProper");
    for ir in &mut irs {
        let pool = ir.pool.clone();
        for st in &mut ir.states {
            for a in &mut st.actions {
                // CallMethodProper [gameObject?, behaviour, methodName, parameters[], storeResult]: the methods the light tier
                // knows, cooked to a code in the method operand (hk_sim::fsm3::CALL_*); any other is refused.
                if Some((a.family, a.op)) == call {
                    let b = (a.flags & F_OWNER == 0) as usize;
                    let name = |w: u16| if w >> 13 == T_CONST { pool.get((w & 0x1fff) as usize).and_then(|id| texts.get(id)).cloned() } else { None };
                    let (class, method) = (name(a.operands[b]), name(a.operands[b + 1]));
                    let code = match (class.as_deref(), method.as_deref()) {
                        (Some("HealthManager"), Some("GetAttackDirection")) => 1,
                        (Some("HeroController"), Some("RelinquishControl")) => 2,
                        (Some("HeroController"), Some("RegainControl")) => 3,
                        (Some("HeroController"), Some("StartAnimationControl")) => 4,
                        (Some("DialogueBox"), Some("StartConversation")) => 5,
                        _ => return Err(format!("CallMethodProper {class:?}.{method:?}: a method the light tier does not know").into()),
                    };
                    a.operands[b + 1] = opd(T_INLINE, code)?;
                }
                let tag = a.operands.get(1).copied().unwrap_or(0);
                let is_player = tag >> 13 == T_CONST && player.is_some_and(|id| pool.get((tag & 0x1fff) as usize) == Some(&id));
                if Some((a.family, a.op)) == find && is_player {
                    a.operands[1] = opd(T_INLINE, 1)?;
                }
                let is_extra = tag >> 13 == T_CONST && extra.is_some_and(|id| pool.get((tag & 0x1fff) as usize) == Some(&id));
                if Some((a.family, a.op)) == find && is_extra {
                    a.operands[1] = opd(T_INLINE, 2)?;
                }
                // Collision2dEvent's collideTag "" matches any collider (String.IsNullOrEmpty), as None does.
                let is_empty = tag >> 13 == T_CONST && empty.is_some_and(|id| pool.get((tag & 0x1fff) as usize) == Some(&id));
                if Some((a.family, a.op)) == collision && is_empty {
                    a.operands[1] = opd(T_NONE, 0)?;
                }
                // Trigger2dEventLayer's collideTag as the light tier reads it: None or "" any collider, "Player" the hero's
                // body (INLINE 1), "Nail Attack" the nail's slash (INLINE 2), any other tag nothing this tier has (INLINE 3).
                if Some((a.family, a.op)) == layer_event && tag >> 13 == T_CONST {
                    let id = pool.get((tag & 0x1fff) as usize).copied();
                    a.operands[1] = if id.is_some() && id == empty {
                        opd(T_NONE, 0)?
                    } else if id.is_some() && id == player {
                        opd(T_INLINE, 1)?
                    } else if id.is_some() && id == nail {
                        opd(T_INLINE, 2)?
                    } else {
                        opd(T_INLINE, 3)?
                    };
                }
                // SendTrigger2DEventByName [eventTarget x3, trigger, collideTag, collideLayer, sendEvent, storeCollider]: the
                // collideTag by the same code, and the event the name gives as an event operand ("" is none: an event nobody
                // handles).
                if Some((a.family, a.op)) == by_name && a.operands.len() == 8 {
                    let word = a.operands[4];
                    if word >> 13 == T_CONST {
                        let id = pool.get((word & 0x1fff) as usize).copied();
                        a.operands[4] = if id.is_some() && id == empty {
                            opd(T_NONE, 0)?
                        } else if id.is_some() && id == player {
                            opd(T_INLINE, 1)?
                        } else if id.is_some() && id == nail {
                            opd(T_INLINE, 2)?
                        } else {
                            opd(T_INLINE, 3)?
                        };
                    }
                    let word = a.operands[6];
                    if word >> 13 == T_CONST {
                        let text = pool.get((word & 0x1fff) as usize).and_then(|id| texts.get(id)).cloned().unwrap_or_default();
                        a.operands[6] = if text.is_empty() { opd(T_NONE, 0)? } else { opd(T_EVENT, ctx.event(&text) as u32)? };
                    }
                }
            }
        }
    }
    // SetFsm* / GetFsm* name another FSM of the tree and its variable: cook them to the FSM's index and the slot, as the
    // boss cooker does.
    crate::boss::resolve_fsm_vars(&mut irs, &ctx)?;
    check_contracts(&irs, &ctx)?;
    resolve_player_data(&mut irs, &ctx, fields)?;
    let senders = irs
        .iter()
        .flat_map(|ir| ir.states.iter().flat_map(|s| s.actions.iter()))
        .filter(|a| SENDERS.iter().any(|n| op_of(n) == Some((a.family, a.op))))
        .count();
    let queue_cap = u8::try_from(senders.min(16)).unwrap_or(16);
    let (bank, _, _) = serialize(&irs, ctx.events.len(), ctx.entities.len(), ctx.strings.len(), queue_cap)?;
    Bank::parse(&bank).map_err(|e| format!("cooked bank failed the guest's own check: {e:?}"))?;
    let mut strings = vec![String::new(); ctx.strings.len()];
    for (s, i) in &ctx.strings {
        strings[*i as usize] = s.clone();
    }
    let mut points: Vec<(u8, [i32; 2])> = match hier {
        Some(h) => ctx.entities.iter().filter_map(|(go, e)| h.offsets.get(go).map(|o| (*e, *o))).collect(),
        None => vec![],
    };
    points.sort();
    if points.len() > 32 {
        return Err("a tree naming more than 32 of the actor's children".into());
    }
    let by_entity: std::collections::HashMap<u8, i64> = ctx.entities.iter().map(|(g, e)| (*e, *g)).collect();
    let points_on = points
        .iter()
        .enumerate()
        .filter(|(_, (e, _))| hier.is_some_and(|h| h.active.contains(&by_entity[e])))
        .fold(0u32, |m, (i, _)| m | 1 << i);
    Ok(Cooked { bank, events: ctx.events.clone(), strings, irs, names, entities: ctx.entities.clone(), points, points_on })
}

/// FindChild [gameObject?, childName, store] as the light tier runs it: the child's name, a constant, becomes the child's entity
/// handle (INLINE), or None when the object has no such child (`Transform.Find` returns null). The object searched is the
/// FSM's owner (the owner default) or a literal scene object; the cook refuses a name or an object only the run would know.
fn resolve_find_child(irs: &mut [FsmIr], ctx: &mut TreeCtx, fsms: &[(i64, &Value)], hier: Option<&Hierarchy>) -> Result<()> {
    let Some(find) = op_of("FindChild") else { return Ok(()) };
    let by_entity: std::collections::HashMap<u8, i64> = ctx.entities.iter().map(|(g, e)| (*e, *g)).collect();
    let texts: std::collections::HashMap<u32, String> = ctx.strings.iter().map(|(s, i)| (*i, s.clone())).collect();
    for (f, ir) in irs.iter_mut().enumerate() {
        let pool = ir.pool.clone();
        let objs = ir.obj_init.clone();
        for st in &mut ir.states {
            for a in &mut st.actions {
                if (a.family, a.op) != find {
                    continue;
                }
                let h = hier.ok_or("FindChild with no hierarchy given to the cook")?;
                let b = (a.flags & F_OWNER == 0) as usize;
                let from = if b == 0 {
                    fsms[f].0
                } else {
                    let w = a.operands[0];
                    let slot = (w >> 13 == T_OBJ).then_some((w & 0x1fff) as usize).ok_or("FindChild on an object that is not a slot")?;
                    let e = *objs.get(slot).ok_or("FindChild object slot")?;
                    *by_entity.get(&e).ok_or("FindChild on an object the cook cannot place")?
                };
                let w = a.operands[b];
                let name = (w >> 13 == T_CONST).then(|| pool.get((w & 0x1fff) as usize).and_then(|id| texts.get(id))).flatten();
                let name = name.ok_or("FindChild of a name that is not a constant")?;
                a.operands[b] = match h.find(from, name) {
                    Some(kid) => opd(T_INLINE, u32::from(ctx.entity(kid)))?,
                    None => opd(T_NONE, 0)?,
                };
            }
        }
    }
    Ok(())
}

/// The names behind a cooked tree's ids, as lines the oracle replay reads (`tools/hkref` traces use names):
/// `fsm<TAB>index<TAB>name`, `state<TAB>fsm<TAB>index<TAB>name`, `var<TAB>fsm<TAB>name<TAB>tag<TAB>slot`,
/// `event<TAB>index<TAB>name`.
/// `write_names` for the boss cooker (bin fsm3-boss).
pub fn write_names_pub(root: &std::path::Path, label: &str, c: &Cooked) -> Result<()> {
    write_names(root, label, c)
}

fn write_names(root: &std::path::Path, label: &str, c: &Cooked) -> Result<()> {
    use std::fmt::Write;
    let mut out = String::new();
    for (f, ir) in c.irs.iter().enumerate() {
        writeln!(out, "fsm\t{f}\t{}", ir.name)?;
        for (i, n) in ir.state_names.iter().enumerate() {
            writeln!(out, "state\t{f}\t{i}\t{n}")?;
        }
        for (n, tag, slot) in &ir.vars {
            writeln!(out, "var\t{f}\t{n}\t{tag}\t{slot}")?;
        }
    }
    for (i, e) in c.events.iter().enumerate() {
        writeln!(out, "event\t{i}\t{e}")?;
    }
    for (i, t) in c.strings.iter().enumerate() {
        writeln!(out, "string\t{i}\t{}", t.replace('\t', " ").replace('\n', " "))?;
    }
    std::fs::write(root.join(format!("data/{label}_names.txt")), out)?;
    Ok(())
}

/// The action families a set of cooked trees uses, one line of space-separated family numbers to
/// `data/<label>_families.txt`. `host/code_modules.py` turns it into the family modules a room carries, so a
/// room loads only the action code its enemies' and scripts' banks can reach.
/// `write_families` for the enemy-family cooker (enemy_family.rs).
pub fn write_families_pub(root: &std::path::Path, label: &str, banks: &[&Cooked]) -> Result<()> {
    write_families(root, label, banks)
}

fn write_families(root: &std::path::Path, label: &str, banks: &[&Cooked]) -> Result<()> {
    let mut used = std::collections::BTreeSet::new();
    let mut ops = std::collections::BTreeSet::new();
    for c in banks {
        for ir in &c.irs {
            for st in &ir.states {
                for a in &st.actions {
                    used.insert(a.family);
                    ops.insert((a.family, a.op));
                }
            }
        }
    }
    let line: Vec<String> = used.iter().map(|f| f.to_string()).collect();
    std::fs::write(root.join(format!("data/{label}_families.txt")), line.join(" ") + "\n")?;
    // The same, action by action (`family:op`): which of a family's actions the trees reach.
    let line: Vec<String> = ops.iter().map(|(f, o)| format!("{f}:{o}")).collect();
    std::fs::write(root.join(format!("data/{label}_ops.txt")), line.join(" ") + "\n")?;
    Ok(())
}

/// Per-op contracts the handlers rely on and do not re-check at run time.
fn check_contracts(irs: &[FsmIr], ctx: &TreeCtx) -> Result<()> {
    let walk = op_of("WalkLeftRight");
    let wait = op_of("Wait");
    let text = |ir: &FsmIr, w: u16| -> Option<&str> {
        let (tag, p) = (w >> 13, (w & 0x1fff) as usize);
        if tag != T_CONST {
            return None;
        }
        let id = *ir.pool.get(p)? as usize;
        ctx.strings.iter().find(|(_, i)| **i as usize == id).map(|(s, _)| s.as_str())
    };
    for ir in irs {
        for st in &ir.states {
            for a in &st.actions {
                let key = Some((a.family, a.op));
                if key == walk {
                    // [speed, spriteFacesLeft, groundLayer, turnDelay, walkAnim, turnAnim, startLeft, startRight, keepDirection]
                    let faces_left = a.operands[1] == opd(T_INLINE, 1)?;
                    let strings_ok = text(ir, a.operands[2]) == Some("Terrain") && text(ir, a.operands[4]) == Some("walk") && text(ir, a.operands[5]) == Some("turn");
                    if !faces_left || !strings_ok {
                        return Err("WalkLeftRight art or layer binding differs from the Walker contract".into());
                    }
                    if a.operands[3] >> 13 != T_INLINE {
                        return Err("WalkLeftRight turnDelay must be a literal".into());
                    }
                }
                if key == op_of("Trigger2dEventLayer") && a.operands[2] != opd(T_NONE, 0)? && a.operands[2] != opd(T_INLINE, 8)? {
                    // [trigger, collideTag, collideLayer, sendEvent, storeCollider]: the tier knows its colliders by tag, and
                    // by layer only Terrain (8, the layer the Walker's Sweep masks with 256).
                    return Err("Trigger2dEventLayer with a collideLayer other than Terrain".into());
                }
                if key == op_of("Rotate") && a.flags & (F_FIXED | F_LATE) != 0 {
                    // The light tier rotates in the update pass; a fixed or late Rotate would lose whether it is everyFrame.
                    return Err("Rotate in the fixed or late pass".into());
                }
                if key == op_of("AudioPlayerOneShotSingle") {
                    // [audioPlayer, spawnPoint, audioClip, pitchMin, pitchMax, volume, delay, store]: the light tier plays on
                    // entry, so no delay (OnUpdate's timer) and no stored player.
                    let none = opd(T_NONE, 0)?;
                    if (a.operands[6] != opd(T_INLINE, 0)? && a.operands[6] != none) || a.operands[7] != none {
                        return Err("AudioPlayerOneShotSingle with a delay or a stored player".into());
                    }
                }
                if key == op_of("StringCompare") {
                    // [stringVariable, compareTo, equalEvent, notEqualEvent, storeResult]: texts folded to constants (the cook
                    // refuses a written string variable beside folded ones), so the handler compares interned ids.
                    if a.operands[..2].iter().any(|o| o >> 13 != T_CONST && o >> 13 != T_NONE) {
                        return Err("StringCompare of a string that is not a constant".into());
                    }
                }
                if key == op_of("SendEventByScale") {
                    // [gameObject?, eventTarget x3, xScale, positiveEvent, negativeEvent, space]: raised on the FSM itself.
                    let b = (a.flags & F_OWNER == 0) as usize;
                    if a.operands[b] != opd(T_INLINE, 0)? {
                        return Err("SendEventByScale to an event target other than the FSM itself".into());
                    }
                }
                if key == op_of("SendTrigger2DEventByName") {
                    // [eventTarget x3, trigger, collideTag, collideLayer, sendEvent, storeCollider]: the FSM itself (0) or a
                    // GameObject (1, which this tier reads as the actor's tree); no layer filter, no stored collider.
                    let none = opd(T_NONE, 0)?;
                    let target = a.operands[0];
                    if (target != opd(T_INLINE, 0)? && target != opd(T_INLINE, 1)?)
                        || a.operands[3] >> 13 != T_INLINE
                        || a.operands[5] != none
                        || a.operands[7] != none
                    {
                        return Err("SendTrigger2DEventByName with an event target, layer filter or stored collider the light tier lacks".into());
                    }
                }
                if key == op_of("GetCollision2dInfo") {
                    // [gameObjectHit, relativeVelocity, relativeSpeed, contactPoint, contactNormal, shapeCount, material]: the
                    // normal alone (the tier keeps contact sides, not the other body, its velocity or its material).
                    let none = opd(T_NONE, 0)?;
                    let others = [0usize, 1, 2, 3, 5, 6];
                    if others.iter().any(|k| a.operands[*k] != none) || (a.operands[4] >> 13 != T_CELL && a.operands[4] != none) {
                        return Err("GetCollision2dInfo of more than the contact normal".into());
                    }
                }
                if key == op_of("FindGameObject") {
                    // [objectName, withTag, store]: the camera query, the hero or the Hatcher cage (tags rewritten to INLINE 1 and
                    // INLINE 2 by `cook_tree`).
                    let tagged = a.operands[1] == opd(T_INLINE, 1)? || a.operands[1] == opd(T_INLINE, 2)?;
                    if (!tagged && text(ir, a.operands[1]) != Some("MainCamera")) || text(ir, a.operands[0]) != Some("") {
                        return Err(format!("FindGameObject query other than the main camera, the hero or the cage: {:?} {:?}", text(ir, a.operands[0]), text(ir, a.operands[1])).into());
                    }
                }
                if key == op_of("iTweenRotateTo") && !ctx.boss {
                    // [owner?, id, transformRotation, vectorRotation, time, delay, speed, easeType, loopType, space, ...]: the light
                    // handler eases to a vector over `time` with an ease it knows, no delay, no speed, no loop.
                    let b = (a.flags & F_OWNER == 0) as usize;
                    let none = opd(T_NONE, 0)?;
                    let ease = a.operands[b + 6];
                    let known_ease = LIGHT_EASES.iter().any(|k| opd(T_INLINE, *k).ok() == Some(ease));
                    if a.operands[b + 1] != none
                        || a.operands[b + 4] != opd(T_INLINE, 0)?
                        || a.operands[b + 5] != none
                        || a.operands[b + 7] != opd(T_INLINE, 0)?
                        || !known_ease
                    {
                        return Err(
                            "iTweenRotateTo with a transform target, a delay, a speed, a loop or an ease the light tier lacks".into()
                        );
                    }
                }
                if key == op_of("iTweenScaleTo") && !ctx.boss {
                    // [gameObject?, id, transformScale, vectorScale, time, delay, speed, easeType, loopType, startEvent, finishEvent,
                    // realTime, stopOnExit, loopDontFinish]: the light handler eases a child's scale to a vector over `time` after
                    // `delay`, with an ease it knows, no speed, no loop, no start event, and stops with the state.
                    let b = (a.flags & F_OWNER == 0) as usize;
                    let none = opd(T_NONE, 0)?;
                    let ease = a.operands[b + 6];
                    let known_ease = LIGHT_EASES.iter().any(|k| opd(T_INLINE, *k).ok() == Some(ease));
                    if a.operands[b + 1] != none
                        || a.operands[b + 2] == none
                        || a.operands[b + 5] != none
                        || a.operands[b + 7] != opd(T_INLINE, 0)?
                        || a.operands[b + 8] != none
                        || a.operands[b + 11] != opd(T_INLINE, 1)?
                        || !known_ease
                    {
                        return Err("iTweenScaleTo with a transform target, a speed, a loop, a start event, running past the state, or \
                                    an ease the light tier lacks"
                            .into());
                    }
                }
                if key == op_of("DestroyObject") && !ctx.boss {
                    // [gameObject, delay, detachChildren]: the light handler destroys at once.
                    let zero = |w: u16| w == opd(T_NONE, 0).unwrap_or(0) || w == opd(T_INLINE, 0).unwrap_or(0) || (w >> 13 == T_CONST && ir.pool.get((w & 0x1fff) as usize) == Some(&0));
                    if !zero(a.operands[1]) {
                        return Err("DestroyObject with a delay".into());
                    }
                }
                if key == op_of("iTweenMoveBy") && !ctx.boss {
                    // [id, vector, time, delay, speed, easeType, loopType, space, orientToPath, lookAtObject, lookAtVector, lookTime,
                    // axis, startEvent, finishEvent, realTime, stopOnExit, loopDontFinish]: the light handler moves the owner in
                    // world space with an ease it knows, no delay, no loop, no orientation or look target, no start event, and
                    // stops with the state (it does not run on after the state exits).
                    let none = opd(T_NONE, 0)?;
                    let off = |w: u16| w == none || w == opd(T_INLINE, 0).unwrap_or(0);
                    let zero = |w: u16| off(w) || (w >> 13 == T_CONST && ir.pool.get((w & 0x1fff) as usize) == Some(&0));
                    let ease = a.operands[5];
                    let known_ease = LIGHT_EASES.iter().any(|k| opd(T_INLINE, *k).ok() == Some(ease));
                    if a.flags & F_OWNER == 0
                        || !zero(a.operands[3])
                        || a.operands[6] != opd(T_INLINE, 0)?
                        || a.operands[7] != opd(T_INLINE, 0)?
                        || !off(a.operands[8])
                        || a.operands[9] != none
                        || a.operands[10] != none
                        || a.operands[13] != none
                        || a.operands[16] != opd(T_INLINE, 1)?
                        || !known_ease
                    {
                        return Err("iTweenMoveBy off the owner, with a delay, a loop, self space, an orientation or look target, a start \
                                    event, running past the state, or an ease the light tier lacks"
                            .into());
                    }
                }
                if key == op_of("FireAtTarget") && !ctx.boss {
                    // [gameObject, target, speed, position, spread]: the adapter aims without a spread draw.
                    let zero = |w: u16| {
                        w == opd(T_INLINE, 0).unwrap_or(0)
                            || w >> 13 == T_NONE
                            || (w >> 13 == T_CONST && ir.pool.get((w & 0x1fff) as usize) == Some(&0))
                    };
                    if !zero(a.operands[4]) {
                        return Err("FireAtTarget with a spread".into());
                    }
                }
                if (key == op_of("CreateObject") || key == op_of("SpawnObjectFromGlobalPool")) && !ctx.boss {
                    // [gameObject, spawnPoint, position, rotation, storeObject, ...]: the handler takes the position and the
                    // rotation's z; the store is an object variable or None.
                    let none = opd(T_NONE, 0)?;
                    if a.operands[4] != none && a.operands[4] >> 13 != T_OBJ {
                        return Err("CreateObject or SpawnObjectFromGlobalPool storing into something other than an object variable".into());
                    }
                }
                if key == op_of("FaceDirection") {
                    // [gameObject?, spriteFacesRight, ...]: the sprite faces left natively.
                    let b = (a.flags & F_OWNER == 0) as usize;
                    if a.operands[b] != opd(T_INLINE, 0)? {
                        return Err("FaceDirection of a sprite that faces right".into());
                    }
                }
                if key == op_of("CheckCollisionSide") || key == op_of("CheckCollisionSideEnter") {
                    // [4 stored outputs, 4 events, otherLayer, otherLayerNumber, ignoreTriggers]: a side's event may be unset (the
                    // Leaper listens for the bottom alone), and the handlers then go on to the next side. The layer is read at
                    // run time (only Terrain has contacts); ignoreTriggers changes nothing on terrain.
                    let none = opd(T_NONE, 0)?;
                    if a.operands[..4].iter().any(|o| *o != none) || a.operands[4..8].iter().any(|o| o >> 13 != T_EVENT && *o != none) {
                        return Err("CheckCollisionSide with stored outputs or an event that is not one".into());
                    }
                }
                // RandomFloat with max below min (the Lazy Flyer's `Left`: -3 to -4) is admitted: `Random.Range` takes the two
                // ends in either order, and both tiers' `min + draw * (max - min)` covers the same interval either way.
                if key == wait {
                    // [time, finishEvent, realTime, scratch]: the time is a literal under 500 s.
                    let (tag, p) = (a.operands[0] >> 13, (a.operands[0] & 0x1fff) as usize);
                    let secs = match tag {
                        T_INLINE => inline_value(p as u16) as i64,
                        T_CONST => (ir.pool[p] as i32 >> 16) as i64,
                        // A variable's initial value is the cook's to bound; the run-time range is the author's.
                        T_CELL => 0,
                        _ => return Err("Wait time must be a literal or a variable".into()),
                    };
                    if !(0..=500).contains(&secs) {
                        return Err("Wait time outside 0..=500 s".into());
                    }
                }
            }
        }
    }
    Ok(())
}

fn inline_value(p: u16) -> i32 {
    hk_format::fsm3::inline_value(p)
}

/// The Crawler placements the port admits: `(scene, source id) -> (owner GameObject, FSM source)`,
/// from the cooked regions report. The selection is the one `cook_crawlers` made for HKFSM01.
fn crawler_placements(root: &std::path::Path) -> Result<std::collections::BTreeMap<(u16, u32), (i64, String)>> {
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("data/regions.json"))?)?;
    let mut selected = std::collections::BTreeMap::new();
    for region in report["regions"].as_array().ok_or("regions")? {
        let scene = u16::try_from(region["scene_id"].as_u64().ok_or("scene")?)?;
        for actor in region["actors"].as_array().ok_or("actors")? {
            if actor["movement_control"]["kind"].as_str() != Some("WalkLeftRight") {
                continue;
            }
            let owner = actor["game_object"].as_i64().ok_or("owner")?;
            let id = u32::try_from(actor["spec_source_id"].as_u64().or_else(|| actor["source"].as_str()?.rsplit_once(':')?.1.parse().ok()).ok_or("source ID")?)?;
            let fsm = actor["movement_control"]["fsm"].as_str().ok_or("FSM source")?.to_owned();
            if let Some(previous) = selected.insert((scene, id), (owner, fsm.clone())) {
                if previous != (owner, fsm) {
                    return Err("conflicting Crawler aliases".into());
                }
            }
        }
    }
    Ok(selected)
}

/// Cook every admitted Crawler's own graph (identical graphs share one bank) to `data/crawler3.hkf3`
/// and `data/crawler_fsm3.rs`.
pub fn cook_crawlers3(root: &std::path::Path) -> Result<()> {
    use std::fmt::Write;
    let source = hk_unity::Source::from_doctor(root)?;
    let selected = crawler_placements(root)?;
    if selected.is_empty() {
        return Err("no admitted Crawler placement".into());
    }
    let mut banks: Vec<Cooked> = vec![];
    let mut offsets: Vec<usize> = vec![];
    let mut bundle = vec![];
    let mut rows = String::new();
    for ((scene, id), (owner, sid)) in &selected {
        let (file, path) = sid.rsplit_once(':').ok_or("FSM ID")?;
        let file = source.file(file)?;
        let object = source.object(&file, path.parse()?)?;
        let tree = source.read(&object)?;
        if tree.get("m_GameObject").and_then(|v| v.get("m_PathID")).and_then(hk_unity::Value::int) != Some(*owner) {
            return Err("Crawler FSM owner mismatch".into());
        }
        let fsm = tree.get("fsm").ok_or("FSM")?;
        if fsm.get("name").and_then(hk_unity::Value::str).as_deref() != Some("Crawler") {
            return Err("Crawler graph name".into());
        }
        let cooked = cook_tree(&[(*owner, fsm)])?;
        let index = match banks.iter().position(|b| b.bank == cooked.bank) {
            Some(i) => i,
            None => {
                offsets.push(bundle.len());
                bundle.extend_from_slice(&cooked.bank);
                banks.push(cooked);
                banks.len() - 1
            }
        };
        writeln!(rows, "({scene},{id},{},{}),", offsets[index], banks[index].bank.len())?;
    }
    let first = &banks[0];
    let ev = |name: &str| first.event(name).ok_or_else(|| format!("Crawler event {name}"));
    let runtime = banks.iter().map(|b| Bank::parse(&b.bank).map(|x| x.runtime_bytes()).unwrap_or(0)).max().unwrap_or(0);
    let table = format!(
        "// Original Crawler graphs as HKFSM03 banks, deduplicated only after exact byte comparison.\n\
         pub static BANK:[u8;{}]=*include_bytes!(\"crawler3.hkf3\");\n\
         pub static GRAPHS:&[(u16,u32,u16,u16)]=&[\n{rows}];\n\
         pub const RUNTIME_BYTES:usize={runtime};\n\
         pub const EV_GO_LEFT:u8={};\npub const EV_GO_RIGHT:u8={};\n",
        bundle.len(),
        ev("GO LEFT")?,
        ev("GO RIGHT")?
    );
    write_names(root, "crawler3", &banks[0])?;
    write_families(root, "crawler3", &banks.iter().collect::<Vec<_>>())?;
    std::fs::write(root.join("data/crawler3.hkf3"), &bundle)?;
    std::fs::write(root.join("data/crawler_fsm3.rs"), table)?;
    println!("Crawler: {} placements, {} distinct graphs, {} bank bytes, {} runtime bytes", selected.len(), banks.len(), bundle.len(), runtime);
    Ok(())
}

/// Cook every row of `host/walker_families.json`: the original FSM of each admitted placement of the row's controller kind and
/// attack (identical banks shared), for the Walker on the HKFSM03 kernel (shared/hk-sim walker.rs, walker_fsm.rs). Writes one
/// `data/walker3.hkf3` (every row's banks), one `data/walker_fsm3.rs` (a row per placement naming its family and bank, and per
/// family its interpreter switch, its events and clip ids), and per family `data/<name>3_names.txt` and
/// `data/<name>3_families.txt`. Every bank of a family must give its events and the family's clip names the ids the first
/// does, so one set of ids serves the family. An event the tree does not have, or a clip the row leaves out, is 255 / NO_CLIP.
pub fn cook_walker_families(root: &std::path::Path) -> Result<()> {
    use std::fmt::Write;
    const CLIP_KEYS: [&str; 4] = ["idle", "anticipate", "lunge", "cooldown"];
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("host/walker_families.json"))?)?;
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("data/regions.json"))?)?;
    let source = hk_unity::Source::from_doctor(root)?;
    let mut bundle: Vec<u8> = vec![];
    let mut rows = String::new();
    let mut families = String::new();
    let mut runtime_max = 0;
    let mut scenes: std::collections::BTreeMap<String, hk_unity::scene::Scene> = std::collections::BTreeMap::new();
    // Each placement's children as the tree names them (`Env::points`): the sets, and each GRAPHS row's.
    let mut point_sets: Vec<(Vec<(u8, [i32; 2])>, u32)> = vec![];
    let mut graph_points = String::new();
    for (family, row) in manifest["families"].as_array().ok_or("walker families")?.iter().enumerate() {
        let text = |k: &str| row[k].as_str().map(str::to_owned).ok_or_else(|| format!("walker family without {k}"));
        let (name, kind, attack, fsm_name) = (text("name")?, text("kind")?, text("attack")?, text("fsm")?);
        let interpreter = row["interpreter"].as_bool().ok_or("walker family interpreter switch")?;
        let mut selected = std::collections::BTreeMap::new();
        for region in report["regions"].as_array().ok_or("regions")? {
            let scene = u16::try_from(region["scene_id"].as_u64().ok_or("scene")?)?;
            for actor in region["actors"].as_array().ok_or("actors")? {
                let control = &actor["movement_control"];
                if control["kind"].as_str() != Some(kind.as_str()) || control["parameters"]["attack"]["kind"].as_str() != Some(attack.as_str()) {
                    continue;
                }
                let owner = actor["game_object"].as_i64().ok_or("owner")?;
                let id = u32::try_from(actor["spec_source_id"].as_u64().ok_or("source ID")?)?;
                let sids: Vec<String> = actor["fsm_ids"].as_array().ok_or("fsm_ids")?.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect();
                if let Some(previous) = selected.insert((scene, id), (owner, sids.clone())) {
                    if previous != (owner, sids) {
                        return Err(format!("{name}: conflicting aliases of {scene}:{id}").into());
                    }
                }
            }
        }
        if selected.is_empty() {
            return Err(format!("{name}: no admitted placement").into());
        }
        let clip_names: Vec<Option<String>> =
            CLIP_KEYS.iter().map(|k| row["clips"][*k].as_str().map(str::to_owned)).collect();
        let mut banks: Vec<Cooked> = vec![];
        let mut offsets: Vec<usize> = vec![];
        let mut gas: Option<u8> = None;
        for ((scene, id), (_, sids)) in &selected {
            let mut found = None;
            for sid in sids {
                let (level, path) = sid.rsplit_once(':').ok_or("FSM ID")?;
                let file = source.file(level)?;
                let tree = source.read(&source.object(&file, path.parse()?)?)?;
                let fsm = tree.get("fsm").ok_or("FSM")?;
                // The FSM is one of the actor's own components (its `fsm_ids`); an additively loaded scene's actors carry a
                // shifted object id, so the tree's owner is the FSM's own GameObject.
                if fsm.get("name").and_then(hk_unity::Value::str).as_deref() == Some(fsm_name.as_str()) {
                    let go = tree.get("m_GameObject").and_then(|v| v.get("m_PathID")).and_then(hk_unity::Value::int).ok_or("FSM owner")?;
                    found = Some((go, fsm.clone(), level.to_owned()));
                }
            }
            let (go, fsm, level) = found.ok_or_else(|| format!("{name} {scene}:{id}: no FSM named {fsm_name}"))?;
            if !scenes.contains_key(&level) {
                scenes.insert(level.clone(), hk_unity::scene::Scene::new(&source, &level).map_err(|e| e.to_string())?);
            }
            let hier = crate::enemy_family::hierarchy(&scenes[&level], go).map_err(|e| format!("{name} {scene}:{id}: {e}"))?;
            let cooked = cook_tree_in(&[(go, &fsm)], None, &[], Some(&hier)).map_err(|e| format!("{name} {scene}:{id}: {e}"))?;
            let key = (cooked.points.clone(), cooked.points_on);
            let set = match point_sets.iter().position(|p| *p == key) {
                Some(i) => i,
                None => {
                    point_sets.push(key);
                    point_sets.len() - 1
                }
            };
            write!(graph_points, "{set},")?;
            // The child the gas attack's hit box is (`gas_child`): its handle, the same in every placement's tree.
            if let Some(child) = row["gas_child"].as_str() {
                let kid = hier.find(go, child).ok_or_else(|| format!("{name} {scene}:{id}: no child {child}"))?;
                let h = *cooked.entities.get(&kid).ok_or_else(|| format!("{name} {scene}:{id}: the tree never names {child}"))?;
                if gas.is_some_and(|g| g != h) {
                    return Err(format!("{name} {scene}:{id}: {child} has another handle than on the first placement").into());
                }
                gas = Some(h);
            }
            if let Some(first) = banks.first() {
                // Object references are pooled per scene file, so only the events and the clip names must agree.
                let clips_agree = clip_names.iter().flatten().all(|n| first.string_id(n) == cooked.string_id(n));
                if first.events != cooked.events || !clips_agree {
                    return Err(format!("{name} {scene}:{id}: the tree's events or clip names differ from the first placement's").into());
                }
            }
            let index = match banks.iter().position(|b| b.bank == cooked.bank) {
                Some(i) => i,
                None => {
                    while bundle.len() % 4 != 0 {
                        bundle.push(0);
                    }
                    offsets.push(bundle.len());
                    bundle.extend_from_slice(&cooked.bank);
                    banks.push(cooked);
                    banks.len() - 1
                }
            };
            writeln!(rows, "({family},{scene},{id},{},{}),", offsets[index], banks[index].bank.len())?;
        }
        let first = &banks[0];
        let event = |n: &str| first.event(n).unwrap_or(0xff);
        let mut clips = vec![];
        for n in &clip_names {
            clips.push(match n {
                Some(n) => first.string_id(n).ok_or_else(|| format!("{name}: the tree never names clip {n}"))?,
                None => u32::MAX,
            });
        }
        let collide = match row["collide_state"].as_str() {
            Some(s) => first.state(0, s).ok_or_else(|| format!("{name}: no state {s}"))?,
            None => 0xff,
        };
        let runtime = banks.iter().map(|b| Bank::parse(&b.bank).map(|x| x.runtime_bytes()).unwrap_or(0)).max().unwrap_or(0);
        runtime_max = runtime_max.max(runtime);
        let mut threat = [0xffu8; 2];
        for (k, s) in row["threat_states"].as_array().map(Vec::as_slice).unwrap_or(&[]).iter().enumerate() {
            let s = s.as_str().ok_or("threat state")?;
            *threat.get_mut(k).ok_or_else(|| format!("{name}: more than two threat states"))? =
                first.state(0, s).ok_or_else(|| format!("{name}: no state {s}"))?;
        }
        writeln!(
            families,
            "    WalkerFamily {{ name: \"{name}\", interpreter: {interpreter}, ev_took_damage: {}, ev_recoil_horizontal: {}, \
             ev_turn_left: {}, ev_turn_right: {}, ev_zero_hp: {}, clips: {clips:?}, collide_state: {collide}, gas: {}, \
             threat: {threat:?} }},",
            event("TOOK DAMAGE"),
            event("RECOIL HORIZONTAL"),
            event("TURN LEFT"),
            event("TURN RIGHT"),
            event("ZERO HP"),
            gas.unwrap_or(0xff),
        )?;
        let label = format!("{name}3");
        write_names(root, &label, first)?;
        write_families(root, &label, &banks.iter().collect::<Vec<_>>())?;
        println!(
            "Walker family {name}: {} placements, {} distinct banks, {} bank bytes, {runtime} runtime bytes, interpreter {interpreter}",
            selected.len(),
            banks.len(),
            banks.iter().map(|b| b.bank.len()).sum::<usize>()
        );
    }
    let table = format!(
        "// Generated by host/hk-fsm cook3.rs cook_walker_families from host/walker_families.json; do not edit.\n\
         pub static BANK:[u8;{}]=*include_bytes!(\"walker3.hkf3\");\n\
         /// (family, scene, source id, bank offset, bank length) per placement.\n\
         pub static GRAPHS:&[(u8,u16,u32,u16,u16)]=&[\n{rows}];\n\
         pub static FAMILIES:&[WalkerFamily]=&[\n{families}];\n\
         pub const RUNTIME_BYTES:usize={runtime_max};\n\
         /// The children each placement's tree names, as `(entity handle, offset from the actor)` (`Env::points`), and the set\n\
         /// of each GRAPHS row.\n\
         pub static POINT_SETS:&[&[(u8,[i32;2])]]=&[{}];\n\
         pub static GRAPH_POINTS:&[u8]=&[{graph_points}];\n\
         /// Which children of each set are active as authored, a bit per point.\n\
         pub static POINTS_ON:&[u32]=&[{}];\n",
        bundle.len(),
        point_sets.iter().map(|p| format!("&{:?}", p.0)).collect::<Vec<_>>().join(","),
        point_sets.iter().map(|p| p.1.to_string()).collect::<Vec<_>>().join(","),
    );
    if point_sets.len() > 255 {
        return Err("more than 255 walker point sets".into());
    }
    std::fs::write(root.join("data/walker3.hkf3"), &bundle)?;
    std::fs::write(root.join("data/walker_fsm3.rs"), table)?;
    Ok(())
}

/// Cook the original Gruzzer `Bouncer Control` graph (one graph serves every placement) to
/// `data/gruzzer3.hkf3` and `data/gruzzer_fsm3.rs`.
pub fn cook_gruzzer3(root: &std::path::Path) -> Result<()> {
    let source = hk_unity::Source::from_doctor(root)?;
    let file = source.file("level43")?;
    let object = source.object(&file, 6396)?;
    let tree = source.read(&object)?;
    let owner = tree.get("m_GameObject").and_then(|v| v.get("m_PathID")).and_then(hk_unity::Value::int).ok_or("Gruzzer owner")?;
    let fsm = tree.get("fsm").ok_or("original Gruzzer FSM")?;
    if fsm.get("name").and_then(hk_unity::Value::str).as_deref() != Some("Bouncer Control") {
        return Err("Gruzzer graph name".into());
    }
    let cooked = cook_tree(&[(owner, fsm)])?;
    let need = |what: &str, v: Option<u8>| v.ok_or_else(|| format!("Gruzzer {what}"));
    let state = |n: &str| need(n, cooked.state(0, n));
    let var = |n: &str| cooked.var(0, n).ok_or_else(|| format!("Gruzzer variable {n}"));
    let ev = |n: &str| need(n, cooked.event(n));
    let runtime = Bank::parse(&cooked.bank).map_err(|e| format!("{e:?}"))?.runtime_bytes();
    let table = format!(
        "// The original Gruzzer graph as an HKFSM03 bank.\n\
         pub static BANK:[u8;{}]=*include_bytes!(\"gruzzer3.hkf3\");\n\
         pub const RUNTIME_BYTES:usize={runtime};\n\
         pub const STATE_INITIALISE:u8={};\npub const STATE_STOPPED:u8={};\n\
         pub const CELL_ANGLE:u16={};\npub const EV_BONK_UP:u8={};\npub const EV_BONK_RIGHT:u8={};\npub const EV_BONK_DOWN:u8={};\npub const EV_BONK_LEFT:u8={};\n\
         pub const EV_WAKE:u8={};\npub const EV_STOP:u8={};\n",
        cooked.bank.len(),
        state("Initialise")?,
        state("Stopped")?,
        var("Angle")?,
        ev("BONK UP")?,
        ev("BONK RIGHT")?,
        ev("BONK DOWN")?,
        ev("BONK LEFT")?,
        ev("WAKE")?,
        ev("STOP")?
    );
    write_names(root, "gruzzer3", &cooked)?;
    write_families(root, "gruzzer3", &[&cooked])?;
    std::fs::write(root.join("data/gruzzer3.hkf3"), &cooked.bank)?;
    std::fs::write(root.join("data/gruzzer_fsm3.rs"), table)?;
    println!("Gruzzer: {} bank bytes, {} runtime bytes", cooked.bank.len(), runtime);
    Ok(())
}

/// Cook the admitted Vengefly placements: both owned FSMs (`chaser` and `flyer_receive_direction_msg`) as one
/// tree, chaser first. Every placement must yield the same bank. Writes `data/vengefly3.hkf3` and
/// `data/vengefly_fsm3.rs`.
pub fn cook_vengeflies3(root: &std::path::Path) -> Result<()> {
    use hk_unity::Value as V;
    use std::collections::BTreeMap;
    let source = hk_unity::Source::from_doctor(root)?;
    let metadata: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("data/regions.json"))?)?;
    let mut placements: BTreeMap<(u64, u64), (i64, Vec<String>)> = BTreeMap::new();
    for region in metadata["regions"].as_array().ok_or("regions")? {
        for actor in region["actors"].as_array().ok_or("actors")? {
            if actor["movement_control"]["kind"].as_str() != Some("Vengefly") {
                continue;
            }
            let key = (region["scene_id"].as_u64().ok_or("scene")?, actor["spec_source_id"].as_u64().ok_or("source")?);
            let owner = actor["game_object"].as_i64().ok_or("owner")?;
            let graphs = actor["fsm_ids"].as_array().ok_or("FSM ids")?.iter().map(|id| id.as_str().map(str::to_owned).ok_or("FSM id")).collect::<std::result::Result<Vec<_>, _>>()?;
            if let Some(previous) = placements.insert(key, (owner, graphs.clone())) {
                if previous != (owner, graphs) {
                    return Err("conflicting Vengefly region aliases".into());
                }
            }
        }
    }
    if placements.is_empty() {
        return Err("no admitted Vengefly placement".into());
    }
    let mut bank: Option<Cooked> = None;
    let mut rows = String::new();
    let mut receiver_disabled = 0;
    for ((scene, id), (owner, graphs)) in &placements {
        if graphs.len() != 2 {
            return Err("Vengefly requires both owned FSMs".into());
        }
        let mut named: BTreeMap<String, V> = BTreeMap::new();
        let mut enabled_by_name: BTreeMap<String, i64> = BTreeMap::new();
        for sid in graphs {
            let (file, path) = sid.rsplit_once(':').ok_or("FSM identity")?;
            let file = source.file(file)?;
            let object = source.object(&file, path.parse()?)?;
            let tree = source.read(&object)?;
            if tree.get("m_GameObject").and_then(|v| v.get("m_PathID")).and_then(V::int) != Some(*owner) {
                return Err("Vengefly FSM owner mismatch".into());
            }
            let enabled = tree.get("m_Enabled").and_then(V::int).ok_or("FSM enablement")?;
            let fsm = tree.get("fsm").ok_or("FSM")?.clone();
            let name = fsm.get("name").and_then(V::str).ok_or("FSM name")?;
            // A disabled component never runs and nothing in the port enables it again.
            enabled_by_name.insert(name.clone(), enabled);
            named.insert(name, fsm);
        }
        let (Some(chaser), Some(receiver)) = (named.get("chaser"), named.get("flyer_receive_direction_msg")) else {
            return Err("unexpected Vengefly FSM set".into());
        };
        let cooked = cook_tree(&[(*owner, chaser), (*owner, receiver)])?;
        let mask = (enabled_by_name["chaser"] != 0) as u8 | ((enabled_by_name["flyer_receive_direction_msg"] != 0) as u8) << 1;
        // A disabled chaser never runs. A disabled receiver is the same as an enabled one that nothing messages: it idles
        // until another object sends it a direction, and nothing in the port does.
        if mask & 1 == 0 {
            return Err(format!("Vengefly scene {scene} source {id}: the chaser component is disabled").into());
        }
        if mask != 3 {
            receiver_disabled += 1;
        }
        match &bank {
            None => bank = Some(cooked),
            Some(first) if first.bank != cooked.bank => return Err("Vengefly placements cook to different banks".into()),
            _ => {}
        }
        use std::fmt::Write;
        writeln!(rows, "({scene},{id}),")?;
    }
    let b = bank.ok_or("bank")?;
    let ev = |n: &str| b.event(n).ok_or_else(|| format!("Vengefly event {n}"));
    let st = |n: &str| b.state(0, n).ok_or_else(|| format!("Vengefly state {n}"));
    let sid = |n: &str| b.string_id(n).ok_or_else(|| format!("Vengefly string {n}"));
    let runtime = Bank::parse(&b.bank).map_err(|e| format!("{e:?}"))?.runtime_bytes();
    let table = format!(
        "// The original Vengefly pair (chaser, flyer_receive_direction_msg) as one HKFSM03 bank.\n\
         pub static BANK:[u8;{}]=*include_bytes!(\"vengefly3.hkf3\");\n\
         pub static PLACEMENTS:&[(u16,u32)]=&[\n{}];\n\
         pub const RUNTIME_BYTES:usize={runtime};\n\
         pub const EV_TOOK_DAMAGE:u8={};\npub const EV_GO_UP:u8={};\npub const EV_GO_LEFT:u8={};\npub const EV_GO_RIGHT:u8={};\npub const EV_GO_DOWN:u8={};\n\
         pub const STATE_INITIATE:u8={};\npub const STATE_IDLE:u8={};\npub const STATE_STARTLES:u8={};\npub const STATE_STARTLE:u8={};\n\
         pub const STATE_CHASE_START:u8={};\npub const STATE_IN_SIGHT:u8={};\npub const STATE_OUT_OF_SIGHT:u8={};\npub const STATE_STOP:u8={};\n\
         pub const CLIP_IDLE:u32={};\npub const CLIP_TURN_TO_IDLE:u32={};\npub const CLIP_STARTLE:u32={};\npub const CLIP_CHASE:u32={};\npub const CLIP_TURN_TO_FLY:u32={};\n",
        b.bank.len(),
        rows.lines().map(|l| format!("    {l}\n")).collect::<String>().replace("\n\n", "\n"),
        ev("TOOK DAMAGE")?, ev("GO UP")?, ev("GO LEFT")?, ev("GO RIGHT")?, ev("GO DOWN")?,
        st("Initiate")?, st("Idle")?, st("Startles?")?, st("Startle")?, st("Chase Start")?, st("Chase - In Sight")?, st("Chase - Out of Sight")?, st("Stop")?,
        sid("Idle")?, sid("TurnToIdle")?, sid("Startle")?, sid("Chase")?, sid("TurnToFly")?
    );
    write_names(root, "vengefly3", &b)?;
    write_families(root, "vengefly3", &[&b])?;
    std::fs::write(root.join("data/vengefly3.hkf3"), &b.bank)?;
    std::fs::write(root.join("data/vengefly_fsm3.rs"), table)?;
    println!("Vengefly: {} placements ({receiver_disabled} with the receiver disabled), {} bank bytes, {} runtime bytes", placements.len(), b.bank.len(), runtime);
    Ok(())
}

/// The PlayerData actions name a field; the runtime wants its slot in the save record's reserve.
const PLAYER_DATA: &[&str] = &["SetPlayerDataBool", "SetPlayerDataInt", "GetPlayerDataBool", "GetPlayerDataInt", "PlayerDataBoolTest"];

/// `resolve_player_data` for the boss cooker (boss.rs).
pub fn resolve_player_data_pub(irs: &mut [FsmIr], ctx: &TreeCtx, fields: Option<&[String]>) -> Result<()> {
    resolve_player_data(irs, ctx, fields)
}

fn resolve_player_data(irs: &mut [FsmIr], ctx: &TreeCtx, fields: Option<&[String]>) -> Result<()> {
    let keys: Vec<Option<(u8, u8)>> = PLAYER_DATA.iter().map(|n| op_of(n)).collect();
    for ir in irs.iter_mut() {
        for si in 0..ir.states.len() {
            for ai in 0..ir.states[si].actions.len() {
                let a = &ir.states[si].actions[ai];
                if !keys.contains(&Some((a.family, a.op))) {
                    continue;
                }
                let fields = fields.ok_or("a PlayerData action in a tree cooked without a field list")?;
                // The reads and the test lead with the object they ask when it is not the owner: the field name follows it.
                let has_object = ["GetPlayerDataBool", "GetPlayerDataInt", "PlayerDataBoolTest"].iter().any(|n| op_of(n) == Some((a.family, a.op)));
                let name_at = (has_object && a.flags & F_OWNER == 0) as usize;
                let w = a.operands[name_at];
                let id = if w >> 13 == T_CONST { ir.pool[(w & 0x1fff) as usize] } else { return Err("PlayerData field name is not a constant".into()) };
                let name = ctx.strings.iter().find(|(_, i)| **i == id).map(|(s, _)| s.clone()).ok_or("PlayerData field string")?;
                let slot = fields.iter().position(|f| *f == name).ok_or_else(|| format!("PlayerData field {name} is not in the save record's list"))? as u32;
                let at = match ir.pool.iter().position(|v| *v == slot) {
                    Some(i) => i,
                    None => {
                        ir.pool.push(slot);
                        ir.pool.len() - 1
                    }
                };
                ir.states[si].actions[ai].operands[name_at] = opd(T_CONST, at as u32)?;
            }
        }
    }
    Ok(())
}

/// Cook every acting scene script (the instances `host/cook_scripts.py` selected, in `.hkpsx/script-bank.json`)
/// as HKFSM03 banks: `data/scripts3.hkf3` and `data/script_fsm3.rs`. The PlayerData slot order is the save
/// record's, so the cook takes it from the same file.
pub fn cook_scripts3(root: &std::path::Path) -> Result<()> {
    use hk_unity::Value as V;
    use std::fmt::Write;
    let source = hk_unity::Source::from_doctor(root)?;
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(".hkpsx/script-bank.json"))?)?;
    let fields: Vec<String> = report["player_data_fields"].as_array().ok_or("fields")?.iter().map(|v| v.as_str().unwrap_or_default().to_owned()).collect();
    let mut banks: Vec<Cooked> = vec![];
    let mut offsets: Vec<usize> = vec![];
    let mut bundle = vec![];
    let mut rows = String::new();
    let mut max_runtime = 0;
    for inst in report["instances"].as_array().ok_or("instances")? {
        let scene = inst["scene"].as_u64().ok_or("scene")?;
        let (file_name, go) = inst["source"].as_str().ok_or("source")?.rsplit_once(':').ok_or("source id")?;
        let go: i64 = go.parse()?;
        let want = inst["fsm"].as_str().ok_or("fsm name")?;
        let file = source.file(file_name)?;
        let owner = source.read(&source.object(&file, go)?)?;
        let mut found = None;
        for reference in owner.get("m_Component").and_then(V::list).ok_or("components")? {
            let path = reference.get("component").and_then(|v| v.get("m_PathID")).and_then(V::int).ok_or("component path")?;
            let object = source.object(&file, path)?;
            if object.class_id() == 114 && source.typename(&object)? == "PlayMakerFSM" {
                let tree = source.read(&object)?;
                if tree.get("fsm").and_then(|f| f.get("name")).and_then(V::str).as_deref() == Some(want) {
                    if found.is_some() {
                        return Err("two same-named FSMs on one script owner".into());
                    }
                    found = Some(tree);
                }
            }
        }
        let tree = found.ok_or("script FSM not found on its owner")?;
        let cooked = cook_tree_with(&[(go, tree.get("fsm").ok_or("fsm")?)], Some(&fields))?;
        let index = match banks.iter().position(|b| b.bank == cooked.bank) {
            Some(i) => i,
            None => {
                max_runtime = max_runtime.max(Bank::parse(&cooked.bank).map_err(|e| format!("{e:?}"))?.runtime_bytes());
                offsets.push(bundle.len());
                bundle.extend_from_slice(&cooked.bank);
                banks.push(cooked);
                banks.len() - 1
            }
        };
        writeln!(rows, "    ({scene},{},{},{}),", inst["source_id"].as_u64().ok_or("source id")? & 0x7fff_ffff, offsets[index], banks[index].bank.len())?;
    }
    let events = |b: &Cooked, n: &str| b.event(n);
    let _ = events;
    let table = format!(
        "// The acting scene scripts as HKFSM03 banks (host/cook_scripts.py chose them).\n\
         pub static BANK:[u8;{}]=*include_bytes!(\"scripts3.hkf3\");\n\
         /// (scene, owner source id, bank offset, bank length)\n\
         pub static INSTANCES:&[(u16,u32,u16,u16)]=&[\n{rows}];\n\
         pub const RUNTIME_BYTES:usize={};\n",
        bundle.len(),
        max_runtime
    );
    write_families(root, "scripts3", &banks.iter().collect::<Vec<_>>())?;
    std::fs::write(root.join("data/scripts3.hkf3"), &bundle)?;
    std::fs::write(root.join("data/script_fsm3.rs"), table)?;
    println!("Scripts: {} instances, {} distinct banks, {} bank bytes, {} runtime bytes at most", report["instances"].as_array().map_or(0, Vec::len), banks.len(), bundle.len(), max_runtime);
    Ok(())
}

/// Every HKFSM03 bank the guest links, in the order the build needs them (after `cook_scripts.py`, which names the
/// scripts, and the regions report, which places the enemies).
pub fn cook_all(root: &std::path::Path) -> Result<()> {
    cook_crawlers3(root)?;
    cook_gruzzer3(root)?;
    cook_vengeflies3(root)?;
    crate::enemy_family::cook_families(root)?;
    cook_walker_families(root)?;
    crate::critter::cook_critters(root)?;
    cook_hornet3(root)?;
    cook_scripts3(root)
}

/// Greenpath's Hornet (Fungus1_04_boss): its fight's FSMs and the Encounter's as one boss tree. Writes `data/hornet3.hkf3`,
/// `data/hornet3_fsm3.rs` and `data/hornet3_names.txt`. The tree reads the Steam level file directly.
pub fn cook_hornet3(root: &std::path::Path) -> Result<()> {
    let source = hk_unity::Source::from_doctor(root)?;
    cook_boss_label(root, &source, "hornet3", "level133", crate::boss::hornet_inputs(&source)?, true)?;
    cook_boss_label(root, &source, "hornet_corpse3", "sharedassets105.assets", crate::boss::hornet_corpse_inputs(&source)?, false)
}

fn cook_boss_label(root: &std::path::Path, source: &hk_unity::Source, label: &str, level: &str, inputs: (i64, Vec<(i64, String)>), fight: bool) -> Result<()> {
    use hk_unity::Value as V;
    let (boss, sources) = inputs;
    let mut values: Vec<(i64, V)> = vec![];
    for (go, sid) in &sources {
        let (file, path) = sid.rsplit_once(':').ok_or("FSM identity")?;
        let file = source.file(file)?;
        let tree = source.read(&source.object(&file, path.parse()?)?)?;
        values.push((*go, tree.get("fsm").ok_or("fsm")?.clone()));
    }
    let fsms: Vec<(i64, &V)> = values.iter().map(|(g, v)| (*g, v)).collect();
    // The PlayerData fields Hornet's FSMs read and write, in the order of the adapter's local reserve.
    let fields: Vec<String> = crate::boss::HORNET_FIELDS.iter().map(|s| s.to_string()).collect();
    let cooked = crate::boss::cook_boss_tree(source, level, &fsms, &[boss], Some(&fields))?;
    let mut art_manifest = serde_json::Value::Null;
    std::fs::write(root.join(format!("data/{label}.hkf3")), &cooked.cooked.bank)?;
    std::fs::write(root.join(format!("data/{label}_fsm3.rs")), {
        // The fight's numbers ride with its table; the corpse only needs the event it sends.
        let mut extra = if fight { crate::boss::hornet_extra(source, boss, &cooked.cooked)? } else { crate::boss::corpse_extra(&cooked.cooked) };
        let (clips, manifest) = crate::boss::clips_table(source, level, &cooked)?;
        extra.push_str(&clips);
        art_manifest = manifest;
        crate::boss::rust_table(label, &cooked, &extra)
    })?;
    // The art cook (hk-cook hornet_scene) reads which libraries and clips each animated object needs.
    std::fs::write(root.join(format!("data/{label}_art.json")), serde_json::to_vec_pretty(&art_manifest)?)?;
    write_names(root, label, &cooked.cooked)?;
    write_families(root, label, &[&cooked.cooked])
}
