//! Only these five GP0 words survive a texture bind. The packet arena supplies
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
