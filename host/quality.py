"""Measured scenery quality and stable development-region residency layout.

Only static SpriteRenderer scenery uses this cap. Knight/nail/enemy animation
sampling and HUD quality remain unchanged. The first 98 region IDs remain
stable. Eight Town views append full supported scenery/collision coverage;
spatial partitions do not implement source scripts.
"""
# Scene catalog: every cooker, generated table and guest constant derives its
# scene list from here. Runtime/camera envelopes follow tools/cook_scene_pack.py.
#
# Before adding a row, measure the candidate with tools/cook_scene_pack.py and
# read its per-view numbers: the 416-slot TEXTURE_BUDGET below is per view, so a
# scene's answer is its worst view, not its total. Appending keeps every existing
# chunk id, because fixed_regions() lays the grid scenes out in scene_id order
# and cook_fingerprints() deliberately leaves this file out of the cache key.
#
# Room_shop (level17), Sly's shop and the only scene that makes P17's purchases
# reachable, fits with room to spare: 6 views, chunks 694 to 699, tightest view
# 87 of 416 CLUT slots, 1 of 5 pages, 70,372 of 393,216 room bytes, a
# 71,656-byte scene bank, decoder and packet bound PASS, 7.8 s to cook. Its way
# in is Dirtmouth's door_sly, whose serialized targetScene is empty because its
# Door Control FSM holds the destination; `regions.door_destination` reads it,
# so the gate cooks. See out_of_reach in .hkpsx/shop-catalog.json.
#
# That 87 was written here as 90 until it was re-measured against the cooked
# packs. 90 is the view's texture count, which is bounded separately at 640 by
# what HKROOM02's table can address; the 416 below counts distinct palettes.
# The two were the same number before frames started tiling and are not now, so
# read tools/texture_headroom.py's `cluts` column and not its `textures` one.
SCENE_TABLE = (
    {'scene_id': 0, 'scene_name': 'Tutorial_01', 'file': 'level6',
     'runtime_bounds': [0,-5,210,100], 'camera_global_bounds': [10,0,196,92]},
    {'scene_id': 1, 'scene_name': 'Town', 'file': 'level7',
     'runtime_bounds': [0,-5,270,76], 'camera_global_bounds': [10,8,258,68]},
    {'scene_id': 2, 'scene_name': 'Crossroads_01', 'file': 'level37',
     'runtime_bounds': [-2,-5,102,49], 'camera_global_bounds': [0,0,100,42]},
    {'scene_id': 3, 'scene_name': 'Crossroads_02', 'file': 'level38',
     'runtime_bounds': [-2,-5,92,36], 'camera_global_bounds': [0,0,90,30]},
    {'scene_id': 4, 'scene_name': 'Crossroads_07', 'file': 'level43',
     'runtime_bounds': [-2,-5,45,116], 'camera_global_bounds': [0,0,43,110]},
    {'scene_id': 5, 'scene_name': 'Crossroads_03', 'file': 'level39',
     'runtime_bounds': [-2, -6, 32, 77], 'camera_global_bounds': [0, 0, 30, 72]},
    {'scene_id': 6, 'scene_name': 'Crossroads_04', 'file': 'level40',
     'runtime_bounds': [-2, -5, 162, 32], 'camera_global_bounds': [0, 0, 160, 30]},
    {'scene_id': 7, 'scene_name': 'Crossroads_05', 'file': 'level41',
     'runtime_bounds': [-2, -5, 77, 26], 'camera_global_bounds': [0, 0, 75, 25]},
    {'scene_id': 8, 'scene_name': 'Crossroads_06', 'file': 'level42',
     'runtime_bounds': [-2, -5, 62, 61], 'camera_global_bounds': [0, 0, 60, 60]},
    {'scene_id': 9, 'scene_name': 'Crossroads_08', 'file': 'level44',
     'runtime_bounds': [-2, -5, 54, 44], 'camera_global_bounds': [0, 0, 52, 43]},
    {'scene_id': 10, 'scene_name': 'Crossroads_09', 'file': 'level45',
     'runtime_bounds': [-2, -5, 88, 26], 'camera_global_bounds': [0, 0, 86, 25]},
    {'scene_id': 11, 'scene_name': 'Crossroads_10', 'file': 'level46',
     'runtime_bounds': [-2, -5, 77, 69], 'camera_global_bounds': [0, 0, 75, 68]},
    {'scene_id': 12, 'scene_name': 'Crossroads_12', 'file': 'level51',
     'runtime_bounds': [-2, -5, 72, 25], 'camera_global_bounds': [0, 0, 70, 24]},
    {'scene_id': 13, 'scene_name': 'Crossroads_13', 'file': 'level52',
     'runtime_bounds': [-2, -5, 82, 48], 'camera_global_bounds': [0, 0, 80, 47]},
    {'scene_id': 14, 'scene_name': 'Crossroads_14', 'file': 'level53',
     'runtime_bounds': [-2, -5, 35, 49], 'camera_global_bounds': [0, 0, 33, 48]},
    {'scene_id': 15, 'scene_name': 'Crossroads_16', 'file': 'level55',
     'runtime_bounds': [-2, -6, 78, 28], 'camera_global_bounds': [0, 0, 76, 27]},
    {'scene_id': 16, 'scene_name': 'Crossroads_18', 'file': 'level56',
     'runtime_bounds': [-1, -6, 43, 51], 'camera_global_bounds': [0, 0, 41, 50]},
    {'scene_id': 17, 'scene_name': 'Crossroads_19', 'file': 'level57',
     'runtime_bounds': [-2, -5, 52, 50], 'camera_global_bounds': [0, 0, 50, 45]},
    {'scene_id': 18, 'scene_name': 'Crossroads_21', 'file': 'level58',
     'runtime_bounds': [-2, -5, 102, 34], 'camera_global_bounds': [0, 0, 100, 29]},    {'scene_id': 19, 'scene_name': 'Crossroads_11_alt', 'file': 'level50',
     'runtime_bounds': [-2, -5, 122, 37], 'camera_global_bounds': [0, 0, 120, 36]},
    {'scene_id': 20, 'scene_name': 'Crossroads_15', 'file': 'level54',
     'runtime_bounds': [-2, -5, 62, 19], 'camera_global_bounds': [0, 0, 60, 18]},
    {'scene_id': 21, 'scene_name': 'Crossroads_22', 'file': 'level59',
     'runtime_bounds': [-1, -6, 106, 36], 'camera_global_bounds': [0, 0, 105, 35]},
    {'scene_id': 22, 'scene_name': 'Crossroads_25', 'file': 'level60',
     'runtime_bounds': [-2, -5, 72, 28], 'camera_global_bounds': [0, 0, 70, 27]},
    {'scene_id': 23, 'scene_name': 'Crossroads_27', 'file': 'level61',
     'runtime_bounds': [-2, -6, 32, 73], 'camera_global_bounds': [0, 0, 30, 72]},
    {'scene_id': 24, 'scene_name': 'Crossroads_30', 'file': 'level62',
     'runtime_bounds': [-1, -5, 51, 24], 'camera_global_bounds': [0, 0, 50, 23]},
    {'scene_id': 25, 'scene_name': 'Crossroads_31', 'file': 'level63',
     'runtime_bounds': [-1, -5, 71, 24], 'camera_global_bounds': [0, 0, 69, 23]},
    {'scene_id': 26, 'scene_name': 'Crossroads_33', 'file': 'level64',
     'runtime_bounds': [-2, -5, 47, 54], 'camera_global_bounds': [0, 0, 45, 50]},
    {'scene_id': 27, 'scene_name': 'Crossroads_35', 'file': 'level65',
     'runtime_bounds': [-1, -6, 72, 76], 'camera_global_bounds': [0, 0, 70, 75]},
    {'scene_id': 28, 'scene_name': 'Crossroads_36', 'file': 'level66',
     'runtime_bounds': [-1, -5, 62, 59], 'camera_global_bounds': [0, 0, 60, 58]},
    {'scene_id': 29, 'scene_name': 'Crossroads_37', 'file': 'level67',
     'runtime_bounds': [-1, -5, 112, 31], 'camera_global_bounds': [0, 0, 110, 30]},
    {'scene_id': 30, 'scene_name': 'Crossroads_38', 'file': 'level68',
     'runtime_bounds': [-1, -5, 71, 26], 'camera_global_bounds': [0, 0, 70, 25]},
    {'scene_id': 31, 'scene_name': 'Crossroads_39', 'file': 'level69',
     'runtime_bounds': [-2, -5, 90, 26], 'camera_global_bounds': [0, 0, 88, 25]},
    {'scene_id': 32, 'scene_name': 'Crossroads_40', 'file': 'level70',
     'runtime_bounds': [-2, -5, 90, 26], 'camera_global_bounds': [0, 0, 88, 25]},
    {'scene_id': 33, 'scene_name': 'Crossroads_42', 'file': 'level71',
     'runtime_bounds': [-2, -5, 112, 26], 'camera_global_bounds': [0, 0, 110, 25]},
    {'scene_id': 34, 'scene_name': 'Crossroads_43', 'file': 'level72',
     'runtime_bounds': [-2, -5, 90, 26], 'camera_global_bounds': [0, 0, 88, 25]},
    {'scene_id': 35, 'scene_name': 'Crossroads_45', 'file': 'level73',
     'runtime_bounds': [-2, -5, 72, 51], 'camera_global_bounds': [0, 0, 70, 50]},
    {'scene_id': 36, 'scene_name': 'Crossroads_46', 'file': 'level74',
     'runtime_bounds': [-2, -5, 56, 26], 'camera_global_bounds': [0, 0, 55, 25]},
    {'scene_id': 37, 'scene_name': 'Crossroads_46b', 'file': 'level75',
     'runtime_bounds': [-1, -5, 57, 26], 'camera_global_bounds': [0, 0, 55, 25]},
    {'scene_id': 38, 'scene_name': 'Crossroads_47', 'file': 'level77',
     'runtime_bounds': [-1, -5, 49, 20], 'camera_global_bounds': [0, 0, 47, 19]},
    {'scene_id': 39, 'scene_name': 'Crossroads_48', 'file': 'level78',
     'runtime_bounds': [-2, -5, 58, 20], 'camera_global_bounds': [0, 0, 57, 19]},
    {'scene_id': 40, 'scene_name': 'Crossroads_49', 'file': 'level79',
     'runtime_bounds': [-2, -5, 32, 177], 'camera_global_bounds': [0, 0, 30, 176]},
    {'scene_id': 41, 'scene_name': 'Crossroads_49b', 'file': 'level80',
     'runtime_bounds': [-2, -5, 32, 87], 'camera_global_bounds': [0, 0, 30, 86]},
    {'scene_id': 42, 'scene_name': 'Crossroads_50', 'file': 'level81',
     'runtime_bounds': [-2, -5, 262, 61], 'camera_global_bounds': [0, 0, 260, 60]},
    {'scene_id': 43, 'scene_name': 'Crossroads_52', 'file': 'level82',
     'runtime_bounds': [-2, -5, 56, 71], 'camera_global_bounds': [0, 0, 55, 70]},
    {'scene_id': 44, 'scene_name': 'Crossroads_ShamanTemple', 'file': 'level76',
     'runtime_bounds': [-2, -5, 143, 76], 'camera_global_bounds': [0, 0, 142, 75]},
    # Sly's shop, reached through Dirtmouth's door_sly. Envelope and camera from
    # tools/cook_scene_pack.py; the 24x16 grid over it is the same six views that
    # measurement cooked, so its numbers carry over unchanged.
    #
    # This row stays last. A row inserted anywhere else renumbers the chunk ids
    # the packs, the guest tables and the save records all address by;
    # tests/test_regions.py is what guards that. Re-run hk-cook cook-music, then
    # hk-cook ambience, then host/regions.py after any change here: the first two
    # are keyed on this table (ambience checks the music provenance covers the
    # same scene list, and AMBIENCE_SCENES is indexed by scene id), so running
    # them out of order raises instead of indexing off the end. Room_shop needs
    # no new SPU audio: one SceneManager, atmos cue SurfaceInterior, channels
    # [1,3,5,6] all resident, environmentType 0.
    #
    # Growing this table can move chunks it did not add, because
    # postpack_similarity picks representatives world-wide and new textures can
    # change what an unrelated view collapses to. Admitting Room_shop did not:
    # all 693 existing chunk packs, data/room.hk and data/params.rs came back
    # byte-identical against the previous build's recorded hashes, and only
    # data/regions.json moved. Compare hashes rather than assuming either way.
    {'scene_id': 45, 'scene_name': 'Room_shop', 'file': 'level17',
     'runtime_bounds': [-1, -5, 34, 31], 'camera_global_bounds': [0, 0, 33, 30]},
    # Greenpath begins here. Thirteen unadmitted scenes sit behind an enabled
    # serialized gate from the other 46, and Fungus1_01 (level128) was the only
    # one of them in Greenpath. Its pair needs nothing the shop's door needed:
    # Crossroads_11_alt `left1` names `Fungus1_01/right1` and Fungus1_01
    # `right1` names it back, both enabled, both colliders on from frame one, no
    # `Door Control` and no runtime destination. Replaying `scene_metadata` plus
    # `world.generate`'s gate rule over the 723-region layout resolves both
    # directions: in at spawn (169.5, 9.5) as a side-1 gate landing in the new
    # chunk 707, out at spawn (0.5, 19.0) as a side-2 gate landing in the
    # existing chunk 336. No other admitted scene has a gate into Greenpath, so
    # this row adds exactly one new dangling exit, `left1` into Fungus1_01b.
    #
    # Measured by tools/cook_scene_pack.py before admission, and the 24x16 grid
    # over this envelope reproduces that run's 24 views exactly: 24 views,
    # tightest view 300 of 416 CLUT slots and 309 of 640 texture records, 4 of 5
    # pages, 205,860 of 393,216 room bytes, 167,572 resident bytes against the
    # 417,748-byte arena so the arena does not move, 482,100-byte scene bank,
    # 647 textures and 613 palettes against SCENE_TEXTURE_CAPACITY 1152, 1,842
    # draws against the world's current 3,040, decoder and packet bound PASS,
    # 51.9 s to cook. Its eight cook refusals are all classes the Crossroads
    # already refuse: seven rotated GrassCut boxes and one reveal controller.
    #
    # Two things it does not bring, recorded rather than discovered later.
    # Sixteen actor placements and none of them admitted: four Moss Walkers and
    # eight Pigeons that `walker_control` refuses as a Crawler nail response
    # variant, a Plant Trap with no Crawler FSM, and three that carry a `Walker`
    # and so do reach the Runner recognizer, which refuses two Mossman_Shakers
    # for having no single Zombie Swipe or Zombie Leap FSM and the
    # Mossman_Runner as an unverified Runner FSM variant. Unsupported actors
    # stay records and cook nothing, so the scene is walkable and empty.
    #
    # And it was silent, which was a region-wide gap rather than a scene one.
    # The SceneManager's atmos cue is `Greenpath`; the only channel it enables
    # is 7, `green_path_atmos_loop`, and the resident set at the time did not
    # carry it, so the scene cooked a zero mask and the region had no sound.
    # Channel 6 gave way to 7 for it, at no cost: both clips are 10.00 s and
    # both cooked to exactly 45,728 bytes. The set has since been raised to
    # eight channels and 7 is still in it, at 4 kHz rather than 8 now, which is
    # the one place Greenpath pays for the raise. The set itself is only ever
    # `RESIDENT_ATMOS_CHANNELS` in host/hk-cook/src/music_report.rs; the decision written above it is the
    # current one and this comment is not.
    #
    # Two figures that used to sit here were both wrong and are worth recording
    # as wrong, because they were quoted while scoping this. There was never a
    # seventh SPU voice to take: all 24 are allocated and the cook names each
    # one's owner, and what made a longer set possible was pooling ambience's
    # own six rather than finding another. And free SPU was reported as 136,704
    # bytes by a cook that counted the Focus and Runner banks above ambience as
    # headroom, when the contiguous figure was 8,032.
    {'scene_id': 46, 'scene_name': 'Fungus1_01', 'file': 'level128',
     'runtime_bounds': [-2, -5, 172, 31], 'camera_global_bounds': [0, 0, 170, 30]},
    # Greenpath's entrance corridor and the loop it opens onto: thirteen more
    # scenes, 220 views, every one of them reachable on foot from Fungus1_01.
    # Each row's envelope and camera are the ones tools/cook_scene_pack.py
    # derived, and every scene was recooked against the current cooker rather
    # than read off the packs that were on disc, which were from 16 September
    # and predate several cook changes. All thirteen cook: decoder and packet
    # bound PASS, worst view 5 of 5 pages, 373 of 416 CLUT slots (Fungus1_02),
    # 399 of 640 texture records, 249,560 of 393,216 room bytes.
    #
    # Those per-view figures are read after the scene actor bank, not before
    # it, because the bank is appended to every view of a scene once the views
    # have already been priced, and it is the one thing that can spend a view's
    # remaining CLUT slots all at once. Only Fungus1_01b has one here: its
    # Pigeons cost 16 slots, taking its tightest view from 308 to 324, and that
    # figure held while the placement count went from 11 to 13, which is the
    # per-type catalogue behaving as advertised. An actor bank is also what
    # keeps Fungus1_03 out. Free slots at each scene's tightest view, which is
    # what a new enemy family has to fit inside: Fungus1_02 43, Fungus1_19 62,
    # Fungus1_05 76, Fungus1_01b 92, Fungus1_08 107, Fungus1_30 116,
    # Fungus1_17 118, Fungus1_10 127, Fungus1_07 141, Fungus1_06 155,
    # Fungus1_15 171, Fungus1_09 198, Fungus1_14 211. For scale, the three
    # Crossroads types Fungus1_03 carries cost 115.
    #
    # The arena does not move. It is max(scene raw) + max(meta bank) + 4 and
    # both maxima are still Tutorial_01: the largest resident scene here is
    # Fungus1_10 at 174,088 against scene 0's 349,032, and the largest metadata
    # bank is Fungus1_09 at 27,396 in isolation against scene 0's 69,640.
    # Isolated banks understate the cooked one, because the pack has no
    # resolved gates to carry: Fungus1_01 measured 9,344 alone and 15,824 in
    # the world, about 1.7x, which puts Fungus1_09 near 47,000. Nothing here
    # reaches scene 0 on either term, so SCENE_ARENA_BYTES stays 418,676 and no
    # admitted scene pays for this batch. Fungus1_09 is the one to re-measure
    # first if that ever stops being true.
    #
    # Nor do the generated working-set constants grow: the widest scene bank
    # here is Fungus1_05 at 612 textures against SCENE_TEXTURE_CAPACITY 1152,
    # and the busiest view is Fungus1_08 at 671 draws against
    # SCENE_DRAW_CAPACITY 704. Per-scene VRAM peaks at 9 of 19 pages and 569 of
    # 1248 palettes (Fungus1_05).
    #
    # What stops a batch being larger is the region catalogue, not RAM.
    # `world.generate` refuses above 1024 chunks, these thirteen take the world
    # from 723 to 943, and the twenty-four Greenpath scenes that cook on the
    # plain grid would have needed 404. The bound is called a sanity bound in
    # host/regions.py and the only linked cost per view left is one byte of
    # REGION_SCENES plus four of REGION_SCENE_LOCAL, so raising it is a
    # decision someone can make on evidence; this batch does not need it.
    #
    # What stops this one is reach. Every scene here is walkable from
    # Crossroads_11_alt, and the rest of the region sits behind four doors,
    # each refused by a different clause:
    #   Fungus1_03 by the CLUT budget, but only once its actor bank is on.
    #     The bank is three Crossroads types and costs 115 slots in every view,
    #     which takes chunk 8 of its pack from 346 to 461 and chunk 3 from 305
    #     to 420, both over 416. Its views fit until then.
    #   Fungus1_11 by STATIC_PAGE_BUDGET: four of its grid views cook 6 pages.
    #   Fungus1_22 and Fungus1_31 by the draw-packet reservation, which is a
    #     fifth per-view limit and not one of the four in `over_budget`:
    #     `scenery_geometry` reserves ACTOR_RESERVE 264 of CAP 1032 and six of
    #     Fungus1_22's grid views and seven of Fungus1_31's leave less than
    #     that, the worst being Fungus1_22 [-2, 26, 22, 42] at 1018 + 264.
    # Fungus1_12, Fungus1_13, Fungus1_16_alt, Fungus1_20_v02, Fungus1_25,
    # Fungus1_26, Fungus1_29, Fungus1_34, Fungus1_35, Fungus1_36, Fungus1_37
    # and Fungus1_Slug all cook on the plain grid and wait only on those four.
    # Fungus1_23 waits on something else: its two exits both name Fungus3
    # rooms, so no Greenpath scene reaches it at all.
    {'scene_id': 47, 'scene_name': 'Fungus1_01b', 'file': 'level129',
     'runtime_bounds': [-2, -5, 47, 46], 'camera_global_bounds': [0, 0, 45, 45]},
    {'scene_id': 48, 'scene_name': 'Fungus1_02', 'file': 'level130',
     'runtime_bounds': [-2, -5, 48, 72], 'camera_global_bounds': [0, 0, 46, 71]},
    {'scene_id': 49, 'scene_name': 'Fungus1_05', 'file': 'level134',
     'runtime_bounds': [-1, -6, 33, 90], 'camera_global_bounds': [0, 0, 31, 85]},
    {'scene_id': 50, 'scene_name': 'Fungus1_06', 'file': 'level135',
     'runtime_bounds': [-2, -6, 171, 31], 'camera_global_bounds': [0, 0, 170, 30]},
    {'scene_id': 51, 'scene_name': 'Fungus1_07', 'file': 'level136',
     'runtime_bounds': [-2, -5, 72, 63], 'camera_global_bounds': [0, 0, 70, 58]},
    {'scene_id': 52, 'scene_name': 'Fungus1_08', 'file': 'level137',
     'runtime_bounds': [-2, -5, 81, 56], 'camera_global_bounds': [0, 0, 80, 55]},
    {'scene_id': 53, 'scene_name': 'Fungus1_09', 'file': 'level138',
     'runtime_bounds': [-2, -5, 252, 35], 'camera_global_bounds': [0, 0, 250, 34]},
    {'scene_id': 54, 'scene_name': 'Fungus1_10', 'file': 'level139',
     'runtime_bounds': [-2, -5, 182, 30], 'camera_global_bounds': [0, 0, 180, 25]},
    {'scene_id': 55, 'scene_name': 'Fungus1_14', 'file': 'level143',
     'runtime_bounds': [-2, -5, 101, 26], 'camera_global_bounds': [0, 0, 100, 25]},
    {'scene_id': 56, 'scene_name': 'Fungus1_15', 'file': 'level144',
     'runtime_bounds': [-1, -5, 59, 51], 'camera_global_bounds': [0, 0, 57, 50]},
    {'scene_id': 57, 'scene_name': 'Fungus1_17', 'file': 'level146',
     'runtime_bounds': [-2, -5, 82, 36], 'camera_global_bounds': [0, 0, 80, 35]},
    {'scene_id': 58, 'scene_name': 'Fungus1_19', 'file': 'level147',
     'runtime_bounds': [-2, -6, 92, 25], 'camera_global_bounds': [0, 0, 90, 24]},
    {'scene_id': 59, 'scene_name': 'Fungus1_30', 'file': 'level157',
     'runtime_bounds': [-2, -5, 102, 37], 'camera_global_bounds': [0, 0, 100, 32]},
    # The road to Hornet: Fungus1_22 (the 120-unit shaft up from Fungus1_30's
    # top1), Fungus1_21 above it and Fungus1_04, Greenpath's Hornet arena, which
    # additively loads Fungus1_04_boss on a fresh save (hornet1Defeated unset).
    # Envelopes and views are the ones tools/cook_scene_pack.py derived on
    # 2026-09-20 for each scene; the whole-world recook is the check that they
    # still fit. Fungus1_22 and Fungus1_31 were the two scenes the plain grid
    # left over the draw-packet reservation, so Fungus1_22 carries its measured
    # 32 views below. Fungus1_04's actor is the unadmitted Hornet Boss 1.
    {'scene_id': 60, 'scene_name': 'Fungus1_22', 'file': 'level150',
     'runtime_bounds': [-2, -6, 37, 125], 'camera_global_bounds': [0, 0, 36, 120]},
    {'scene_id': 61, 'scene_name': 'Fungus1_21', 'file': 'level149',
     'runtime_bounds': [-2, -6, 92, 55], 'camera_global_bounds': [0, 0, 90, 50]},
    {'scene_id': 62, 'scene_name': 'Fungus1_04', 'file': 'level132',
     'runtime_bounds': [-2, -5, 97, 51], 'camera_global_bounds': [0, 0, 95, 50]},
    # The way to Hornet from Fungus1_30 without the shaft shortcut: Fungus1_31 (its top reaches
    # Fungus1_32), then Fungus1_32 into Fungus1_21. Envelopes are tools/cook_scene_pack.py's `envelope`
    # for each scene (2026-11-01). Fungus1_32 cooks on the plain grid (16 views). Fungus1_31's grid
    # has views over the draw-packet reservation even counting only the cells a 320x240 window
    # can touch (scenery_geometry.Packets.on_screen), so it carries the 33 views that halving
    # each such view reached (the scene pack's own count).
    {'scene_id': 63, 'scene_name': 'Fungus1_31', 'file': 'level158',
     'runtime_bounds': [-1, -6, 38, 138], 'camera_global_bounds': [0, 0, 36, 133]},
    {'scene_id': 64, 'scene_name': 'Fungus1_32', 'file': 'level159',
     'runtime_bounds': [-2, -6, 83, 45], 'camera_global_bounds': [0, 0, 82, 40]},
    # The only room between Fungus1_32 (top1) and Fungus1_21 (top1) on the way to Hornet: the door table sends 32 top1
    # to its bot2 and 21 top1 to its bot1. Envelope is tools/cook_scene_pack.py's `envelope` (2026-11-03); the plain
    # grid is 16 views. Its Giant Buzzer (the Vengefly King, the optional Zote rescue) is host/vengefly_king.py's.
    {'scene_id': 65, 'scene_name': 'Fungus1_20_v02', 'file': 'level148',
     'runtime_bounds': [-1, -6, 182, 26], 'camera_global_bounds': [0, 0, 180, 25]},
    # The ruined house off Crossroads_04 (its door1, a `Door Control` door into this room's left1), where Sly is
    # found dazed. Talking to him sets PlayerData slyRescued, which is what opens Dirtmouth's door_sly into Room_shop
    # (host/sly.py, game/src/sly.rs). Envelope and camera are tools/cook_scene_pack.py's `envelope`; the plain grid is
    # four views. No actors; its one NPC is Sly.
    {'scene_id': 66, 'scene_name': 'Room_ruinhouse', 'file': 'level20',
     'runtime_bounds': [-1, -5, 31, 26], 'camera_global_bounds': [0, 0, 30, 25]},
    # Iselda's shop, behind Dirtmouth's door_mapper: a `Door Control` door under Mappers_house/open, which `Check
    # Opened` shows once openedMapperShop is set (Cornifer's `Open map Shop`, the False Knight's `Open Map Shop and
    # Journal`); host/regions.py RUNTIME_GATES. Envelope and camera are tools/cook_scene_pack.py's `envelope`
    # (2026-11-30, scene id 67): the plain grid is four views, each 3 of 5 pages, 85 of 416 CLUT slots, 86 textures
    # and about 135,400 of 393,216 room bytes before her NPC art; the pack stage was not run (it needs a full cook's
    # data/regions). Her shop is host/shops.py's `mapper_shop`, her conversation the NPC chain.
    {'scene_id': 67, 'scene_name': 'Room_mapper', 'file': 'level12',
     'runtime_bounds': [-1, -5, 36, 26], 'camera_global_bounds': [0, 0, 35, 25]},
    # The two Greenpath rooms the first part still lacked (11-30). Envelopes and cameras are tools/cook_scene_pack.py's
    # `envelope` for each scene. Fungus1_03 joins Fungus1_05 (its top1 / our bot1), Fungus1_17 (left1 / our right1) and
    # Fungus1_31 (right1 / our left1), all admitted, so all three of its gates resolve both ways. Fungus1_11 joins
    # Fungus1_19 (bot1 / our top1); its other four exits name Fungus1_29, Fungus1_34, Fungus1_37 and Fungus3_01, none
    # admitted, so they drop as `target scene not admitted`. The CLUT refusal recorded above for Fungus1_03 was measured
    # when an actor bank added 115 slots to every view; the per-view figures are in MEASURED_VIEW_LAYOUTS' note below.
    {'scene_id': 68, 'scene_name': 'Fungus1_03', 'file': 'level131',
     'runtime_bounds': [-2, -6, 82, 36], 'camera_global_bounds': [0, 0, 80, 35]},
    {'scene_id': 69, 'scene_name': 'Fungus1_11', 'file': 'level140',
     'runtime_bounds': [-2, -6, 57, 74], 'camera_global_bounds': [0, 0, 55, 69]},
    # Salubra's charm shop, behind Crossroads_04's door_charmshop: a `Door Control` door with no gate, so it opens on
    # a fresh save. Envelope and camera are tools/cook_scene_pack.py's `envelope` (2026-11-30, scene id 70; the same
    # 37x31 box as Room_mapper's grid, four views). The pack stage was not run (it needs a full cook's data/regions):
    # the first integration build measures it. Her shelf is host/shops.py's `charm_shop`, her conversation
    # host/salubra.py (game/src/salubra.rs).
    {'scene_id': 70, 'scene_name': 'Room_Charm_Shop', 'file': 'level10',
     'runtime_bounds': [-1, -5, 36, 26], 'camera_global_bounds': [0, 0, 35, 25]},
    # Greenpath's stag station, off Fungus1_22's left1 (an enabled gate both ways, no Door Control): the second station
    # a first-part player can open (its bell box takes 140 Geo, STAGWAY_GREENPATH), so a ride between it and
    # Crossroads_47 is the first-part stag travel (game/src/stag.rs). Envelope and camera are
    # tools/cook_scene_pack.py's `envelope` (2026-11-30, scene id 71); its pack stage was not run.
    {'scene_id': 71, 'scene_name': 'Fungus1_16_alt', 'file': 'level145',
     'runtime_bounds': [-1, -5, 49, 20], 'camera_global_bounds': [0, 0, 47, 19]},
    # Dirtmouth's stag station, behind Town's door_station (its left1 pairs with that door; host/regions.py RUNTIME_GATES
    # hides the door until openedTownBuilding). A first-part player reaches it by riding from Crossroads_47 (the menu's
    # Dirtmouth row has no gate) to its door_stagExit on the lower floor; its `Stag Lift` (host/lift.py, game/src/lift.rs)
    # carries the Knight to the upper floor, where the `Gate Switch` opens the `Station Door` and sets
    # openedTownBuilding (host/world_links.py `child_collider_gate`, host/world.py SWITCH_FIELDS). Its Stag stands
    # mirrored (host/npc_sources.py DRAWN). Envelope and camera are tools/cook_scene_pack.py's `envelope` (2026-12-01,
    # scene id 72): the plain grid is nine views; the pack stage was not run.
    {'scene_id': 72, 'scene_name': 'Room_Town_Stag_Station', 'file': 'level9',
     'runtime_bounds': [-1, -5, 71, 36], 'camera_global_bounds': [0, 0, 70, 35]},
    # Six more Greenpath rooms (12-01). Envelopes and cameras are tools/cook_scene_pack.py's `envelope`; view figures
    # are its view cook (the pack stage was not run: it needs a whole cook). Gates, by the pairs they name:
    #   Fungus1_12 left1 / Fungus1_13 right1 resolve both ways; Fungus1_12 right1 names Fungus1_29 left1 and Fungus1_13
    #     left1 Fungus3_22 (not admitted, dropped); Fungus1_29 (scene 80, off Fungus1_11's left1) reaches the pair.
    #     Fungus1_13 holds a Grub Bottle, a Geo chest (15/4/2), a Vessel Fragment and a lore tablet.
    #   Fungus1_25 right1 / Fungus1_04 left1 and Fungus1_25 left1 / Fungus1_26 right1 resolve both ways: the road west
    #     of Hornet's arena. Fungus1_26's door_SlugShrine (Room_Slug_Shrine, scene 86) and left1 (Fungus1_Slug, the
    #     Lake of Unn, scene 85) resolve with the rows below.
    #   Fungus1_23 (left1 Fungus3_48, right1 Fungus3_13) and Fungus1_24 (left1 Fungus3_05: the Queen's Gardens map's
    #     Cornifer and a bench) name only Queen's Gardens rooms, so every gate of theirs drops and no admitted scene
    #     reaches them.
    # Plain grid unless MEASURED_VIEW_LAYOUTS names the scene: Fungus1_12 10 views, worst 6 pages, 154 CLUT slots, 156
    # records, 68,088 room bytes past its pages, 576 packets; Fungus1_13 40 views, 11 pages, 156, 164, 66,488, 679;
    # Fungus1_25 8 views, 6, 140, 140, 58,628, 425; Fungus1_26 25 views, 12, 160, 162, 64,404, 746; Fungus1_23 21 views,
    # 9, 158, 161, 62,568, 527.
    {'scene_id': 73, 'scene_name': 'Fungus1_12', 'file': 'level141',
     'runtime_bounds': [-2, -5, 34, 68], 'camera_global_bounds': [0, 0, 32, 67]},
    {'scene_id': 74, 'scene_name': 'Fungus1_13', 'file': 'level142',
     'runtime_bounds': [-2, -5, 222, 48], 'camera_global_bounds': [0, 0, 220, 47]},
    {'scene_id': 75, 'scene_name': 'Fungus1_25', 'file': 'level153',
     'runtime_bounds': [-2, -5, 92, 26], 'camera_global_bounds': [0, 0, 90, 25]},
    {'scene_id': 76, 'scene_name': 'Fungus1_26', 'file': 'level154',
     'runtime_bounds': [-2, -5, 112, 66], 'camera_global_bounds': [0, 0, 110, 65]},
    {'scene_id': 77, 'scene_name': 'Fungus1_23', 'file': 'level151',
     'runtime_bounds': [-2, -5, 152, 31], 'camera_global_bounds': [0, 0, 150, 30]},
    {'scene_id': 78, 'scene_name': 'Fungus1_24', 'file': 'level152',
     'runtime_bounds': [-2, -5, 96, 41], 'camera_global_bounds': [0, 0, 95, 40]},
    # The last Greenpath rooms (12-01). Envelopes and cameras are tools/cook_scene_pack.py's `envelope`; every view of
    # every one of them passed the view cook on the plain 24x16 grid with no split (figures in MEASURED_VIEW_LAYOUTS'
    # note below), so none has a measured layout. Gate pairs (each spawn has ground under it, world.entry_ground_y):
    # - Fungus1_28 (Howling Cliffs side, the Baldur Shell): left2 pairs with Fungus1_20_v02's right1; left1 names
    #   Cliffs_01 (not admitted, dropped).
    # - Fungus1_29 (the Massive Moss Charger): right1 pairs with Fungus1_11's left1, left1 with Fungus1_12's right1.
    # - Fungus1_34, 35, 36 (Stone Sanctuary, the mask shard in 36): 34's left1 pairs with Fungus1_11's right1, its
    #   door1 (a `Door Control` door, entered on UP) with 35's left1, 35's right1 with 36's left1.
    # - Fungus1_37 (a bench room): left1 pairs with Fungus1_11's right2.
    # - Fungus1_Slug (Unn): right1 pairs with Fungus1_26's left1. Every acid box in it spans the room's width, so past
    #   the entry ledge the Knight needs Isma's Tear (not a first-part ability); Shape of Unn is Unn's to give.
    # - Room_Slug_Shrine (the Lake of Unn bench, Quirrel): left1 pairs with Fungus1_26's door_SlugShrine.
    {'scene_id': 79, 'scene_name': 'Fungus1_28', 'file': 'level155',
     'runtime_bounds': [-2, -5, 151, 71], 'camera_global_bounds': [0, 0, 150, 70]},
    {'scene_id': 80, 'scene_name': 'Fungus1_29', 'file': 'level156',
     'runtime_bounds': [-2, -5, 87, 35], 'camera_global_bounds': [0, 0, 85, 34]},
    {'scene_id': 81, 'scene_name': 'Fungus1_34', 'file': 'level160',
     'runtime_bounds': [-2, -5, 121, 36], 'camera_global_bounds': [0, 0, 120, 35]},
    {'scene_id': 82, 'scene_name': 'Fungus1_35', 'file': 'level161',
     'runtime_bounds': [-2, -5, 122, 38], 'camera_global_bounds': [0, 0, 120, 37]},
    {'scene_id': 83, 'scene_name': 'Fungus1_36', 'file': 'level162',
     'runtime_bounds': [-2, -5, 31, 26], 'camera_global_bounds': [0, 0, 30, 25]},
    {'scene_id': 84, 'scene_name': 'Fungus1_37', 'file': 'level163',
     'runtime_bounds': [-2, -5, 46, 26], 'camera_global_bounds': [0, 0, 45, 25]},
    {'scene_id': 85, 'scene_name': 'Fungus1_Slug', 'file': 'level164',
     'runtime_bounds': [-1, -5, 72, 111], 'camera_global_bounds': [0, 0, 70, 110]},
    {'scene_id': 86, 'scene_name': 'Room_Slug_Shrine', 'file': 'level36',
     'runtime_bounds': [-1, -5, 46, 26], 'camera_global_bounds': [0, 0, 45, 25]},
    # The first-part rooms behind doors (12-15). Envelopes and cameras are tools/cook_scene_pack.py's `envelope`; the
    # plain grid is 9, 9 and 4 views. Each room's left1 pairs with its door:
    # - Room_Ouiji (Jiji) with Town's door_jiji, behind the `Jiji Door` a Simple Key opens (game/src/jiji.rs);
    # - Room_temple (the Temple of the Black Egg, Quirrel's first meeting) with Crossroads_02's door1, open on a fresh
    #   save; its own door1 (Room_Final_Boss_Atrium) is the sealed Black Egg's and drops as `target scene not admitted`;
    # - Room_Mender_House with Crossroads_04's door_Mender_House, shut until the Mender Bug is dead (menderState).
    {'scene_id': 87, 'scene_name': 'Room_Ouiji', 'file': 'level28',
     'runtime_bounds': [-1, -5, 51, 41], 'camera_global_bounds': [0, 0, 50, 40]},
    {'scene_id': 88, 'scene_name': 'Room_temple', 'file': 'level19',
     'runtime_bounds': [-1, -5, 71, 36], 'camera_global_bounds': [0, 0, 70, 35]},
    {'scene_id': 89, 'scene_name': 'Room_Mender_House', 'file': 'level11',
     'runtime_bounds': [-1, -5, 36, 26], 'camera_global_bounds': [0, 0, 35, 25]},
)
SCENE_COUNT = len(SCENE_TABLE)
SCENE_FILES = tuple(scene['file'] for scene in SCENE_TABLE)
SCENERY_MAX_AXIS = 48  # hashed into the region cook key; neither scenery nor the Great Door (DOOR_MAX_AXIS) uses it
# Scenery is cooked ONE texture per (sprite, renderer alpha) per scene, sampled at the
# largest size any instance in the scene projects to, never above the sprite's own
# pixels and never above this long-axis cap. The 48-pixel cap was chosen for four
# resident 5-page banks; scene-gate residency gives a scene the 19 static pages
# pack_scenes.MAX_PAGES admits, and one texture per sprite (instead of one per
# instance size) is what makes full resolution fit. Measured (hk-texmem 2026-09-23):
# at 252 every scene fits 19 pages except Tutorial_01 and Town, whose caps below are
# the largest that fit; tools in hk-texmem/out/scenery_inventory.json list per scene.
SCENERY_TEXEL_CAP = 252
# Crossroads_50 and Fungus1_10 stay at today's 48: at full resolution their
# views need more scenery packets than a view holds (region 604: 817 + 264 >
# 1,032), and a 128 cap does not fit either (hk-seamless, 2026-09-23).
# Scenes whose cook draws a Toll Machine's art (host/world_links.py `toll_art`). world_links.py is not one of the files a
# region's reuse key hashes, so a scene that gains art through it says so here: the spec of each of its regions carries
# `toll_art`, which changes their keys and recooks them, and no other scene's. tests/test_toll_art.py checks that every scene
# with a Toll Machine is listed.
TOLL_ART = frozenset({'Fungus1_31'})
SCENERY_SCENE_CAPS = {'Tutorial_01': 96, 'Town': 160, 'Crossroads_50': 48, 'Fungus1_10': 48}
# A view's static pages live in the scene's VRAM atlas, not in any RAM arena, so a
# view may use as many as the scene can (pack_scenes.MAX_PAGES); the scene bank
# enforces the real ceiling. ROOM_BYTE_BUDGET below counts a view's bytes without
# its pages for the same reason (see regions.over_budget).
STATIC_PAGE_BUDGET = 19
TEXTURE_BUDGET = 416  # Four disjoint CLUT banks; see hk-cache::residency.
ROOM_BYTE_BUDGET = 384 * 1024
REGION_LAYOUT = (
    (0, (15, -5, 62, 25)),
    (0, (48, 11, 72, 27)),
    (0, (0, -5, 24, 11)),
    (0, (48, -5, 72, 11)),
    (0, (72, -5, 96, 11)),
    (0, (96, -5, 120, 11)),
    (0, (120, -5, 144, 11)),
    (0, (144, -5, 168, 11)),
    (0, (168, -5, 192, 11)),
    (0, (192, -5, 210, 11)),
    (0, (0, 11, 24, 27)),
    (0, (24, 11, 48, 27)),
    (0, (72, 11, 84.0, 27)),
    (0, (84.0, 11, 96, 27)),
    (0, (96, 11, 108.0, 27)),
    (0, (108.0, 11, 120, 19.0)),
    (0, (108.0, 19.0, 120, 27)),
    (0, (120, 11, 132.0, 19.0)),
    (0, (120, 19.0, 132.0, 27)),
    (0, (132.0, 11, 144, 19.0)),
    (0, (132.0, 19.0, 144, 27)),
    (0, (144, 11, 156.0, 27)),
    (0, (156.0, 11, 168, 27)),
    (0, (168, 11, 192, 27)),
    (0, (192, 11, 210, 27)),
    (0, (0, 27, 24, 43)),
    (0, (24, 27, 48, 43)),
    (0, (48, 27, 72, 43)),
    (0, (72, 27, 84.0, 43)),
    (0, (84.0, 27, 96, 43)),
    (0, (96, 27, 108.0, 43)),
    (0, (108.0, 27, 120, 43)),
    (0, (120, 27, 132.0, 35.0)),
    (0, (120, 35.0, 132.0, 43)),
    (0, (132.0, 27, 144, 35.0)),
    (0, (132.0, 35.0, 144, 43)),
    (0, (144, 27, 156.0, 35.0)),
    (0, (144, 35.0, 156.0, 43)),
    (0, (156.0, 27, 168, 43)),
    (0, (168, 27, 192, 43)),
    (0, (192, 27, 210, 43)),
    (0, (0, 43, 24, 59)),
    (0, (24, 43, 48, 59)),
    (0, (48, 43, 60.0, 59)),
    (0, (60.0, 43, 72, 51.0)),
    (0, (60.0, 51.0, 72, 59)),
    (0, (72, 43, 84.0, 59)),
    (0, (84.0, 43, 96, 59)),
    (0, (96, 43, 108.0, 51.0)),
    (0, (96, 51.0, 108.0, 59)),
    (0, (108.0, 43, 120, 51.0)),
    (0, (108.0, 51.0, 120, 59)),
    (0, (120, 43, 132.0, 51.0)),
    (0, (120, 51.0, 132.0, 59)),
    (0, (132.0, 43, 144, 59)),
    (0, (144, 43, 156.0, 59)),
    (0, (156.0, 43, 168, 59)),
    (0, (168, 43, 192, 59)),
    (0, (192, 43, 210, 59)),
    (0, (0, 59, 24, 75)),
    (0, (24, 59, 48, 75)),
    (0, (48, 59, 72, 75)),
    (0, (72, 59, 96, 75)),
    (0, (96, 59, 120, 75)),
    (0, (120, 59, 144, 75)),
    (0, (144, 59, 168, 75)),
    (0, (168, 59, 192, 75)),
    (0, (192, 59, 210, 75)),
    (0, (0, 75, 24, 91)),
    (0, (24, 75, 48, 91)),
    (0, (48, 75, 72, 91)),
    (0, (72, 75, 96, 91)),
    (0, (96, 75, 120, 91)),
    (0, (120, 75, 144, 91)),
    (0, (144, 75, 168, 91)),
    (0, (168, 75, 192, 91)),
    (0, (192, 75, 210, 91)),
    (0, (0, 91, 24, 100)),
    (0, (24, 91, 48, 100)),
    (0, (48, 91, 72, 100)),
    (0, (72, 91, 96, 100)),
    (0, (96, 91, 120, 100)),
    (0, (120, 91, 144, 100)),
    (0, (144, 91, 168, 100)),
    (0, (168, 91, 192, 100)),
    (0, (192, 91, 210, 100)),
    (1, (0, -5, 24, 11)),
    (1, (24, -5, 48, 11)),
    (1, (0, 11, 24, 27)),
    (1, (24, 11, 48, 27)),
    (1, (0, 27, 24, 43)),
    (1, (24, 27, 48, 43)),
    (1, (0, 43, 24, 59)),
    (1, (24, 43, 48, 59)),
    (1, (0, 59, 24, 75)),
    (1, (24, 59, 48, 75)),
    (1, (0, 75, 24, 76)),
    (1, (24, 75, 48, 76)),
)

# These measured views cover the rest of Town without changing the original
# first 98 chunk IDs. Cameras describe extraction coverage, not source lock FSMs.
# Lower camera tops reach activation top+2 so descending the entrance hill
# crosses into these views continuously with the fixed player camera offset.
def grid_layout(runtime_bounds, step=(24, 16)):
    """The measured 24x16 view stepping over a scene's runtime envelope."""
    left, bottom, right, top = runtime_bounds
    return tuple([x, y, min(x + step[0], right), min(y + step[1], top)]
                 for y in range(bottom, top, step[1]) for x in range(left, right, step[0]))
# Two scenes the 24x16 grid cannot hold, at the layout the cook chose instead.
#
# STATIC_PAGE_BUDGET is 5, and pages are what these two reach first. Six of
# Fungus1_02's fifteen grid views and one of Fungus1_19's eight cook 6 pages;
# CLUT slots, texture records and room bytes all still have room, and so does
# the draw-packet reservation that refuses Fungus1_22 and Fungus1_31.
#
# The 6 is not the conservative pre-similarity reading that
# tools/cook_scene_pack.py splits on: cooking the plain grid with that gate
# removed still ends at `Similarity result exceeds runtime budget in region8:
# 6pages/396textures/363cluts/281308bytes`, which is the postpass refusing its
# own output. So the grid is not a measurement that carries over for these two,
# and nothing about them would have been learned by admitting them and watching
# a whole-world recook fail twelve minutes in.
#
# What is recorded here is the layout `cook_scene` reached by halving an
# over-budget view along its longer axis and recooking, verbatim, for the two
# scenes in this batch that needed it. Both cover their envelope exactly, with
# no hole and no overlap, which is what `tests/test_regions.py` checks of every
# scene; both cook at 5 pages or fewer per view; and both are pinned by
# `test_greenpath_records_the_two_layouts_the_grid_could_not_hold` so a later
# cooker that would choose different boxes is caught here rather than trusted.
#
# Fungus1_02 costs 21 views where the grid wanted 15 and Fungus1_19 9 where it
# wanted 8. Both earn it by being doors rather than rooms: Fungus1_02 is the
# only way out of Fungus1_01b and so the only way into the region at all, and
# Fungus1_19 is the only admitted way through to Fungus1_10, Fungus1_30,
# Fungus1_05 and Fungus1_14, since the other route runs through Fungus1_03.
MEASURED_VIEW_LAYOUTS = {
    'Fungus1_02': ((-2, -5, 22, 11), (22, -5, 46, 11), (46, -5, 48, 11),
                   (-2, 11, 22, 27), (22, 11, 46, 27), (46, 11, 48, 27),
                   (-2, 27, 10, 43), (10, 27, 22, 35), (10, 35, 22, 43),
                   (22, 27, 34, 35), (22, 35, 34, 43), (34, 27, 46, 43), (46, 27, 48, 43),
                   (-2, 43, 10, 59), (10, 43, 22, 51), (10, 51, 22, 59),
                   (22, 43, 46, 59), (46, 43, 48, 59),
                   (-2, 59, 22, 72), (22, 59, 46, 72), (46, 59, 48, 72)),
    'Fungus1_19': ((-2, -6, 22, 10), (22, -6, 46, 10), (46, -6, 58, 10),
                   (58, -6, 70, 10), (70, -6, 92, 10),
                   (-2, 10, 22, 25), (22, 10, 46, 25), (46, 10, 70, 25), (70, 10, 92, 25)),
    'Fungus1_22': ((-2, -6, 22, 10), (22, -6, 37, 10), (-2, 10, 10, 26), (10, 10, 22, 18), (10, 18, 16, 26),
                   (16, 18, 22, 26), (22, 10, 37, 18), (22, 18, 37, 26), (-2, 26, 10, 42), (10, 26, 16, 34),
                   (16, 26, 22, 30), (16, 30, 22, 34), (10, 34, 16, 42), (16, 34, 22, 42), (22, 26, 37, 34),
                   (22, 34, 37, 42), (-2, 42, 10, 58), (10, 42, 22, 50), (10, 50, 22, 58), (22, 42, 37, 58),
                   (-2, 58, 10, 74), (10, 58, 22, 66), (10, 66, 22, 74), (22, 58, 37, 74), (-2, 74, 22, 90),
                   (22, 74, 37, 90), (-2, 90, 22, 106), (22, 90, 37, 106), (-2, 106, 22, 122),
                   (22, 106, 37, 122), (-2, 122, 22, 125), (22, 122, 37, 125)),
    'Fungus1_21': ((-2, -6, 22, 10), (22, -6, 46, 10), (46, -6, 70, 10), (70, -6, 92, 10), (-2, 10, 22, 26),
                   (22, 10, 46, 26), (46, 10, 58, 26), (58, 10, 70, 26), (70, 10, 92, 26), (-2, 26, 22, 42),
                   (22, 26, 46, 42), (46, 26, 70, 42), (70, 26, 92, 42), (-2, 42, 22, 55), (22, 42, 46, 55),
                   (46, 42, 70, 55), (70, 42, 92, 55)),
    'Fungus1_04': ((-2, -5, 22, 11), (22, -5, 46, 11), (46, -5, 70, 11), (70, -5, 94, 11), (94, -5, 97, 11),
                   (-2, 11, 22, 27), (22, 11, 34, 27), (34, 11, 46, 27), (46, 11, 70, 27), (70, 11, 94, 27),
                   (94, 11, 97, 27), (-2, 27, 22, 43), (22, 27, 46, 43), (46, 27, 70, 43), (70, 27, 94, 43),
                   (94, 27, 97, 43), (-2, 43, 22, 51), (22, 43, 46, 51), (46, 43, 70, 51), (70, 43, 94, 51),
                   (94, 43, 97, 51)),
    'Fungus1_31': ((-1, -6, 23, 10), (23, -6, 38, 10), (-1, 10, 11, 26), (11, 10, 23, 18), (11, 18, 23, 26),
                   (23, 10, 38, 26), (-1, 26, 11, 42), (11, 26, 23, 34), (11, 34, 17, 42), (17, 34, 23, 42),
                   (23, 26, 38, 42), (-1, 42, 11, 58), (11, 42, 23, 50), (11, 50, 23, 58), (23, 42, 38, 58),
                   (-1, 58, 11, 74), (11, 58, 23, 66), (11, 66, 23, 74), (23, 58, 38, 74), (-1, 74, 11, 90),
                   (11, 74, 23, 82), (11, 82, 23, 90), (23, 74, 38, 90), (-1, 90, 11, 106), (11, 90, 23, 98),
                   (11, 98, 23, 106), (23, 90, 38, 106), (-1, 106, 11, 122), (11, 106, 23, 114),
                   (11, 114, 23, 122), (23, 106, 38, 122), (-1, 122, 23, 138), (23, 122, 38, 138)),
    # Measured 11-30 by tools/cook_scene_pack.py's view cook (the pack stage needs a whole cook's data/regions and was
    # not run): the 24x16 grid's [22, 10, 46, 26] is over the draw-packet reservation and halves into the two 12-wide
    # boxes below. 13 views; worst view 10 of 19 pages, 190 of 416 CLUT slots, 200 texture records, 75,952 room bytes
    # past its pages. Fungus1_11 keeps the plain grid: 15 views, worst 11 pages, 188 CLUT slots, 195 records, 75,380
    # room bytes. No actor bank is configured for either (host/actor_banks.json), so the 115-slot bank that once kept
    # Fungus1_03 out is not appended.
    'Fungus1_03': ((-2, -6, 22, 10), (22, -6, 46, 10), (46, -6, 70, 10), (70, -6, 82, 10),
                   (-2, 10, 22, 26), (22, 10, 34, 26), (34, 10, 46, 26), (46, 10, 70, 26), (70, 10, 82, 26),
                   (-2, 26, 22, 36), (22, 26, 46, 36), (46, 26, 70, 36), (70, 26, 82, 36)),
    # Measured 12-01 by the same view cook: three of Fungus1_24's grid views, [-2, 11, 22, 27], [10, 11, 22, 27] (the
    # first's second half) and [22, 11, 46, 27], are over the draw-packet reservation and halve as below. 18 views;
    # worst 8 pages, 176 CLUT slots, 179 records, 75,208 room bytes past its pages, 752 packets.
    'Fungus1_24': ((-2, -5, 22, 11), (22, -5, 46, 11), (46, -5, 70, 11), (70, -5, 94, 11), (94, -5, 96, 11),
                   (-2, 11, 10, 27), (10, 11, 22, 19), (10, 19, 22, 27), (22, 11, 34, 27), (34, 11, 46, 27),
                   (46, 11, 70, 27), (70, 11, 94, 27), (94, 11, 96, 27),
                   (-2, 27, 22, 41), (22, 27, 46, 41), (46, 27, 70, 41), (70, 27, 94, 41), (94, 27, 96, 41)),
    # The last Greenpath rooms (scene ids 79 to 86), measured 12-01 by tools/cook_scene_pack.py's view cook (the pack
    # stage needs a whole cook's data/regions and was not run): every view of the plain grid passed the draw-packet
    # reservation and the view budget with no split, so none is listed here. Worst view per scene (views; pages of
    # 19; CLUT slots of 416; texture records; room bytes past its pages): Fungus1_28 35, 12, 147, 151, 67,136;
    # Fungus1_29 12, 6, 154, 156, 67,968; Fungus1_34 18, 4, 112, 114, 47,876; Fungus1_35 18, 4, 109, 111, 56,776;
    # Fungus1_36 4, 5, 128, 130, 47,504; Fungus1_37 4, 4, 126, 132, 48,460; Fungus1_Slug 32, 5, 113, 119, 59,568;
    # Room_Slug_Shrine 4, 3, 105, 108, 42,032. No actor bank is configured for any of them.
}
# Scenes after the two hand-tuned ones use the grid over their catalog envelope.
GRID_SCENE_LAYOUTS = {scene['scene_id']: MEASURED_VIEW_LAYOUTS.get(scene['scene_name'])
                      or grid_layout(scene['runtime_bounds']) for scene in SCENE_TABLE[2:]}
# The PS1 camera centre clamps 10.8 in from a scene's sides (its narrower view
# stops on the wall the original's does), so King's Pass and Town cook their
# left views from x 10. Town's reaches down to 8 because the original's does: its Well
# lock holds the camera at y 10.4, the Graveyard's at 12 and Town (1) leaves it
# the scene's own 8.3 (CameraController, hk-camera), so the lower views cook
# scenery for that viewpoint rather than vanish at the bottom of the screen.
TOWN_EXTENSION_LAYOUT = (
    ((48, -5, 96, 40), (40, 8, 96, 42)),
    ((96, -5, 168, 40), (96, 8, 168, 42)),
    ((168, -5, 216, 40), (168, 8, 216, 42)),
    ((216, -5, 270, 40), (216, 8, 258, 42)),
    ((216, 40, 270, 76), (216, 32, 258, 68)),
    ((48, 40, 96, 76), (48, 32, 96, 68)),
    ((96, 40, 168, 76), (96, 32, 168, 68)),
    ((168, 40, 216, 76), (168, 32, 216, 68)),
)
