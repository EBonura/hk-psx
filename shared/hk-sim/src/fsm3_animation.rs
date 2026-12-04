//! HKFSM03 family 7: sprite animation.
use crate::fsm3::{r_stateless, r_with, Ctx, PH_COLLISION_ENTER, PH_ENTER, R_CONT};
use hk_format::fsm3::{ops::animation, NONE8};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == animation::SET_MESH_RENDERER {
        // SetMeshRenderer [gameObject, active]: the MeshRenderer's `enabled` (OnEnter, IL).
        let on = c.bit(c.skip());
        c.switch(crate::fsm3::SW_MESH, on)
    } else if op == animation::TK2D_SPRITE_SET_COLOR {
        // Tk2dSpriteSetColor [gameObject, color, everyframe]: the tint is not drawn here. The lower-case `everyframe` is an
        // operand, not the update flag: when set the action stays active, as its OnUpdate keeps it (IL).
        let b = c.skip();
        if c.bit(b + 1) {
            R_CONT
        } else {
            r_stateless(c.flags)
        }
    } else if op == animation::TK2D_PLAY_ANIMATION {
        // Tk2dPlayAnimation [gameObject, library, clip]: start the clip; its length is the actor's to say.
        let id = c.int(c.skip() + 1) as u32;
        start(c, id);
        r_stateless(c.flags)
    } else if op == animation::TK2D_PLAY_ANIMATION_WITH_EVENTS {
        // Tk2dPlayAnimationWithEvents [gameObject, clip, triggerEvent, completeEvent]: starts the clip, then stays active,
        // raising the trigger event on the step the clip's trigger frame comes up (as the adapter says, `Env::trigger_frame`)
        // and the complete event once it is over.
        let b = c.skip();
        if c.phase == PH_ENTER {
            let id = c.int(b) as u32;
            start(c, id);
            return R_CONT;
        }
        let (trigger, complete) = (c.event(b + 1), c.event(b + 2));
        let e = c.env();
        if e.trigger_frame && trigger != NONE8 {
            r_with(false, trigger)
        } else if e.anim_left == 0 && complete != NONE8 {
            r_with(false, complete)
        } else {
            R_CONT
        }
    } else if op == animation::TK2D_SPRITE_SET_SCALE {
        // Tk2dSpriteSetScale [gameObject, scale, everyframe]: the tk2dSprite's scale (x and y; the sprite is flat). The action's
        // own `everyframe` field is spelled so the cooker keeps it as an operand: the tier sets the scale on entry only.
        let b = c.skip();
        if c.target() == hk_format::fsm3::ENT_SELF {
            let s = [c.comp(b, 0), c.comp(b, 1)];
            let e = c.env();
            e.sprite_scale = s;
            e.dirty |= crate::fsm3::DIRTY_SPRITE_SCALE;
        }
        crate::fsm3::R_FIN
    } else if op == animation::TK2D_PLAY_FRAME {
        // Tk2dPlayFrame [gameObject, frame]: the clip runs at 12 fps, five 60 Hz ticks a frame.
        let frame = c.int(c.skip());
        let e = c.env();
        let last = (e.play_count as usize).saturating_sub(1);
        e.plays[last].1 = (frame * 5) as u16;
        r_stateless(c.flags)
    } else if op == animation::TK2D_WATCH_ANIMATION_EVENTS {
        // Tk2dWatchAnimationEvents [gameObject, triggerEvent, completeEvent]: stays active, raising the trigger event on the
        // step the clip's trigger frame comes up (as the adapter says), and the complete event once the clip has finished.
        let b = c.skip();
        let (trigger, complete) = (c.event(b), c.event(b + 1));
        let e = c.env();
        if e.trigger_frame && trigger != NONE8 {
            r_with(false, trigger)
        } else if e.anim_left == 0 && complete != NONE8 {
            r_with(false, complete)
        } else {
            R_CONT
        }
    } else {
        let _ = PH_COLLISION_ENTER;
        R_CONT
    }
}

/// Play clip `id` from its first frame: the clip's length, if the actor gave one, is how long it runs.
#[inline(never)]
fn start(c: &mut Ctx<'_, '_>, id: u32) {
    c.play(id, 0);
    let e = c.env();
    e.anim_left = 0xffff;
    for (clip, ticks) in e.clips {
        if clip == id {
            e.anim_left = ticks;
        }
    }
}
