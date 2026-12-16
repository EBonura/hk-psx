//! The Knight's look clips against the cooked ability art: the state machine in
//! game/src/look_pose.rs and the loop-section frame choice in game/src/ability_art.rs.
pub mod disc{pub const SCENE_TEXTURE_CAPACITY:usize=1152;}
pub const KNIGHT_SCALE:i32=0;
#[path="../game/src/shade.rs"]pub mod shade;
#[path="../game/src/unpack.rs"]pub mod unpack;
#[path="../game/src/ability_art.rs"]pub mod ability_art;
/// The linked frames' row code is game/build.rs output; the clip and frame choice read only the records.
pub mod linked_art{
    pub static ABILITY_CODED:[u8;0]=[];
    pub static ABILITY_CODED_AT:[u16;0]=[];
    pub fn coded_tile(_:&'static [u8],_:&[u16],_:usize)->Option<&'static [u8]>{Some(&[])}
}
#[path="../game/src/look_pose.rs"]pub mod look_pose;
