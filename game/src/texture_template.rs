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

/// Scene and streamed animation binds all use the same additive material.
/// Keep the SDK's full CLUT and TPAGE words. Only the low UV halves of
/// vertices 2 and 3 are populated. Arbitrary HUD quads bypass this cache.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct BoundTexture {
    pub uv0_clut: u32,
    pub uv1_tpage: u32,
    pub uv2: u16,
    uv3: u16,
}

impl BoundTexture {
    pub const ZERO: Self = Self {
        uv0_clut: 0,
        uv1_tpage: 0,
        uv2: 0,
        uv3: 0,
    };

    #[inline(always)]
    pub fn from_quad(t: &QuadTextured) -> Self {
        debug_assert_eq!(t.color_cmd, super::BOUND_COMMAND);
        debug_assert_ne!(t.uv1_tpage, 0);
        debug_assert_eq!((t.uv2 | t.uv3) >> 16, 0);
        Self {
            uv0_clut: t.uv0_clut,
            uv1_tpage: t.uv1_tpage,
            uv2: t.uv2 as u16,
            uv3: t.uv3 as u16,
        }
    }

    #[inline(always)]
    pub fn expand(&self) -> TextureTemplate {
        TextureTemplate {
            // The additive TPAGE is nonzero even at page and UV origin.
            // Keep the streamed placeholder exactly zero until its first bind.
            color_cmd: if self.uv1_tpage == 0 {
                0
            } else {
                super::BOUND_COMMAND
            },
            uv0_clut: self.uv0_clut,
            uv1_tpage: self.uv1_tpage,
            uv2: self.uv2 as u32,
            uv3: self.uv3 as u32,
        }
    }
}
