#[path="../game/src/hud_state.rs"]mod hud;
extern crate self as psx_gpu;
extern crate self as psx_vram;
extern crate self as psx_rt;
pub mod interrupts{pub static NOW:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);pub fn vblank_count()->u32{NOW.load(std::sync::atomic::Ordering::Relaxed)}}
use std::sync::Mutex;
pub const KNIGHT_SCALE:i32=60693;
pub mod material {
 #[derive(Clone,Copy,Debug)]pub enum BlendMode{Average,Add,Subtract}
 #[derive(Clone,Copy,Debug)]pub struct TextureMaterial{pub clut:u16,pub tpage:u16}
 impl TextureMaterial {pub fn blended(clut:u16,tpage:u16,_:(u8,u8,u8),_:BlendMode)->Self{Self{clut,tpage}}}
}
pub mod prim {
 use super::material::TextureMaterial;
 #[derive(Clone,Copy,Debug)]pub struct Sprite{pub x:i16,pub y:i16,pub w:u16,pub h:u16,pub uv:(u8,u8),pub clut:u16}
 impl Sprite {
  pub const WORDS:usize=4;
  pub const fn new(x:i16,y:i16,w:u16,h:u16,uv:(u8,u8),clut:u16,_:u8,_:u8,_:u8)->Self{Self{x,y,w,h,uv,clut}}
  pub fn with_material(x:i16,y:i16,w:u16,h:u16,uv:(u8,u8),mat:TextureMaterial)->Self{Self{x,y,w,h,uv,clut:mat.clut}}
 }
 pub trait Quadlike{fn as_quad(&self)->QuadTextured;}
 impl Quadlike for QuadTextured{fn as_quad(&self)->QuadTextured{*self}}
 impl Quadlike for Sprite{fn as_quad(&self)->QuadTextured{let(x1,y1)=(self.x+self.w as i16,self.y+self.h as i16);QuadTextured{v:[(self.x,self.y),(x1,self.y),(self.x,y1),(x1,y1)],uv:[self.uv;4],clut:self.clut}}}
 /// The heal flash's untextured quad: the harness keeps its corners and colour (as clut 0xffff, untextured).
 #[derive(Clone,Copy,Debug)]pub struct QuadGouraudBlended{pub v:[(i16,i16);4],pub c:[(u8,u8,u8);4]}
 impl QuadGouraudBlended{pub const WORDS:usize=9;pub const fn new(v:[(i16,i16);4],c:[(u8,u8,u8);4],_:super::material::BlendMode)->Self{Self{v,c}}}
 impl Quadlike for QuadGouraudBlended{fn as_quad(&self)->QuadTextured{QuadTextured{v:self.v,uv:[(self.c[0].1,self.c[0].2);4],clut:0xffff}}}
 #[derive(Clone,Copy,Debug)]pub struct QuadTextured{pub v:[(i16,i16);4],pub uv:[(u8,u8);4],pub clut:u16}
 impl QuadTextured{
  pub const WORDS:usize=9;
  pub const fn new(v:[(i16,i16);4],uv:[(u8,u8);4],clut:u16,_:u16,_:(u8,u8,u8))->Self{Self{v,uv,clut}}
  pub fn with_material(v:[(i16,i16);4],uv:[(u8,u8);4],mat:TextureMaterial)->Self{Self{v,uv,clut:mat.clut}}
  pub fn x(&self)->i16{self.v.iter().map(|p|p.0).min().unwrap()}
  pub fn y(&self)->i16{self.v.iter().map(|p|p.1).min().unwrap()}
  pub fn w(&self)->i16{self.v.iter().map(|p|p.0).max().unwrap()-self.x()}
  pub fn h(&self)->i16{self.v.iter().map(|p|p.1).max().unwrap()-self.y()}
 }
}
pub mod ot {
 use super::prim::{QuadTextured,Quadlike};
 pub struct OrderingTable<const N:usize>{pub sprites:Vec<QuadTextured>}
 impl<const N:usize> OrderingTable<N>{pub fn add<P:Quadlike>(&mut self,_:usize,p:&mut P,_:usize){self.sprites.push(p.as_quad());}}
}
mod display{pub unsafe fn ot_add<const N:usize,P:crate::prim::Quadlike>(ot:&mut crate::ot::OrderingTable<N>,z:usize,p:&mut P,w:usize){ot.add(z,p,w);}}
pub struct VramRect{pub x:u16,pub y:u16,pub w:u16,pub h:u16}
impl VramRect{pub fn new(x:u16,y:u16,w:u16,h:u16)->Self{Self{x,y,w,h}}}
static UPLOADS:Mutex<Vec<(u16,u16,u16,u16)>>=Mutex::new(Vec::new());
pub fn upload_bytes(rect:VramRect,bytes:&[u8]){assert_eq!(bytes.len(),rect.w as usize*rect.h as usize*2);UPLOADS.lock().unwrap().push((rect.x,rect.y,rect.w,rect.h));}
mod input{pub fn checkpoint(){}}
/// The cocoon's code is a room module on the disc; the harness has it resident.
mod modules{pub const LIFEBLOOD:usize=0;pub fn loaded(_:usize)->bool{true}}
mod world{
 pub mod particles {
  pub const HIT_DUST_OWNER:usize=0xd001;
  pub const GULKA_MUZZLE:usize=0xd05f;
  pub mod acid { include!("../shared/gulka_acid.rs"); }
  pub const GULKA_SPLASH:usize=0xd066;
  pub static RAISED:std::sync::Mutex<Vec<(usize,usize,[i32;2])>>=std::sync::Mutex::new(Vec::new());
  pub struct Pool;
  pub fn pool()->&'static mut Pool{Box::leak(Box::new(Pool))}
  impl Pool {
   pub fn spawn_break_salted(&mut self,scene:usize,owner:usize,at:[i32;2]){
    RAISED.lock().unwrap().push((scene,owner,at));
   }
   pub fn spawn_directed(&mut self,scene:usize,owner:usize,at:[i32;2],_angle:i32){
    self.spawn_break_salted(scene,owner,at);
   }
  }
 }
 pub fn scene_of(region:usize)->usize {region}
 pub struct State{pub edges:Vec<u16>}
 impl State{pub fn set_lifeblood_edges(&mut self,edges:&[u16]){self.edges=edges.to_vec();}}
}
mod ability_art {
 pub const SPLAT_FIRST:usize=67;
 pub fn ready(_:usize)->bool {true}
 pub fn frame_index(id:usize,age:u32)->usize {assert_eq!(age,0);id}
 pub fn request_parts(r:std::ops::Range<usize>,n:&mut[u16],l:&mut usize)->bool{
  assert_eq!(r.len(),1);if *l==n.len(){return false;} n[*l]=r.start as u16;*l+=1;true
 }
 pub fn splat_art(i:usize)->crate::lifeblood::Art{
  assert!((67..72).contains(&i));crate::lifeblood::LIFE_FRAMES[crate::lifeblood::SPLAT].parts[0]
 }
}
mod render {
 pub fn resident_quad_tinted(q:&crate::prim::QuadTextured,p:[(i16,i16);4],t:(u8,u8,u8)){
  assert_eq!(t,(0,128,128));resident_quad(q,p);
 }
 pub static HIDDEN:std::sync::Mutex<Vec<u16>>=std::sync::Mutex::new(Vec::new());
 pub static UV:std::sync::Mutex<Vec<(u8,u8)>>=std::sync::Mutex::new(Vec::new());
 pub fn set_visible(id:usize,show:bool){assert!(!show);HIDDEN.lock().unwrap().push(id as u16);}
 pub fn resident_quad(q:&crate::prim::QuadTextured,points:[(i16,i16);4]){
  assert!(points.iter().all(|p|p.0.abs()<1000&&p.1.abs()<1000));
  UV.lock().unwrap().push(q.uv[0]);
 }
}
#[path="../game/src/sine.rs"]mod sine;
#[path="../game/src/lifeblood.rs"]mod lifeblood;
#[path="../game/src/fx.rs"]mod fx;
/// The boot art chunk carries the cocoon art at `LIFE_ART`; this harness
/// hands the real bank over as a chunk of its own.
mod boot_art{pub const LIFE_ART:(usize,usize)=(0,include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../data/lifeblood.hk")).len());}
static BOOT:&[u8]=include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../data/lifeblood.hk"));
fn main(){
 use std::sync::atomic::Ordering::Relaxed;
 lifeblood::upload(BOOT);assert!(!UPLOADS.lock().unwrap().is_empty());
 let mut ot=ot::OrderingTable::<1>{sprites:Vec::new()};lifeblood::append_hud(&mut ot,5,0);assert!(ot.sprites.is_empty());
 lifeblood::append_flash(&mut ot);assert!(ot.sprites.is_empty(),"no heal, no flash");
 // A new mask grows in (Blue Appear, 27 vblanks): small on its first frame, whole once it has finished.
 lifeblood::append_hud(&mut ot,5,2);
 let art=lifeblood::LIFE_FRAMES[lifeblood::BLUE_HUD].parts[0];
 assert!(ot.sprites.iter().all(|q|q.w()<i16::from(art.w)/2&&q.h()<i16::from(art.h)/2),"the appearing mask starts small");
 interrupts::NOW.store(1000,Relaxed);
 ot.sprites.clear();lifeblood::append_hud(&mut ot,5,2);assert_eq!(ot.sprites.iter().map(|s|s.x()).collect::<Vec<_>>(),vec![152,136]);
 for sprite in &ot.sprites {assert_eq!((sprite.y(),sprite.uv[0],sprite.clut),(14,(art.u,art.v),art.clut));assert!(sprite.w()<=14&&sprite.h()<=14);assert_eq!((sprite.w(),sprite.h()),(i16::from(art.w),i16::from(art.h)));}
 // A lost mask swells and goes dark (Blue Break, 15 vblanks) where it was, then is gone.
 ot.sprites.clear();lifeblood::append_hud(&mut ot,5,1);assert_eq!(ot.sprites.len(),2,"one mask and the breaking one");
 interrupts::NOW.store(1010,Relaxed);
 ot.sprites.clear();lifeblood::append_hud(&mut ot,5,1);assert_eq!(ot.sprites.len(),2);
 assert!(ot.sprites.iter().any(|q|q.w()>i16::from(art.w)),"the breaking mask is bigger than a whole one");
 interrupts::NOW.store(1020,Relaxed);
 ot.sprites.clear();lifeblood::append_hud(&mut ot,5,1);assert_eq!(ot.sprites.len(),1,"the break is over");
 interrupts::NOW.store(2000,Relaxed);
 ot.sprites.clear();lifeblood::append_hud(&mut ot,9,22);
 interrupts::NOW.store(3000,Relaxed);
 ot.sprites.clear();lifeblood::append_hud(&mut ot,9,22);assert_eq!(ot.sprites.len(),22);
 for(i,sprite) in ot.sprites.iter().enumerate(){let(x,y)=hud::mask_position(9+21-i as u16);assert_eq!((sprite.x(),sprite.y()),(x,y));assert!(x+i16::from(art.w)<=320&&y+i16::from(art.h)<hud::geo_y(31));}
 // Break every settled mask, then reacquire half while the other half is still breaking.
 for (tick,health,packets) in [(3001,0,22),(3006,11,22),(3016,11,11),(3033,11,11)] {
   interrupts::NOW.store(tick,Relaxed);
   ot.sprites.clear();
   lifeblood::append_hud(&mut ot,9,health);
   assert_eq!(ot.sprites.len(),packets);
   if tick==3006 {
     assert!(ot.sprites[..11].iter().all(|q|q.w()>i16::from(art.w)));
     assert!(ot.sprites[11..].iter().all(|q|q.w()<i16::from(art.w)/2));
   }
   if tick==3033 {assert!(ot.sprites.iter().all(|q|q.w()==i16::from(art.w)));}
 }
 let mut life=lifeblood::World::new();
 let mut state=world::State{edges:vec![]};
 assert_eq!(lifeblood::LIFE_SITES.len(),3);
 let mut rooms=std::env::args().skip(1);
 for (spec,_) in lifeblood::LIFE_SITES {
  attack_routing(*spec);
  let scene=spec.scene;
  let [x,y]=lifeblood::origin(scene);
  let [l,b,r,t]=spec.bounds;
  let poly=[[l,b],[r,b],[r,t],[l,t]];
  life.enter_scene(false);
  assert!(!life.strike(99,&poly).opened);
  for (other,_) in lifeblood::LIFE_SITES {
   if scene!=other.scene {assert!(!life.strike(other.scene,&poly).opened);}
  }
  assert_eq!(lifeblood::draw(&life,scene,(x,y),[0;3]),5);
  assert!(life.strike(scene,&poly).opened);
  assert_eq!(life.bugs.iter().flatten().count(),2);
  assert!(life.splat_visible());
  assert!(lifeblood::draw(&life,scene,(x,y),[0;3])>=4);
  assert_eq!(lifeblood::draw(&life,99,(x,y),[0;3]),0);
  // Use each room's actual terrain with the shell's collider removed.
  let region:usize=rooms.next().unwrap().parse().unwrap();
  let bytes=std::fs::read(rooms.next().unwrap()).unwrap();
  let room=hk_format::Room::parse(&bytes).unwrap();
  let bounds=std::array::from_fn(|_| rooms.next().unwrap().parse::<i32>().unwrap());
  let off=lifeblood::LIFE_BINDINGS.iter().find(|(id,_)| *id as usize==region).unwrap().1.edges;
  let edge=|i:usize| if off.contains(&(i as u16)){[0;4]}else{room.edge(i)};
  // A fresh world's ordinary two-bug fling, with no position changes.
  let mut free=lifeblood::World::new();
  assert!(free.strike(scene,&poly).opened);
  let clips=lifeblood::LIFE_CLIPS;
  // Health Scuttler Spawn plays frame 0 once. Its LoopSection then
  // repeats 1,2,3 even after a wall contact. Each step lasts 5 ticks.
  let spawn=[0,1,2,3,1,2,3,1,2,3,1,2,3,1,2,3,1,2,3];
  for bug in free.bugs.iter().flatten() {
   assert_eq!(bug.frame(clips),clips[0].start);
  }
  let mut impacts=[None;2];
  let mut walls=[None;2];
  for tick in 1..=90 {
   let prev=free.bugs;
   assert_eq!(free.tick(scene,x,bounds,room.counts[5],edge),0);
   let mut n=[0];let mut len=0;
   let pose=free.request_splats(&mut n,&mut len);
   let expected=match tick {3..=4=>Some(67),5..=7=>Some(68),8..=9=>Some(69),10..=12=>Some(70),13..=14=>Some(71),_=>None};
   assert_eq!(pose,[expected.map_or(u8::from(tick<15), |id| id-65),0,0]);
   assert_eq!(free.splat_visible(),tick<15);
   if let Some(id)=expected{
    assert_eq!((len,n[0]),(1,id as u16));
    assert_eq!(free.request_splats(&mut n,&mut len),[1,0,0]);
    assert!(lifeblood::draw(&free,scene,(x,y),pose)>0);
   }
   for (i,entry) in impacts.iter_mut().enumerate() {
    let bug=free.bugs[i].unwrap();
    let old=prev[i].unwrap();
    let frame=bug.frame(clips);
    match bug.phase {
     lifeblood::Phase::Air => {
      assert_eq!(frame,clips[0].start+spawn[tick/5],"Spawn scene {scene} bug {i} tick {tick}");
      if i==0 && tick>=20 {
       // Past the cocoon splash, the first bug emits the first resident quad.
       render::UV.lock().unwrap().clear();
       lifeblood::draw(&free,scene,(bug.body.x,bug.body.y),[0;3]);
       let part=lifeblood::LIFE_FRAMES[frame].parts[0];
       assert_eq!(render::UV.lock().unwrap()[0],(part.u,part.v));
      }
     }
     lifeblood::Phase::Land => assert_eq!(frame,clips[1].start+(bug.animation_age as usize/5).min(2)),
     lifeblood::Phase::Run|lifeblood::Phase::Bounce => assert_eq!(frame,clips[2].start+(bug.animation_age as usize/5)%4),
     lifeblood::Phase::Healing => panic!("unearned heal in scene {scene}"),
    }
    if old.phase==lifeblood::Phase::Air && old.body.x+old.vx/60!=bug.body.x && walls[i].is_none() {
     walls[i]=Some((tick,bug.body.x,bug.body.y,old.vx,bug.vx));
    }
    if bug.phase==lifeblood::Phase::Land && bug.timer==spec.land_ticks {
     assert!(entry.is_none(),"Land restarted in scene {scene}");
     *entry=Some((tick,bug.body.x,bug.body.y,bug.body.vy));
    }
   }
  }
  println!("scene {scene} region {region} floors (tick, Q16 x/y/vy) {impacts:?} walls (tick, Q16 x/y/vx in/out) {walls:?}");
  for impact in impacts {
   assert!(impact.is_some_and(|v| v.3>0),"missing first floor rebound in scene {scene}");
  }
  if matches!(scene,44|64) {
   for wall in walls {
    assert!(wall.is_some_and(|v| v.3>0 && v.4<0),"missing airborne reflection in scene {scene}");
   }
  }
  // Isolate the floor directly below the shell from the horizontal throw.
  let bug=life.bugs[0].as_mut().unwrap();
  bug.body=hk_sim::Player::spawn(x,y);
  bug.vx=0;
  for _ in 0..60 {
   assert_eq!(life.tick(scene,x,bounds,room.counts[5],edge),0);
   let bug=life.bugs[0].unwrap();
   if bug.phase==lifeblood::Phase::Land {
    assert!(bug.body.y<y && bug.body.vy>0,"scene {scene} should rebound below the shell");
    break;
   }
  }
  assert_eq!(life.bugs[0].unwrap().phase,lifeblood::Phase::Land,"scene {scene}");
  assert_eq!(life.leave_scene(),0);
  life.enter_scene(true);
  assert_eq!(lifeblood::draw(&life,scene,(x,y),[0;3]),0);
  assert!(!life.strike(scene,&poly).opened);
  assert!(life.bugs.iter().all(Option::is_none));
 }
 // Camera-only views hide the corresponding haze. The player's collision
 // still comes from their own region even when the camera is next door.
 for &(id,ref binding) in lifeblood::LIFE_BINDINGS {
  lifeblood::apply(&life,&mut state,id as usize,usize::MAX);
  assert_eq!(state.edges,binding.edges);
  assert!(render::HIDDEN.lock().unwrap().is_empty());
  lifeblood::apply(&life,&mut state,usize::MAX,id as usize);
  assert!(state.edges.is_empty());
  assert_eq!(std::mem::take(&mut *render::HIDDEN.lock().unwrap()),binding.off);
 }
 println!("actual Lifeblood uploads, source blue HUD and cocoon/bug draw paths passed");
}

/// HealthCocoon checks trigger tags. A live Scuttler takes DamageEnemies hits,
/// but the nail impact belongs to the bug touched by the nail alone.
fn attack_routing(spec: lifeblood::Spec) {
    use hk_sim::{HeroAttacks, HeroHit, ONE};
    use hk_sim::hero_attack::{Class, Source};
    use lifeblood::strike_lifeblood;
    let [x,y] = spec.origin;
    let first = [x,y];
    let second = [x + 5 * ONE,y];
    let square = [[-ONE,-ONE],[ONE,-ONE],[ONE,ONE],[-ONE,ONE]];
    let mut generic = HeroAttacks::new();
    generic.push(HeroHit::polygon(Source::Thorns, Class::Spell, &square, first, 1));
    generic.push(HeroHit::polygon(Source::Hatchling, Class::Spell, &square, second, 1));
    let mut dream = HeroAttacks::new();
    dream.push(HeroHit::polygon(Source::DreamNail, Class::Dream, &square, first, 1));
    let mut ball = HeroAttacks::new();
    ball.push(HeroHit::spell_box(Source::Fireball, spec.bounds, 15, 1));
    let mut mixed = HeroAttacks::new();
    mixed.push(HeroHit::spell_box(Source::Fireball,
        [second[0]-ONE,y-ONE,second[0]+ONE,y+ONE], 15, 1));
    mixed.push(HeroHit::polygon(Source::Nail, Class::Slash, &square, first, 1));
    for (attacks, expected) in [(&ball,vec![0xd020,0xd022]), (&mixed,vec![0xd020,0xd024,0xd021])] {
        let mut shell = lifeblood::World::new();
        let (hit, by_spell, _) = strike_lifeblood(&mut shell,spec.scene,attacks);
        assert!(hit.opened);
        fx::cocoon(spec.scene, first, x - ONE, by_spell);
        let actual = std::mem::take(&mut *world::particles::RAISED.lock().unwrap());
        assert_eq!(actual, expected.into_iter().map(|owner| (spec.scene,owner,first)).collect::<Vec<_>>());
    }
    let mut results = Vec::new();
    for hits in [&generic, &mixed] {
        let mut life = lifeblood::World::new();
        for blocked in [&generic, &dream] {
            assert!(!strike_lifeblood(&mut life,spec.scene,blocked).0.opened);
        }
        let (opened, centre, nails) = strike_lifeblood(&mut life,spec.scene,&ball);
        assert!(opened.opened && centre.is_some() && nails == 0);
        // Advance the cocoon and both bugs together outside the collision apron.
        for _ in 1..spec.activate_ticks {
            assert_eq!(life.tick(spec.scene,x,[0;4],0,|_|unreachable!()),0);
        }
        for (bug, at) in life.bugs.iter_mut().flatten().zip([first,second]) {
            bug.body.x = at[0];
            bug.body.y = at[1];
            assert_eq!(bug.age,u32::from(spec.activate_ticks)-1);
        }
        assert_eq!(strike_lifeblood(&mut life,spec.scene,hits).0.hit_bugs,0);
        assert_eq!(life.tick(spec.scene,x,[0;4],0,|_|unreachable!()),0);
        assert_eq!(strike_lifeblood(&mut life,spec.scene,&dream).0.hit_bugs,0);
        let (strike, by_spell, count) = strike_lifeblood(&mut life,spec.scene,hits);
        assert!(!strike.opened && by_spell.is_none());
        assert_eq!(strike_lifeblood(&mut life,spec.scene,hits).0.hit_bugs,0);
        // Both bugs share one texture request while retaining their own positions.
        for tick in 0..=15 {
            let mut keys=[0];let mut n=0;
            let poses=life.request_splats(&mut keys,&mut n);
            let p=if tick==15 {0} else {1+tick*2/5};
            assert_eq!(&poses[1..], &[p,p]);
            assert!(n<=1);
            assert_eq!(lifeblood::draw(&life,spec.scene,(x,y),poses),
                       if tick<3 {4} else if tick<15 {2} else {0});
            assert_eq!(life.tick(spec.scene,x,[0,0,i32::MAX,i32::MAX],0,|_|unreachable!()),0);
        }
        results.push((strike.hits().collect::<Vec<_>>(), count, life.leave_scene()));
        assert_eq!(life.leave_scene(),0);
    }
    assert_eq!(results, [(vec![first,second],0,2), (vec![first,second],1,2)]);
}
