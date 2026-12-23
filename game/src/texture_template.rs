//! A textured quad supplies five GP0 material words. The packet arena supplies
//! the tag and each draw supplies all four positions, including clipped draws.
use super::QuadTextured;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct TextureTemplate {
    pub color_cmd: u32,
    pub uv0_clut: u32,
    pub uv1_tpage: u32,
    pub uv2: u32,
    pub uv3: u32,
}

impl TextureTemplate {
    #[cfg(test)]
    pub const ZERO: Self = Self {
        color_cmd: 0,
        uv0_clut: 0,
        uv1_tpage: 0,
        uv2: 0,
        uv3: 0,
    };

    #[inline(always)]
    pub fn from_quad(t: &QuadTextured) -> Self {
        Self {
            color_cmd: t.color_cmd,
            uv0_clut: t.uv0_clut,
            uv1_tpage: t.uv1_tpage,
            uv2: t.uv2,
            uv3: t.uv3,
        }
    }

    #[inline(always)]
    pub fn words(&self, xy: [u32; 4]) -> [u32; 9] {
        [
            self.color_cmd,
            xy[0],
            self.uv0_clut,
            xy[1],
            self.uv1_tpage,
            xy[2],
            self.uv2,
            xy[3],
            self.uv3,
        ]
    }
}

/// Only scene and streamed animation binds use this additive rectangle.
/// Two opposite UV corners retain both material halfwords. Arbitrary HUD
/// quads continue through TextureTemplate::from_quad with four independent UVs.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct BoundTexture {
    pub uv0_clut: u32,
    pub uv3_tpage: u32,
}

impl BoundTexture {
    pub const ZERO: Self = Self { uv0_clut: 0, uv3_tpage: 0 };

    #[inline(always)]
    pub fn from_rect(t: &QuadTextured) -> Self {
        debug_assert_eq!(t.color_cmd, super::BOUND_COMMAND);
        debug_assert_ne!(t.uv1_tpage >> 16, 0);
        debug_assert_eq!(t.uv3 >> 16, 0);
        let rect = Self {
            uv0_clut: t.uv0_clut,
            uv3_tpage: (t.uv1_tpage & 0xffff_0000) | t.uv3,
        };
        debug_assert_eq!(rect.expand().uv1_tpage, t.uv1_tpage);
        debug_assert_eq!(rect.expand().uv2, t.uv2);
        rect
    }

    #[inline(always)]
    pub fn expand(&self) -> TextureTemplate {
        let tl = self.uv0_clut;
        let br = self.uv3_tpage;
        TextureTemplate {
            // The additive TPAGE is nonzero even at UV origin.
            color_cmd: if br == 0 { 0 } else { super::BOUND_COMMAND },
            uv0_clut: tl,
            uv1_tpage: (br & !0xff00) | (tl & 0xff00),
            uv2: (tl & 255) | (br & 0xff00),
            uv3: br & 0xffff,
        }
    }
}
