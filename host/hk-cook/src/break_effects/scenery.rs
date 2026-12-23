//! A scene's own particle systems that are not a Breakable's or a set piece's: the enemy death
//! puff, the leaves a nail cut throws from grass, and the looping systems of its scenery (motes,
//! swarms of bugs, Dirtmouth's lamp flies, the lake's steam and bubbles, falling rubble). Cooked
//! through the same reader as every other effect (`part_emitter_ext`), as emitters of owners the
//! guest raises (game/src/break_effects.rs `raise_ambient`, world.rs), optional in each scene's art
//! budget like the set pieces: a scene without room goes without, and the report says so.
//!
//! King's Pass (level6) keeps its grass and death puff on the bank host/particles.py cooks; every
//! other scene gets them here.
//!
//! Source ids (installed Windows build): the death puff is every `EnemyDeathEffects`'
//! `deathPuffMedPrefab`, resources.assets:6520 (all 27 families of the admitted scenes use it; the
//! `effectOrigin` offsets run from -0.5 to 0.2, -2 for the big ones, and the puff is raised at the
//! Crawler's -0.2 as on the King's Pass bank). A `GrassCut`'s `particles` is the scene's own system
//! (`Green Grass A`, `White Grass A`, `break rag particle`).

use super::*;

/// `deathPuffMedPrefab`, raised where an enemy dies (guest world.rs `enemy_death_particles`).
pub const DEATH_PUFF_OWNER: i64 = fx::FX_OWNER | 0x60;
/// The scene's grass leaves, raised at the tuft a nail cuts.
pub const GRASS_OWNER: i64 = fx::FX_OWNER | 0x61;
/// A looping scenery system is owner `AMBIENT_OWNER | n`; the emitter's `angle_offset` holds the
/// period in ticks the guest raises it at (the field is the nail's facing offset for a Breakable's
/// emitters and unused for an owner of `FX_OWNER` and above).
pub const AMBIENT_OWNER: i64 = 0xE000;
/// Particles a scene's looping systems keep alive between them when the camera sees all of them.
/// The pool has 224 slots that breaks and set pieces share; a scene authored for more is thinned
/// (each system keeps its share; the report names the factor).
const AMBIENT_LIVE: f64 = 64.0;
/// Looping systems a scene may cook (the emitter table holds 128 for everything).
const AMBIENT_MAX: usize = 24;
/// The scene whose grass and death puff host/particles.py cooks.
const LEGACY_FILE: &str = "level6";

/// Hierarchy roots whose looping systems are the scene's own scenery. Anything else that loops is
/// an actor's, an NPC's or a prop's (a Mossman's gas, a worm's dust, a dream-nail hint, a torch's
/// flame, a soul totem's motes) and is reported, not cooked: it would need its owner's state.
const SCENERY_ROOTS: [&str; 18] = [
    "_Scenery",
    "_Effects",
    "water_components",
    "waterways_water_components",
    "Uninfected Parent",
    "UnInfected Parent",
    "UnInfected_Parent",
    "Noninfected Parent",
    "non_infected_event",
    "infected_crossroads_particles",
    "room_particle_set",
    "shaman_particles",
    "light_beam",
    "light_beam_particles",
    "rubble_systems",
    "fog_canyon_particles",
    "wispy smoke object",
    "Fungus_Steam",
];

fn scenery_root(name: &str) -> bool {
    SCENERY_ROOTS.iter().any(|r| name == *r || name.starts_with(&format!("{r} ")))
}

/// A texture-sheet animation restacked as one column, frame 0 at the bottom (the cook's cell 0).
pub(super) fn strip(source: &Source, e: &Emitter, grid: &(i64, i64, Vec<i64>)) -> Result<(String, Arc<Image>)> {
    let (tx, ty, frames) = grid;
    let key = format!("{}:sheet:{tx}x{ty}:{frames:?}", e.texture_id);
    let im = hk_unity::texture::texture_image(source, &e.texture, true)
        .map_err(|x| x.to_string())?
        .to_rgba();
    let (w, h) = (im.width / *tx as usize, im.height / *ty as usize);
    let n = frames.len();
    let mut out = Image::new(Mode::Rgba, w, h * n);
    for (k, &frame) in frames.iter().enumerate() {
        let (col, row) = ((frame % tx) as usize, (frame / tx) as usize);
        let cell = im.crop_int((col * w) as i64, (row * h) as i64, ((col + 1) * w) as i64, ((row + 1) * h) as i64);
        out.paste(&cell, 0, ((n - 1 - k) * h) as i64, None);
    }
    Ok((key, Arc::new(out)))
}

/// One cooked system as a row of `owner` in `scene`, its art (restacked when it animates) and its
/// record. `shift` moves its origin (an effect cooked at its anchor); `period` goes in `angle_offset`.
#[allow(clippy::too_many_arguments)]
fn push(
    source: &Source,
    c: &mut Collected,
    scene: i64,
    owner: i64,
    e: &Emitter,
    ext: &Ext,
    shift: Option<[f64; 3]>,
    period: i64,
    what: &str,
) -> Result<()> {
    let mut e = e.clone();
    if let Some(at) = shift {
        for r in 0..3 {
            e.matrix[r][3] = at[r];
        }
    }
    if let Some(grid) = &ext.grid {
        let (key, image) = strip(source, &e, grid)?;
        e.style.texture = key.clone();
        if !c.synthetic.iter().any(|t| t.0 == key) {
            c.synthetic.push((key, image));
        }
    } else {
        c.texture(&e.texture_id, &e.texture);
    }
    let style = c.style_index(e.style.clone());
    let (origin, basis) = placement(&e.matrix)?;
    c.emitters.push(EmitterRow {
        scene,
        owner,
        source: e.system.path_id(),
        style,
        angle_offset: period,
        origin,
        basis,
    });
    c.records.push(Json::Obj(vec![
        ("owner".into(), Json::Str(format!("scenery {owner:#x}"))),
        ("name".into(), Json::Str(what.into())),
        ("part".into(), Json::Str(e.part.clone().unwrap_or_default())),
        ("system".into(), Json::Str(e.system.sid())),
        ("texture".into(), Json::Str(e.texture_id.clone())),
        ("shader".into(), Json::Str(e.shader.clone())),
        ("scaling_mode".into(), Json::Int(e.scaling_mode)),
        ("ps_sha256".into(), Json::Str(e.ps_sha256.clone())),
        ("period_ticks".into(), Json::Int(period)),
        (
            "approximations".into(),
            Json::List(ext.notes.iter().map(|n| Json::Str(n.clone())).collect()),
        ),
    ]));
    Ok(())
}

fn refuse(c: &mut Collected, scene: i64, what: &str, part: String, reason: String) {
    c.ignored.push(ignore(
        Json::Str(format!("scenery scene {scene} {what}")),
        Json::Str(part),
        reason,
    ));
}

/// `deathPuffMedPrefab` read once.
fn death_puff(source: &Source, gravity: f64) -> Result<Vec<(Emitter, Ext)>> {
    let f = source.file("resources.assets").map_err(|e| e.to_string())?;
    let prefab = source.object(&f, 6520).map_err(|e| e.to_string())?;
    let view = PrefabView::new(source, prefab.file.clone(), prefab.path_id(), [0.0; 3], Some([0.0; 3]))?;
    let mut out = Vec::new();
    for gid in view.subtree()? {
        let mut x = Ext::default();
        if let Found::Emitter(mut e) =
            part_emitter_ext(source, &view, gid, gravity, true, true, None, false, false, Some(&mut x))?
        {
            e.part = Some(format!("resources.assets:{gid}"));
            out.push((*e, x));
        }
    }
    if out.is_empty() {
        return err("death puff has no particle system");
    }
    Ok(out)
}

fn int_at(v: &Value, path: &[&str]) -> Option<i64> {
    let mut v = v;
    for k in path {
        v = v.get(k)?;
    }
    v.int()
}

/// Every admitted scene's death puff, grass leaves and looping scenery, after everything else (so
/// the other styles keep their numbers), in that order of priority for the art budget.
pub fn collect(
    source: &Source,
    scenes: &[(i64, String)],
    gravity: f64,
    c: &mut Collected,
) -> Result<()> {
    let puff = death_puff(source, gravity)?;
    let mut opened = Vec::new();
    for (scene, file) in scenes {
        opened.push((*scene, file.clone(), Scene::new(source, file).map_err(|e| e.to_string())?));
    }
    for (scene, file, sc) in &opened {
        let enemies = sc
            .objects
            .iter()
            .filter(|o| o.typename.starts_with("EnemyDeathEffects"))
            .any(|o| int_at(&o.tree, &["m_GameObject", "m_PathID"]).is_some_and(|g| sc.active(g)));
        if enemies && file != LEGACY_FILE {
            for (e, x) in &puff {
                push(source, c, *scene, DEATH_PUFF_OWNER, e, x, Some([0.0, -0.2, 0.0]), 0, "Enemy death puff")?;
            }
        }
    }
    for (scene, file, sc) in &opened {
        if file == LEGACY_FILE {
            continue;
        }
        collect_grass(source, sc, *scene, gravity, c)?;
    }
    for (scene, _, sc) in &opened {
        collect_ambient(source, sc, *scene, gravity, c)?;
    }
    Ok(())
}

/// The cut grass's leaves: one family a scene (the guest raises one owner at the tuft), cooked from
/// its first tuft and raised at each tuft's centre.
fn collect_grass(source: &Source, sc: &Scene, scene: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    // A scene without `GrassCut` tufts takes the leaves of Dirtmouth's grass (`TownGrass.debris`) or of the
    // hanging vines (`GrassSpriteBehaviour.deathParticles`), whose cut raises the same owner (host/soft_grass.py).
    let kind = ["GrassCut", "TownGrass", "GrassSpriteBehaviour"]
        .into_iter()
        .find(|k| sc.objects.iter().any(|o| o.typename == *k));
    let mut families: Vec<(String, i64, usize)> = Vec::new();
    for o in sc.objects.iter().filter(|o| Some(o.typename.as_str()) == kind) {
        let Some(g) = int_at(&o.tree, &["m_GameObject", "m_PathID"]) else { continue };
        if !sc.active(g) || !o.tree.get("m_Enabled").is_some_and(Value::truthy) {
            continue;
        }
        let leaves = o
            .tree
            .get("particles")
            .or_else(|| o.tree.get("deathParticles"))
            .or_else(|| o.tree.get("debris").and_then(Value::list).and_then(|d| d.first()));
        let Some(p) = leaves.filter(|p| int_at(p, &["m_PathID"]).unwrap_or(0) != 0) else {
            continue;
        };
        let obj = sc.deref(p).map_err(|e| e.to_string())?;
        let name = source
            .read(&obj)
            .ok()
            .and_then(|t| t.get("m_Name").and_then(Value::str))
            .unwrap_or_default();
        match families.iter_mut().find(|f| f.0 == name) {
            Some(f) => f.2 += 1,
            None => families.push((name, obj.path_id(), 1)),
        }
    }
    families.sort_by(|a, b| b.2.cmp(&a.2));
    for (k, (name, gid, count)) in families.iter().enumerate() {
        if k > 0 {
            refuse(c, scene, "grass", name.clone(), format!(
                "second grass family in the scene ({count} tufts): the guest raises one grass owner a scene"
            ));
            continue;
        }
        let mut x = Ext::default();
        match part_emitter_ext(source, sc, *gid, gravity, true, true, None, false, false, Some(&mut x)) {
            Ok(Found::Emitter(e)) => {
                x.notes.push(format!("{count} tufts share their first one's emitter, raised at each tuft's centre"));
                let z = e.matrix[2][3];
                push(source, c, scene, GRASS_OWNER, &e, &x, Some([0.0, 0.0, z]), 0, &format!("{name} (grass cut)"))?;
            }
            Ok(_) => refuse(c, scene, "grass", name.clone(), "grass particles are no particle system".into()),
            Err(error) => refuse(c, scene, "grass", name.clone(), format!("unsupported grass particle: {error}")),
        }
    }
    Ok(())
}

/// The scene's looping systems that play on awake under its scenery, each raised every period
/// while the camera is near it, thinned together to `AMBIENT_LIVE` live particles.
fn collect_ambient(source: &Source, sc: &Scene, scene: i64, gravity: f64, c: &mut Collected) -> Result<()> {
    let mut found: Vec<(Emitter, Ext, String, f64)> = Vec::new();
    for o in sc.objects.iter().filter(|o| o.typename == "ParticleSystem") {
        let Some(g) = int_at(&o.tree, &["m_GameObject", "m_PathID"]) else { continue };
        if !sc.active(g)
            || !o.tree.get("looping").is_some_and(Value::truthy)
            || !o.tree.get("playOnAwake").is_some_and(Value::truthy)
        {
            continue;
        }
        let name_of = |gid: i64| {
            sc.go(gid).and_then(|go| go.get("m_Name").and_then(Value::str)).unwrap_or_default()
        };
        let name = name_of(g);
        let chain = sc.ancestor_gos(g);
        let root = chain.last().map_or(name.clone(), |&r| name_of(r));
        let part = format!("{} {name} (under {root})", sc.sid(g));
        if !scenery_root(&root) && !scenery_root(&name) {
            refuse(c, scene, "loop", part, format!("belongs to {root}: an actor's, NPC's or prop's own system"));
            continue;
        }
        if found.len() >= AMBIENT_MAX {
            refuse(c, scene, "loop", part, format!("more than {AMBIENT_MAX} looping systems in the scene"));
            continue;
        }
        let mut x = Ext::default();
        match part_emitter_ext(source, sc, g, gravity, true, true, None, false, true, Some(&mut x)) {
            Ok(Found::Emitter(e)) => {
                let tree = source.read(&e.system).map_err(|x| x.to_string())?;
                let maxp = int_at(&tree, &["InitialModule", "maxNumParticles"]).unwrap_or(1000) as f64;
                let rate = e.style.rate as f64 / 65536.0;
                let life = (e.style.life[0] + e.style.life[1]) as f64 / 120.0;
                found.push((*e, x, part, maxp.min(rate * life).max(0.5)));
            }
            Ok(_) => refuse(c, scene, "loop", part, "emits nothing".into()),
            Err(error) => refuse(c, scene, "loop", part, format!("unsupported looping system: {error}")),
        }
    }
    let total: f64 = found.iter().map(|f| f.3).sum();
    let thin = if total > AMBIENT_LIVE { AMBIENT_LIVE / total } else { 1.0 };
    for (n, (mut e, mut x, part, alive)) in found.into_iter().enumerate() {
        let life = (e.style.life[0] + e.style.life[1]) as f64 / 120.0;
        // Raised every `period` with `count` released over it: the authored rate, or what keeps this
        // system's share of the live budget.
        let rate = (alive * thin / life).min(e.style.rate as f64 / 65536.0);
        let count = (rate.round() as i64).clamp(1, 16);
        let period = ((count as f64 / rate * 60.0).round() as i64).clamp(1, 30000);
        if thin < 1.0 {
            x.notes.push(format!("thinned to {:.0}% with the scene's other loops ({total:.0} live authored)", thin * 100.0));
        }
        e.style.count = count;
        e.style.rate = q(count as f64 * 60.0 / period as f64)?;
        push(source, c, scene, AMBIENT_OWNER | n as i64, &e, &x, None, period, &part)?;
    }
    Ok(())
}
