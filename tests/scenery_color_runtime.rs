use super::command;

// Host stand-in for the SDK fields read by the real texture cache.
struct QuadTextured {
    color_cmd: u32,
    uv0_clut: u32,
    uv1_tpage: u32,
    uv2: u32,
    uv3: u32,
}
#[path = "../game/src/texture_template.rs"]
mod texture_template;
use texture_template::TextureTemplate;

// Frozen color operations from scenery's gain calculation and quad_words.
// This includes UV/CLUT/TPAGE modifications so tests explicitly verify that
// replacing only words[0] cannot alter other material packet fields.
fn legacy(template: [u32; 9], tint: (u8, u8, u8), gain: u8, opacity: u16) -> [u32; 9] {
    let gain = gain as u16;
    let tint = (
        (tint.0 as u16 * gain / 128) as u8,
        (tint.1 as u16 * gain / 128) as u8,
        (tint.2 as u16 * gain / 128) as u8,
    );
    let mut words = template;
    words[0] = (template[0] & 0xff00_0000)
        | tint.0 as u32
        | ((tint.1 as u32) << 8)
        | ((tint.2 as u32) << 16);
    if opacity & 256 != 0 {
        words[4] &= !(3 << 21);
        words[0] = (words[0] & !255) | 127;
    }
    let opacity = opacity & 255;
    if opacity < 128 {
        let a = opacity as u32;
        words[0] = (words[0] & 0xff00_0000) | a | (a << 8) | (a << 16);
        words[2] = (words[2] & 0xffff) | (0x7814 << 16);
        words[4] = (words[4] & !(3 << 21)) | (2 << 21);
    }
    words
}
#[test]
fn every_gain_channel_and_material_matches_original_rounding() {
    // Exhaust independent channel inputs, all gain bytes (including values
    // beyond the live clamp), and command-byte patterns including real0x2e.
    for high in [0x00, 0x2c, 0x2e, 0x3e, 0x80, 0xff] {
        let template = [
            (high << 24) | 0x713a9b,
            0,
            0x2468_abcd,
            0,
            0xffff_9876,
            0,
            0,
            0,
            0,
        ];
        for gain in 0..=255u8 {
            for value in 0..=255u8 {
                for tint in [(value, 73, 191), (211, value, 19), (37, 143, value)] {
                    for opacity in [128, 255, 128 | 256, 255 | 256] {
                        assert_eq!(
                            command(template[0], tint, gain, opacity),
                            legacy(template, tint, gain, opacity)[0]
                        );
                    }
                }
            }
        }
    }
}
#[test]
fn every_opacity_matches_and_preserves_noncolor_packet_words() {
    assert_eq!(core::mem::size_of::<TextureTemplate>(), 20);
    let mut slot = TextureTemplate::ZERO;
    assert_eq!(slot.words([0; 4]), [0; 9]);
    let mut seed = 0x3a71938bu32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for opacity in 0..=511u16 {
        for _ in 0..512 {
            let template = core::array::from_fn(|_| random());
            let rgb = random();
            let gain = random() as u8;
            let tint = (rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8);
            let expected = legacy(template, tint, gain, opacity);
            // Rebind the same slot each draw, with every command, UV, CLUT and page bit live.
            slot = TextureTemplate::from_quad(&QuadTextured {
                color_cmd: template[0],
                uv0_clut: template[2],
                uv1_tpage: template[4],
                uv2: template[6],
                uv3: template[8],
            });
            let packet = slot.words([template[1], template[3], template[5], template[7]]);
            assert_eq!(packet, template);
            let actual =
                super::with_material(packet, command(0, tint, gain, opacity), opacity, 0x7814);
            assert_eq!(actual, expected);
        }
    }
}
#[test]
fn opaque_nonblack_zero_tint_and_repeated_live_changes_are_exact() {
    let mut seed = 0x5391952bu32;
    for _ in 0..100000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let tint = (seed as u8, (seed >> 8) as u8, (seed >> 16) as u8);
        for gain in [0, 1, 31, 64, 127, 128] {
            let c = command(0x2e123456, tint, gain, 128);
            let zero = ((tint.0 as u16 * gain as u16 / 128) as u8
                | (tint.1 as u16 * gain as u16 / 128) as u8
                | (tint.2 as u16 * gain as u16 / 128) as u8)
                == 0;
            assert_eq!(c & 0xffffff == 0, zero);
            for opacity in [0, 1, 64, 127, 128, 128 | 256, 31 | 256, 128] {
                assert_eq!(
                    command(0x2e123456, tint, gain, opacity),
                    legacy([0x2e123456; 9], tint, gain, opacity)[0]
                );
                let old_core = opacity & 255 == 128 && (opacity & 256 != 0 || zero);
                let cached_zero = opacity == 128 && command(0, tint, gain, opacity) == 0;
                let new_core = opacity & 255 == 128 && (opacity & 256 != 0 || cached_zero);
                assert_eq!(new_core, old_core);
            }
        }
    }
}

const BOUND_COMMAND: u32 = 0x2e80_8080;

#[test]
fn arbitrary_quad_preserves_every_uv_and_bound_placeholder_stays_zero() {
    use texture_template::BoundTexture;
    assert_eq!(core::mem::size_of::<BoundTexture>(), 8);
    let slot = BoundTexture::ZERO;
    assert_eq!(slot.expand().words([0; 4]), [0; 9]);
    for uv in 0..=u16::MAX as u32 {
        let quad = QuadTextured {
            color_cmd: BOUND_COMMAND,
            uv0_clut: (uv << 16) | uv,
            uv1_tpage: ((uv | 32) << 16) | uv,
            uv2: uv,
            uv3: uv ^ 0xffff,
        };
        let xy = [uv, !uv, uv << 16, 0];
        let original = TextureTemplate::from_quad(&quad);
        assert_eq!(
            original.words(xy),
            [BOUND_COMMAND, xy[0], quad.uv0_clut, xy[1], quad.uv1_tpage, xy[2], uv, xy[3], uv ^ 0xffff]
        );
    }
}

#[test]
fn exact_vignette_alpha_survives_recolor_and_never_sets_gpu_command_bits() {
    for alpha in 0..=255u32 {
        let cached = super::vignette_word(0x00a14127, alpha);
        for c in 0..=255u32 {
            let word = super::vignette_word((c << 24) | (c * 0x010101), cached >> 24);
            assert_eq!(word >> 24, alpha);
            let packet = super::with_material([0x2dffffff; 9], word, 128, 0);
            assert_eq!(packet[0], 0x2d000000 | ((c * (256 - alpha) >> 8) * 0x010101));
        }
    }
}

#[test]
fn single_color_word_preserves_bounds_and_mask_bypass_at_every_gain() {
    for alpha in 0..=255u8 {
        for gain in 0..=128u8 {
            let key = u32::from(gain ^ alpha) << 24;
            for opacity in [0u16, 1, 63, 127, 128, 256, 319, 383, 384] {
                let base = super::command(key, (255, 9, 193), gain, opacity);
                let old = if opacity & 255 == 128 {
                    super::vignette_word(base, u32::from(alpha))
                } else {
                    base
                };
                let new = super::shaded_command(base, alpha, opacity as u8);
                assert_eq!(new >> 24, key >> 24);
                assert_eq!(new & 0xffffff, old & 0xffffff);
                assert_eq!(
                    super::with_material([0x2dffffff; 9], new, opacity, 0x5b5b),
                    super::with_material([0x2dffffff; 9], old, opacity, 0x5b5b),
                );
            }
        }
    }
}

#[test]
fn bound_rect_keeps_full_material_and_all_four_corners() {
    use texture_template::BoundTexture;
    for tl in 0..=u16::MAX as u32 {
        for br in [0, tl, tl ^ 0xffff, tl.swap_bytes() >> 16, 0xffff] {
            let q = QuadTextured {
                color_cmd: BOUND_COMMAND,
                uv0_clut: (tl << 16) | tl,
                uv1_tpage: ((br | 32) << 16) | (tl & 0xff00) | (br & 255),
                uv2: (br & 0xff00) | (tl & 255),
                uv3: br,
            };
            let xy = [tl, br, !br, !tl];
            assert_eq!(BoundTexture::from_rect(&q).expand().words(xy),
                       TextureTemplate::from_quad(&q).words(xy));
        }
    }
}
