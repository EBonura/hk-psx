#[path="../game/src/sine.rs"]mod sine;
#[path="../game/src/geo.rs"]mod geo;
use geo::*;
use hk_sim::ONE;
const SHAPE:&[[i32;2]]=&[[-ONE,-ONE],[ONE,-ONE],[ONE,ONE],[-ONE,ONE]];
const FLING:Fling=Fling{speed:[0,0],angle:[90*ONE,90*ONE],spread:[0,0]};
const COIN:CoinSpec=CoinSpec{value:1,gravity:0,body_offset:[0,0],half:[ONE/4;2],pickup_offset:[0,0],pickup_half:[ONE/4;2],bounce:45875,threshold:ONE,friction:13107};
const P:Params=Params{coins:[COIN,CoinSpec{value:5,..COIN},CoinSpec{value:25,..COIN}],pickup_ticks:15,wallet_max:9_999_999};
const ROCK:RockSpec=RockSpec{source_id:12844,scene:0,state:0,x:0,y:0,bounds:[-ONE,-ONE,ONE,ONE],points:SHAPE,lens:[4,0,0,0],hits:5,per_hit:2,final_payout:5,hit_cooldown:2};
trait Rocks {fn rocks(&mut self,scene:usize,rocks:&[RockSpec],polygon:&[[i32;2]])->Strike;}
impl Rocks for World {fn rocks(&mut self,scene:usize,rocks:&[RockSpec],polygon:&[[i32;2]])->Strike {self.strike(scene,polygon,|each|for r in rocks {each(r)})}}
const FAR:[i32;4]=[100*ONE,100*ONE,101*ONE,101*ONE];
const NEAR:[i32;4]=[-ONE,-ONE,ONE,ONE];
const COVER:[i32;4]=[-100*ONE,-100*ONE,100*ONE,100*ONE];
fn enemy(id:u32,drops:[u16;3])->EnemySpec {EnemySpec{source_id:id,scene:0,drops,fling:FLING,offset:[0,0]}}
fn ticks(w:&mut World,n:usize,hero:[i32;4])->Tick {let mut last=Tick::default();for _ in 0..n {last=w.tick(0,P,hero,[0,0],COVER,0,|_|[0;4]);}last}
#[test]fn source_rock_counts_last_hit_adds_both_payouts_and_each_attack_hits_once(){
 for spec in [ROCK,RockSpec{hits:4,per_hit:3,final_payout:6,..ROCK}]{
  let mut w=World::new();let mut total=0;
  for hit in 0..spec.hits {
   w.begin_attack();let e=w.rocks(0,&[spec],SHAPE);assert_eq!(e.hits,1);total+=e.payout;
   for _ in 0..6 {assert_eq!(w.rocks(0,&[spec],SHAPE),Strike::default());}
   assert_eq!(w.hits_remaining(0,0),Some(spec.hits-hit-1));ticks(&mut w,2,FAR);
  }
  assert_eq!(total,spec.hits as u32*spec.per_hit as u32+spec.final_payout as u32);
  assert_eq!(w.spawned_value,total);assert_eq!(w.wallet(),0);assert!(w.rock_depleted(0,0));
  w.begin_attack();assert_eq!(w.rocks(0,&[spec],SHAPE),Strike::default());
  w.death();w.leave_scene(0,P);assert!(w.rock_depleted(0,0));
 }
}
#[test]fn cooldown_reentry_and_overlapping_region_copies_do_not_reset_rock(){
 let mut w=World::new();w.begin_attack();assert_eq!(w.rocks(0,&[ROCK,ROCK],SHAPE).hits,1);
 w.begin_attack();assert_eq!(w.rocks(0,&[ROCK],SHAPE).hits,0);
 ticks(&mut w,2,FAR);assert_eq!(w.rocks(0,&[ROCK],SHAPE).hits,1);
 assert_eq!(w.hits_remaining(0,0),Some(3));w.leave_scene(0,P);
 ticks(&mut w,2,FAR);w.begin_attack();assert_eq!(w.rocks(0,&[ROCK],SHAPE).hits,1);
 assert_eq!(w.hits_remaining(0,0),Some(2));
}
/// Vengeful Spirit's ball: `Check If Nail` takes attack type 2 too, once per ball, as its trigger enters (`strike_ball`).
#[test]fn a_ball_strikes_a_rock_once_as_it_enters_and_needs_no_swing(){
 let ball=|x:i32|[[x-ONE/2,-ONE/2],[x+ONE/2,-ONE/2],[x+ONE/2,ONE/2],[x-ONE/2,ONE/2]];
 let mut w=World::new();let one=|w:&mut World,now:&[[i32;2]],before:Option<&[[i32;2]]>|w.strike_ball(0,now,before,|each|each(&ROCK));
 // Short of the rock, then into it: one hit, though no swing was ever begun.
 assert_eq!(one(&mut w,&ball(-3*ONE),None).hits,0);
 let (a,b)=(ball(-2*ONE),ball(-ONE));
 assert_eq!(one(&mut w,&b,Some(&a)).hits,1);
 // Still inside it the next ticks, past the cooldown too: nothing more.
 for i in 0..4 {let (p,n)=(ball(-ONE+i*ONE/4),ball(-ONE+(i+1)*ONE/4));ticks(&mut w,2,FAR);assert_eq!(one(&mut w,&n,Some(&p)).hits,0);}
 assert_eq!(w.hits_remaining(0,0),Some(4));
 // A ball launched inside the rock (no box a tick ago) enters it at once; the swing that follows is a hit of its own.
 ticks(&mut w,2,FAR);assert_eq!(one(&mut w,&ball(0),None).hits,1);
 ticks(&mut w,2,FAR);w.begin_attack();assert_eq!(w.rocks(0,&[ROCK],SHAPE).hits,1);
 assert_eq!(w.hits_remaining(0,0),Some(2));
}
#[test]fn exact_rock_polygon_excludes_points_inside_only_bounding_box(){
 const NARROW:&[[i32;2]]=&[[0,0],[ONE,0],[0,ONE]];
 let r=RockSpec{points:NARROW,..ROCK};let poly=[[ONE*3/4,ONE*3/4],[ONE,ONE*3/4],[ONE,ONE]];
 let mut w=World::new();w.begin_attack();assert_eq!(w.rocks(0,&[r],&poly).hits,0);
 assert_eq!(w.hits_remaining(0,0),None);
}
#[test]fn pickup_uses_post_lock_trigger_entry_not_stay_and_never_credits_twice(){
 let mut w=World::new();assert!(w.spawn_enemy(0,1,[0,0],enemy(1,[1,0,0])));
 ticks(&mut w,30,NEAR);assert_eq!(w.wallet(),0);assert_eq!(w.active(),1);
 ticks(&mut w,1,FAR);assert_eq!(ticks(&mut w,1,NEAR).collected,1);
 assert_eq!(w.wallet(),1);assert_eq!(w.active(),0);ticks(&mut w,30,NEAR);assert_eq!(w.wallet(),1);
 let mut w=World::new();w.spawn_enemy(0,2,[0,0],enemy(2,[1,0,0]));ticks(&mut w,14,FAR);
 assert_eq!(ticks(&mut w,1,NEAR).collected,1);assert_eq!(w.wallet(),1);
}
#[test]fn pool_overflow_defers_coins_without_early_wallet_credit_or_value_loss(){
 let mut w=World::new();let e=enemy(1,[70,0,0]);assert!(w.spawn_enemy(0,1,[0,0],e));
 assert!(!w.spawn_enemy(0,1,[0,0],e));ticks(&mut w,15,FAR);
 assert_eq!(w.active(),MAX_COINS);assert_eq!(w.pending_value(P),6);assert_eq!(w.spawned_value,64);assert_eq!(w.wallet(),0);
 assert_eq!(ticks(&mut w,1,NEAR).collected,64);ticks(&mut w,15,FAR);
 assert_eq!(w.pending_value(P),0);assert_eq!(ticks(&mut w,1,NEAR).collected,6);
 assert_eq!(w.wallet(),70);assert_eq!(w.spawned_value,70);assert_eq!(w.collected_value,70);
 assert_eq!(w.death(),70);assert_eq!(w.wallet(),0);assert!(!w.spawn_enemy(0,1,[0,0],e));
 w.reset_enemies(0);assert!(w.spawn_enemy(0,1,[0,0],e));
}
#[test]fn queue_capacity_failure_remains_retryable_and_scene_exit_discards_only_loose_value(){
 let mut w=World::new();
 for id in 1..=16 {assert!(w.spawn_enemy(0,id,[0,0],enemy(id,[1,0,0])));}
 assert!(!w.spawn_enemy(0,17,[0,0],enemy(17,[1,0,0])));assert_eq!(w.pending_value(P),16);
 ticks(&mut w,1,FAR);assert!(w.spawn_enemy(0,17,[0,0],enemy(17,[1,0,0])));
 assert_eq!(w.active(),16);assert_eq!(w.pending_value(P),1);w.leave_scene(1,P);assert_eq!(w.active(),16);
 w.leave_scene(0,P);assert_eq!(w.active(),0);assert_eq!(w.pending_value(P),0);assert_eq!(w.discarded_value,17);assert_eq!(w.wallet(),0);
}
#[test]fn denominations_wallet_cap_and_acid_never_invent_credit(){
 let mut w=World::new();w.spawn_enemy(0,1,[0,0],enemy(1,[1,1,1]));ticks(&mut w,15,FAR);
 let index=w.indexed_coins().find(|(_,c)|c.denomination==0).unwrap().0;
 assert!(w.acid(index,P));assert!(!w.acid(index,P));assert_eq!(w.wallet(),0);
 let p=Params{wallet_max:20,..P};let result=w.tick(0,p,NEAR,[0,0],COVER,0,|_|[0;4]);
 assert_eq!(result.collected,30);assert_eq!(w.wallet(),20);assert_eq!(w.discarded_value,1);
}
#[test]fn authored_physics_clock_and_fling_are_deterministic(){
 let p=Params{coins:[CoinSpec{gravity:-45*ONE,..COIN};3],..P};
 let e=EnemySpec{fling:Fling{speed:[15*ONE,30*ONE],angle:[80*ONE,100*ONE],spread:[ONE/4;2]},..enemy(1,[2,0,0])};
 let mut a=World::new();let mut b=World::new();for w in [&mut a,&mut b]{w.spawn_enemy(0,1,[0,20*ONE],e);}
 for _ in 0..60 {a.tick(0,p,FAR,[0,0],COVER,0,|_|[0;4]);b.tick(0,p,FAR,[0,0],COVER,0,|_|[0;4]);}
 let pose=|w:&World|w.coins().map(|c|(c.x,c.y,c.vx,c.vy,c.age)).collect::<Vec<_>>();assert_eq!(pose(&a),pose(&b));
 let mut w=World::new();w.spawn_enemy(0,2,[0,20*ONE],enemy(2,[1,0,0]));
 for _ in 0..60 {w.tick(0,p,FAR,[0,0],COVER,0,|_|[0;4]);}
 assert_eq!(w.coins().next().unwrap().vy,-(45*ONE/50)*50);
}
#[test]fn floor_bounce_settles_and_cached_support_removal_wakes_without_losing_coin(){
 let p=Params{coins:[CoinSpec{gravity:-45*ONE,..COIN};3],..P};
 let mut w=World::new();w.spawn_enemy(0,1,[0,3*ONE],enemy(1,[1,0,0]));let mut bounces=0;
 for _ in 0..1200 {bounces+=w.tick(0,p,FAR,[0,0],COVER,1,|_|[-20*ONE,0,20*ONE,0]).bounces;}
 assert!(bounces>0);let c=w.coins().next().unwrap();assert!(c.grounded);assert_eq!((c.vx,c.vy),(0,0));assert_eq!(c.y,ONE/4);
 let y=c.y;for _ in 0..6 {w.tick(0,p,FAR,[0,0],COVER,1,|_|[0;4]);}
 assert!(w.coins().next().unwrap().y<y);assert_eq!(w.active(),1);assert_eq!(w.wallet(),0);
}
#[test]fn a_payout_thrown_over_the_top_of_the_view_falls_back_into_it(){
 // Fungus1_29's lower views end at y 16; the Massive Moss Charger's Geo is thrown past that.
 let p=Params{coins:[CoinSpec{gravity:-45*ONE,..COIN};3],..P};let view=[-20*ONE,-10*ONE,20*ONE,6*ONE];
 let e=EnemySpec{fling:Fling{speed:[30*ONE,30*ONE],angle:[90*ONE,90*ONE],spread:[0;2]},..enemy(1,[1,0,0])};
 let mut w=World::new();w.spawn_enemy(0,1,[0,3*ONE],e);let mut top=0;
 for _ in 0..1200 {w.tick(0,p,FAR,[0,0],view,1,|_|[-20*ONE,0,20*ONE,0]);top=top.max(w.coins().next().unwrap().y);}
 let c=w.coins().next().unwrap();assert!(top>11*ONE);assert!(c.grounded);assert_eq!(c.y,ONE/4);
 // One at rest above another view stays where it lies.
 for _ in 0..60 {w.tick(0,p,FAR,[0,0],[-20*ONE,-30*ONE,20*ONE,-5*ONE],0,|_|[0;4]);}
 assert_eq!(w.coins().next().unwrap().y,ONE/4);
}
#[test]fn a_payout_thrown_past_the_side_of_the_view_drops_at_it(){
 // The Massive Moss Charger's Geo crosses x 43, the left of the view he is fought in, and hung in the air there.
 let p=Params{coins:[CoinSpec{gravity:-45*ONE,..COIN};3],..P};let view=[-3*ONE,-10*ONE,20*ONE,16*ONE];
 let e=EnemySpec{fling:Fling{speed:[20*ONE,20*ONE],angle:[135*ONE,135*ONE],spread:[0;2]},..enemy(1,[1,0,0])};
 let mut w=World::new();w.spawn_enemy(0,1,[0,3*ONE],e);
 for _ in 0..600 {w.tick(0,p,FAR,[0,0],view,1,|_|[-20*ONE,0,20*ONE,0]);}
 let c=w.coins().next().unwrap();assert!(c.grounded&&c.y==ONE/4&&c.x==-3*ONE,"{c:?}");
}
#[test]fn full_pool_long_edge_scans_preserve_order_contacts_and_currency(){
 // Exercise both contact scans past many checkpoint boundaries. Irrelevant
 // geometry must leave the same deterministic result as the one-floor world.
 let p=Params{coins:[CoinSpec{gravity:-90*ONE,..COIN};3],..P};
 let spec=EnemySpec{fling:Fling{speed:[15*ONE,30*ONE],angle:[80*ONE,100*ONE],spread:[ONE/4;2]},..enemy(1,[MAX_COINS as u16,0,0])};
 let(mut small,mut large)=(World::new(),World::new());
 for w in [&mut small,&mut large]{assert!(w.spawn_enemy(0,1,[0,3*ONE],spec));}
 let floor=[-80*ONE,0,80*ONE,0];
 for _ in 0..120 {
  let a=small.tick(0,p,FAR,[0,0],COVER,1,|_|floor);
  let b=large.tick(0,p,FAR,[0,0],COVER,1024,|i|if i==511 {floor}else{[0;4]});
  assert_eq!(a,b);
  let pose=|w:&World|w.coins().map(|c|(c.x,c.y,c.vx,c.vy,c.age,c.grounded,c.landed)).collect::<Vec<_>>();
  assert_eq!(pose(&small),pose(&large));
 }
 assert_eq!(large.active(),MAX_COINS);assert_eq!(large.spawned_value,MAX_COINS as u32);
 assert_eq!(large.wallet(),0);assert_eq!(large.pending_value(p),0);
}
#[test]fn a_stalactite_rock_lands_is_never_taken_and_goes_after_its_lifetime(){
 let mut w=World::new();let floor=[-50*ONE,-2*ONE,50*ONE,-2*ONE];
 assert!(w.launch_rock(0,[0,0],60,17*ONE,5));
 let rock=*w.coins().next().unwrap();assert_eq!(rock.denomination,geo::ROCK|5);assert!(rock.vy>0&&rock.vx>0);
 let mut ticks=0;let mut landed_at=None;
 while w.active()>0 {
  // The Knight stands on the rock the whole time and takes nothing.
  let hero=w.coins().next().map_or(NEAR,|c|[c.x-ONE,c.y-ONE,c.x+ONE,c.y+ONE]);
  let t=w.tick(0,P,hero,[0,0],COVER,1,|_|floor);assert_eq!(t.collected,0);
  if let Some(c)=w.coins().next() {assert!(c.y>floor[1]);if c.landed&&landed_at.is_none(){landed_at=Some(ticks);}}
  ticks+=1;assert!(ticks<60*30,"the rock never went");
 }
 assert!(ticks-landed_at.unwrap()>=570);assert_eq!((w.wallet(),w.spawned_value,w.collected_value),(0,0,0));
 // A full pool flings nothing.
 let mut w=World::new();for _ in 0..MAX_COINS {assert!(w.launch_rock(0,[0,0],90,ONE,0));}
 assert!(!w.launch_rock(0,[0,0],90,ONE,0));
}
#[test]fn a_geo_burst_takes_the_slots_of_stalactite_rocks_only_when_it_needs_them(){
 let mut w=World::new();
 for _ in 0..12 {assert!(w.launch_rock(0,[0,0],90,ONE,0));}
 let rocks=|w:&World|w.coins().filter(|c|c.denomination&geo::ROCK!=0).count();
 // A burst that fits the free slots leaves every rock alone.
 assert!(w.spawn_chest(0,7,[0,0],FLING,[(MAX_COINS-12)as u16,0,0]));
 ticks(&mut w,1,FAR);assert_eq!((rocks(&w),w.active(),w.pending_value(P)),(12,MAX_COINS,0));
 // One more coin takes a rock's slot rather than waiting for it to go.
 assert!(w.spawn_chest(0,8,[0,0],FLING,[5,0,0]));
 ticks(&mut w,1,FAR);assert_eq!((rocks(&w),w.active(),w.pending_value(P)),(7,MAX_COINS,0));
 // With no rock left, Geo waits in the pending queue as before.
 assert!(w.spawn_chest(0,9,[0,0],FLING,[10,0,0]));
 ticks(&mut w,1,FAR);assert_eq!((rocks(&w),w.pending_value(P)),(0,3));
}
#[test]fn a_rock_restored_before_its_bank_is_admitted_takes_its_identity_and_clamped_hits_from_the_first_swing(){
 let mut w=World::new();assert!(w.restore_rock(0,0,3));assert_eq!(w.hits_remaining(0,0),Some(3));
 w.begin_attack();assert_eq!(w.rocks(0,&[ROCK],SHAPE).hits,1);assert_eq!(w.hits_remaining(0,0),Some(2));
 let mut over=World::new();assert!(over.restore_rock(0,0,99));over.begin_attack();assert_eq!(over.rocks(0,&[ROCK],SHAPE).hits,1);assert_eq!(over.hits_remaining(0,0),Some(ROCK.hits-1));
}

/// Gathering Swarm (`GeoControl.OnEnable` starts `Getter` while the charm is worn): the coin waits `Range(1, 1.7)` s,
/// its bug eases in, then it is a gravity-free trigger pulled to the Knight through any terrain, and his HeroBox takes it.
#[test]fn a_swarm_coin_waits_eases_its_bug_in_then_flies_to_the_knight(){
 let mut w=World::new();w.set_swarm(true);
 assert!(w.spawn_enemy(0,7,[0,0],enemy(7,[1,0,0])));
 // Far away (20 units right and 5 up), a wall's worth of edges between: the coin rests until the bug lands.
 let hero_at=[20*ONE,5*ONE];let hero=[hero_at[0]-ONE/2,hero_at[1]-ONE,hero_at[0]+ONE/2,hero_at[1]+ONE];
 let wall=|_:usize|[10*ONE,-50*ONE,10*ONE,50*ONE];
 let mut seen_easing=false;let mut attracted_at=None;let mut collected_at=None;
 for t in 0..600 {
  let e=w.tick(0,P,hero,hero_at,COVER,1,wall);
  let c=w.coins().next().copied();
  if let Some(c)=c {
   if c.getter==Getter::Easing {if !seen_easing {assert!(t>=59&&t<=103,"bug at tick {t}");}seen_easing=true;assert!(c.bug_offset().is_some());}
   if c.getter==Getter::Attracted&&attracted_at.is_none(){attracted_at=Some(t);assert_eq!(c.bug_offset(),Some(GEO_SWARM.rest));}
   if c.getter==Getter::Waiting {assert!(c.bug_offset().is_none());}
  }
  if e.coins==1 {collected_at=Some(t);break;}
 }
 assert!(seen_easing);let a=attracted_at.expect("never attracted");let c=collected_at.expect("never collected");
 assert!(a>=59+18&&a<=102+30,"attracted at {a}");assert!(c>a,"collected at {c}");
 assert_eq!(w.wallet(),1);assert_eq!(w.active(),0);
}
#[test]fn without_the_charm_a_coin_never_starts_its_getter(){
 let mut w=World::new();assert!(w.spawn_enemy(0,7,[0,0],enemy(7,[1,0,0])));
 let hero_at=[20*ONE,5*ONE];let hero=[hero_at[0]-ONE/2,hero_at[1]-ONE,hero_at[0]+ONE/2,hero_at[1]+ONE];
 for _ in 0..400 {w.tick(0,P,hero,hero_at,COVER,0,|_|[0;4]);}
 let c=w.coins().next().copied().expect("the coin stays");assert_eq!(c.getter,Getter::Off);assert!(c.bug_offset().is_none());
 assert_eq!(w.wallet(),0);
}
/// `FixedUpdate`'s pull: the velocity held to 20 before each step, plus at most 3 a step (150 * 0.02 at mass 1).
#[test]fn the_pull_holds_the_coin_near_its_speed_limit(){
 let mut w=World::new();w.set_swarm(true);assert!(w.spawn_enemy(0,7,[0,0],enemy(7,[1,0,0])));
 let hero_at=[500*ONE,0];let hero=[hero_at[0]-ONE/2,-ONE,hero_at[0]+ONE/2,ONE];
 for _ in 0..600 {w.tick(0,P,hero,hero_at,COVER,0,|_|[0;4]);}
 let c=w.coins().next().copied().unwrap();assert_eq!(c.getter,Getter::Attracted);
 let speed=hk_sim::fixed::hypot(c.vx,c.vy) as i32;assert!(speed>=20*ONE-ONE/64&&speed<=23*ONE+ONE/64,"speed {speed}");assert!(c.vx>0);
}

#[test]
fn rock_keys_round_trip_every_slot_including_zero_and_refuse_aliases() {
    let mut w = World::new();
    for i in 0..MAX_ROCK_STATES {
        assert!(w.restore_rock(i / 16, i % 16, i as u8));
    }
    assert!(!w.restore_rock(16, 0, 9));
    assert!(!w.restore_rock(0, 16, 9));
    assert!(!w.restore_rock(usize::MAX, 1, 9));
    assert_eq!(w.hits_remaining(0, 16), None);
    assert_eq!(w.rock_states().count(), MAX_ROCK_STATES);
    for (i, (scene, state, left)) in w.rock_states().enumerate() {
        assert_eq!((scene, state, left), (i / 16, i % 16, i as u8));
        assert_eq!(w.hits_remaining(scene, state), Some(left));
    }
    assert!(w.restore_rock(0, 0, 7));
    assert_eq!(w.hits_remaining(0, 0), Some(7));
}

#[test]
fn full_ledger_rejects_untracked_payout_before_it_enters_the_coin_queue() {
    let mut w = World::new();
    for i in 0..MAX_ROCK_STATES {
        assert!(w.restore_rock(i / 16, i % 16, 2));
    }
    w.begin_attack();
    let extra = RockSpec { scene: 16, ..ROCK };
    assert_eq!(w.rocks(16, &[extra], SHAPE).payout, 0);
    assert_eq!(w.pending_value(P), 0);
    assert_eq!(w.deferred_events, 1);
    assert_eq!(w.hits_remaining(16, 0), None);
    assert_eq!(w.rocks(0, &[ROCK], SHAPE).payout, 2);
    assert_eq!(w.pending_value(P), 2);
}

#[test]
fn highest_scene_and_state_keep_the_full_cooked_cooldown() {
    let mut w = World::new();
    let r = RockSpec { scene: 255, state: 15, hit_cooldown: 255, ..ROCK };
    w.begin_attack();
    assert_eq!(w.rocks(255, &[r], SHAPE).payout, 2);
    assert_eq!(w.rock_states().next(), Some((255, 15, 4)));
    w.begin_attack();
    ticks(&mut w, 254, FAR);
    assert_eq!(w.rocks(255, &[r], SHAPE).payout, 0);
    ticks(&mut w, 1, FAR);
    assert_eq!(w.rocks(255, &[r], SHAPE).payout, 2);
    assert_eq!(w.rock_states().next(), Some((255, 15, 3)));
}

#[test]
fn replacing_rocks_and_destroying_currency_keep_slot_and_queue_counts_exact() {
    let mut w = World::new();
    ticks(&mut w, 17, FAR); // empty still advances the 50 Hz cadence
    for i in 0..MAX_COINS {
        assert!(w.launch_rock(0, [0, 0], 90, 0, (i & 1) as u8));
    }
    assert_eq!(w.active(), MAX_COINS);
    assert!(w.spawn_chest(0, 1, [0, 0], FLING, [61, 0, 0]));
    assert!(w.spawn_chest(0, 1, [0, 0], FLING, [7, 0, 0]));
    assert!(w.spawn_chest(1, 2, [0, 0], FLING, [0, 2, 0]));
    ticks(&mut w, 1, FAR);
    assert_eq!(w.active(), MAX_COINS);
    assert_eq!(w.pending_value(P), 14);
    assert!(w.acid(31, P));
    assert!(!w.acid(31, P));
    assert_eq!(w.active(), MAX_COINS - 1);
    ticks(&mut w, 1, FAR);
    assert_eq!(w.pending_value(P), 13);
    assert_eq!(w.active(), MAX_COINS);
    w.leave_scene(1, P);
    assert_eq!(w.pending_value(P), 3);
    w.leave_scene(0, P);
    assert_eq!(w.discarded_value, 78);
    assert_eq!((w.pending_value(P), w.active()), (0, 0));
    assert!(w.launch_rock(0, [0, 0], 90, 0, 0));
    assert_eq!(w.active(), 1);
    w.reset(P);
    assert_eq!(w.active(), 0);
}
