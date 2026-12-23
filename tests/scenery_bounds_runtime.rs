#[path="../game/src/scenery_bounds.rs"] mod candidate;
fn projection(xy:&[i32;8],cx:i32,cy:i32)->[(i32,i32);4] {
    core::array::from_fn(|k|(160+((xy[k*2]-cx)>>8),120-((xy[k*2+1]-cy)>>8)))
}
fn reference(xy:&[i32;8],cx:i32,cy:i32)->Option<[i32;4]> {
    let v=projection(xy,cx,cy);
    if v.iter().all(|p|p.0<0)||v.iter().all(|p|p.0>320)||v.iter().all(|p|p.1<0)||v.iter().all(|p|p.1>240) {None}
    else {Some(candidate::clipped(&v))}
}
fn check(xy:[i32;8],cx:i32,cy:i32) {
    for k in 0..8 { assert!(xy[k].checked_sub(if k%2==0{cx}else{cy}).is_some()); }
    let expected=reference(&xy,cx,cy);
    let bits=candidate::local_indices(&xy);
    let expected_local=[xy[0].min(xy[2]).min(xy[4]).min(xy[6]),xy[1].min(xy[3]).min(xy[5]).min(xy[7]),xy[0].max(xy[2]).max(xy[4]).max(xy[6]),xy[1].max(xy[3]).max(xy[5]).max(xy[7])];
    assert_eq!(candidate::selected(&xy,bits),expected_local);
    let actual=candidate::project_clipped(&xy,bits,cx,cy);
    assert_eq!(actual,expected,"xy={xy:?},offset={cx},{cy}");
    let key=candidate::projection_key(&xy);
    assert_ne!(bits,candidate::AXIS);
    let mut called=false;
    let visible=candidate::visible(&xy,key,cx,cy,|bbox| {
        assert_eq!(Some(*bbox),expected);
        called=true;
        false
    });
    assert_eq!(called,expected.is_some());
    assert_eq!(visible,expected.map(|b|(b,projection(&xy,cx,cy))));
    assert_eq!(candidate::visible(&xy,key,cx,cy,|_|true),None);
    assert_eq!(candidate::project_unclipped(&xy,key,cx,cy),candidate::project_unclipped(&xy,bits,cx,cy));
    if let Some(bb)=actual {
        // Surviving legal and repair paths receive the original four vertices.
        let v=projection(&xy,cx,cy);
        let independent=core::array::from_fn::<_,4,_>(|k|(
            (160+((xy[2*k] as i64-cx as i64)>>8)) as i32,
            (120-((xy[2*k+1] as i64-cy as i64)>>8)) as i32));
        assert_eq!(v,independent);
        assert_eq!(bb,candidate::clipped(&independent));
        assert!(bb.iter().all(|&x|i16::try_from(x).is_ok()));
    }
}
fn rand(s:&mut u64)->u32 {*s=s.wrapping_mul(6364136223846793005).wrapping_add(1);(*s>>32)as u32}
#[test] fn boundaries_all_extrema_corner_positions_and_degenerate_quads() {
    let vals=[i32::MIN,i32::MIN+1,-2000000000,-81921,-81920,-40961,-40960,-40959,-30721,-30720,-30719,-257,-256,-255,-1,0,1,255,256,257,30719,30720,30721,40959,40960,40961,81920,2000000000,i32::MAX-1,i32::MAX];
    for &lo in &vals {for &hi in &vals {for axis in 0..2 {for corner in 0..4 {
        let mut xy=[0;8]; for k in 0..4 {xy[2*k+axis]=lo;}xy[2*corner+axis]=hi;
        check(xy,0,0);
    }}}}
    for edge in [-1,0,1,239,240,241,319,320,321] {for residue in 0..256 {
        let x=(edge-160)*256+residue; let y=(120-edge)*256+residue;
        check([x,0,x,0,x,0,x,0],0,0);check([0,y,0,y,0,y,0,y],0,0);
    }}
}
#[test] fn two_million_valid_full_i32_coordinates_and_camera_offsets() {
    let mut s=0x387954687923u64;
    for _ in 0..2_000_000 {
        let cx=rand(&mut s)as i32;let cy=rand(&mut s)as i32;
        let mut xy=[0;8];
        for k in 0..8 {
            let offset=if k%2==0{cx}else{cy}as i64;
            let low=(i32::MIN as i64+offset).max(i32::MIN as i64);
            let high=(i32::MAX as i64+offset).min(i32::MAX as i64);
            xy[k]=(low+(rand(&mut s)as i64)%(high-low+1))as i32;
        }
        check(xy,cx,cy);
    }
}
#[test] fn translated_reflected_rotated_and_repair_shapes() {
    let mut s=0x4439u64;
    for _ in 0..200_000 {
        let scale=rand(&mut s)as i32;
        let camera=(rand(&mut s)as i32,rand(&mut s)as i32);
        let cx=(((camera.0>>8)as i64*scale as i64)>>12)as i32;
        let cy=(((camera.1>>8)as i64*scale as i64)>>12)as i32;
        let mut xy=[0;8];let mut valid=true;
        for k in 0..8 {
            let delta=(rand(&mut s)%536870912)as i64-268435456;
            let coord=delta+if k%2==0{cx}else{cy}as i64;
            if let Ok(n)=i32::try_from(coord){xy[k]=n;}else{valid=false;}
        }
        if valid {check(xy,cx,cy);}
    }
}

#[test] fn every_packed_value_is_in_bounds_and_every_extrema_permutation_matches() {
    let xy=[i32::MIN,i32::MAX,0,-1,1,0,i32::MAX,i32::MIN];
    for packed in 0..=255 {let _=candidate::selected(&xy,packed);}
    for a in 0..4 {for b in 0..4 {for c in 0..4 {for d in 0..4 {
        let mut xy=[0;8];xy[2*a]=-1000;xy[2*b+1]=-1200;xy[2*c]=2000;xy[2*d+1]=2200;
        check(xy,0,0);
    }}}}
}

#[test]
fn axis_projection_preserves_reversed_vertices_and_q8_edges() {
    for &(cx,cy) in &[(0,0),(-32157,19512)] {
        for &(x,y,u,v) in &[(-1,0,0,240),(320,240,321,241),(-10000,-300,450,400),
                             (12,70,12,96),(0,0,320,240),(21,20,94,20)] {
            for residue in [0,1,127,255] {
                for (x,u) in [(x,u),(u,x)] {
                    for (y,v) in [(y,v),(v,y)] {
                        let x=(x-160)*256+residue+cx;
                        let u=(u-160)*256+residue+cx;
                        let y=(120-y)*256+residue+cy;
                        let v=(120-v)*256+residue+cy;
                        let xy=[x,y,u,y,x,v,u,v];
                        assert_eq!(candidate::projection_key(&xy),candidate::AXIS);
                        check(xy,cx,cy);
                        // A subpixel skew can disappear at this camera and reappear at the next.
                        let mut skew=xy;
                        skew[4]+=1;
                        assert_ne!(candidate::projection_key(&skew),candidate::AXIS);
                        check(skew,cx,cy);
                    }
                }
            }
        }
    }
}

#[test]
fn pass_ranges_preserve_source_order_and_prefix_resume() {
    // Compare every front/back pattern through ten sources, including
    // interleaved views, empty passes, and every possible resume position.
    for count in 0..=10 {
        for mask in 0usize..1 << count {
            let is_front = |i: usize| mask & (1 << i) != 0;
            let mut passes = candidate::PassBounds::new(count);
            for i in 0..count {
                passes.bind(i, is_front(i));
            }
            for front in [false, true] {
                for start in 0..=count {
                    let old = (start..count).filter(|&i| is_front(i) == front);
                    let new = passes.range(front, start, count).filter(|&i| is_front(i) == front);
                    assert!(new.eq(old));
                }
            }
        }
    }
}

#[test]
fn grouped_draws_only_scan_their_own_pass() {
    let mut passes = candidate::PassBounds::new(1024);
    for i in 0..1024 {
        passes.bind(i, i >= 600);
    }
    assert_eq!(passes.range(false, 32, 1024), 32..600);
    assert_eq!(passes.range(true, 0, 1024), 600..1024);
    assert!(passes.range(false, 1024, 1024).is_empty());
}

#[test]
fn spike_depth_keeps_source_order_and_never_replays_a_prefix() {
    // Every ordering of deeper, on-plane and foreground draws for small views.
    for count in 0..=7usize {
        for pattern in 0..3usize.pow(count as u32) {
            let kind = |i: usize| pattern / 3usize.pow(i as u32) % 3;
            let mut bounds = candidate::PassBounds::new(count);
            for i in 0..count {
                bounds.bind(i, kind(i) == 2);
                if kind(i) != 2 {
                    bounds.bind_depth(i, kind(i) == 1);
                }
            }
            for has_spikes in [false, true] {
                let mut passes = bounds;
                passes.finish_depth(has_spikes);
                let floor = passes.terrain();
                let back = |i: &usize| kind(*i) != 2;
                let expected: Vec<_> = (0..count).filter(back).collect();
                let mut suffix: Vec<_> = expected.iter().copied().rev()
                    .take_while(|&i| has_spikes && kind(i) == 1).collect();
                suffix.reverse();
                assert_eq!(floor.clone().filter(back).collect::<Vec<_>>(), suffix);
                for next in (0..=floor.start).chain([count]) {
                    let prefix = 0..next.min(floor.start);
                    let rest = next..floor.start;
                    let actual: Vec<_> = prefix.chain(rest).chain(floor.clone()).filter(back).collect();
                    assert_eq!(actual, expected);
                }
                assert!(passes.range(true, 0, count).filter(|&i| kind(i) == 2)
                    .eq((0..count).filter(|&i| kind(i) == 2)));
            }
        }
    }
}

use candidate as scenery_bounds;
const FRONT: u8 = 1;
#[path="../game/src/draw_memo.rs"]
mod draw_memo;

#[test]
fn warm_draw_byte_roundtrips_legal_flags_for_all_corner_orderings() {
    for bits in 0..256 {
        let xy = core::array::from_fn(|i| (bits >> i) & 1);
        let projection = u16::from(candidate::projection_key(&xy));
        for flags in 0u8..=255 {
            // EMPTY_TEXTURE short circuits before SOLID_BLACK.
            if flags & 48 == 48 { continue; }
            let info = u16::from(flags) << 8 | projection;
            let byte = draw_memo::pack(info);
            assert_ne!(byte, u8::MAX);
            let front = if flags & FRONT == 0 { 0 } else { 7 };
            assert_eq!(draw_memo::unpack(byte, front, &xy), info);
        }
    }
}
