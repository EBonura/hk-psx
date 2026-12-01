//! HKFSM03 family 9: audio.
use crate::fsm3::{
    r_stateless, Ctx, R_CONT, R_FIN, SOUND_CLIP, SOUND_ONE_SHOT, SOUND_PLAY, SOUND_RANDOM, SOUND_SIMPLE, SOUND_STARTLE,
};
use hk_format::fsm3::ops::audio;

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == audio::AUDIO_PLAYER_ONE_SHOT {
        // AudioPlayerOneShot: the Vengefly's startle cry is its only user.
        c.env().sound |= SOUND_STARTLE;
        r_stateless(c.flags)
    } else if op == audio::AUDIO_PLAY_SIMPLE {
        // AudioPlaySimple [gameObject, volume, oneShotClip]: a one-shot on the actor's own source; a named clip (a cooked
        // string id) rides in `Env::one_shot`, which the adapter reads with `SOUND_SIMPLE`.
        let b = c.skip();
        if !c.is_none(b + 1) {
            let id = c.int(b + 1) as u32;
            c.env().one_shot = id;
        }
        c.env().sound |= SOUND_SIMPLE;
        r_stateless(c.flags)
    } else if op == audio::AUDIO_PLAY_RANDOM {
        // AudioPlayRandom [gameObject, audioClips[], weights[], pitchMin, pitchMax]: a weighted clip as a one-shot at a pitch
        // drawn in the range, which it sets on the source. It always finishes.
        let (n, clips) = c.array(1);
        let (_, weights) = c.array(2);
        if n == 0 {
            return R_FIN;
        }
        if let Some(i) = c.weighted_index(weights, n) {
            let _ = clips;
            let (lo, hi) = (c.fixed(3), c.fixed(4));
            let pitch = lo + psx_math::int32::mul_shr_i32((c.rand() >> 8) as i32, hi - lo, 24);
            let e = c.env();
            e.pitch = pitch;
            e.sound |= SOUND_RANDOM;
            e.sound_pick = i as u8;
        }
        R_FIN
    } else if op == audio::AUDIO_PLAY {
        // AudioPlay [gameObject, volume, oneShotClip, finishedEvent]: no clip, the source plays its own; a clip, a one-shot of
        // it. It finishes on entry (OnEnter ends in Finish), so the finished event is never raised.
        let b = c.skip();
        let none = c.is_none(b + 1);
        let clip = c.int(b + 1) as u32;
        let e = c.env();
        if none {
            e.sound |= SOUND_PLAY;
        } else {
            e.one_shot = clip;
            e.sound |= SOUND_ONE_SHOT;
        }
        R_FIN
    } else if op == audio::SET_AUDIO_CLIP {
        // SetAudioClip [gameObject, audioClip]: the AudioSource's clip, not played. It always finishes.
        let clip = c.int(c.skip()) as u32;
        let e = c.env();
        e.audio_clip = clip;
        e.sound |= SOUND_CLIP;
        R_FIN
    } else if op == audio::SET_AUDIO_VOLUME {
        // SetAudioVolume [gameObject, volume] (every frame when asked): the AudioSource's volume, unless it is None. The
        // actor's own source only; another object has none on this tier.
        let b = c.skip();
        if c.target() == hk_format::fsm3::ENT_SELF && !c.is_none(b) {
            let volume = c.fixed(b);
            c.env().volume = volume;
        }
        r_stateless(c.flags)
    } else if op == audio::SET_AUDIO_PITCH {
        // SetAudioPitch [gameObject, pitch]
        let pitch = c.fixed(c.skip());
        c.env().pitch = pitch;
        r_stateless(c.flags)
    } else {
        R_CONT
    }
}
