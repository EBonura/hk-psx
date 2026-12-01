//! HKFSM03 family 10: particles and effects. The tier keeps no emitter objects: the action raises a request the
//! actor's adapter presents (or, until it has the art, does not).
use crate::fsm3::{r_stateless, Ctx, FX_EMISSION_OFF, FX_EMISSION_ON, FX_PARTICLES_PLAY, FX_PARTICLES_STOP, R_CONT};
use hk_format::fsm3::ops::fx;

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == fx::PLAY_PARTICLE_EMITTER {
        // PlayParticleEmitter [gameObject, emit]
        c.env().fx |= FX_PARTICLES_PLAY;
        r_stateless(c.flags)
    } else if op == fx::SET_PARTICLE_EMISSION {
        // SetParticleEmission [gameObject, emission]: the emitter's enableEmission. It always finishes.
        let on = c.bit(c.skip());
        c.env().fx |= if on { FX_EMISSION_ON } else { FX_EMISSION_OFF };
        crate::fsm3::R_FIN
    } else if op == fx::SET_PARTICLE_EMISSION_RATE {
        // SetParticleEmissionRate [gameObject, emissionRate]: the emitter's emissionRate, on entry and with everyFrame each
        // update. The tier keeps no emitter, so the rate is not presented.
        r_stateless(c.flags)
    } else if op == fx::STOP_PARTICLE_EMITTER {
        // StopParticleEmitter [gameObject]
        c.env().fx |= FX_PARTICLES_STOP;
        r_stateless(c.flags)
    } else {
        R_CONT
    }
}
