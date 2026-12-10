//! Block looks resolved from a jar made here, with models and textures of our own in the
//! game's layout (no Mojang file is copied): the facts checked are the game's rules for turning
//! models, matching blockstates and folding parents.

use std::io::{Cursor, Write};

use hata_mc::{Assets, BlockLook, SIDES, frame};

/// A jar holding these files.
fn jar(files: &[(&str, Vec<u8>)]) -> Assets {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (path, bytes) in files {
        zip.start_file(*path, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    Assets::from_reader(Cursor::new(bytes)).unwrap()
}

fn text(path: &str, json: &str) -> (String, Vec<u8>) {
    (path.to_owned(), json.as_bytes().to_vec())
}

/// A box model: one full element whose faces show `#top`, `#bottom` and `#side`.
const BOX: &str = r##"{"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{
    "up":{"texture":"#top"},"down":{"texture":"#bottom"},
    "north":{"texture":"#side"},"south":{"texture":"#side"},
    "west":{"texture":"#side"},"east":{"texture":"#side"}}}]}"##;

fn files(extra: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    let mut all = vec![
        text("assets/minecraft/models/block/box.json", BOX),
        text(
            "assets/minecraft/models/block/pole.json",
            r##"{"parent":"block/box","textures":{"top":"#end","bottom":"#end"}}"##,
        ),
        text(
            "assets/minecraft/models/block/test_log.json",
            r#"{"parent":"minecraft:block/pole","textures":{"end":"block/log_end","side":"block/log_bark"}}"#,
        ),
        text(
            "assets/minecraft/blockstates/test_log.json",
            r#"{"variants":{"axis=y":{"model":"block/test_log"},
                "axis=x":{"model":"block/test_log","x":90,"y":90},
                "axis=z":{"model":"block/test_log","x":90}}}"#,
        ),
    ];
    all.extend_from_slice(extra);
    all
}

fn assets(extra: &[(String, Vec<u8>)]) -> Assets {
    let all = files(extra);
    let refs: Vec<(&str, Vec<u8>)> = all.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
    jar(&refs)
}

fn side(look: &BlockLook, name: &str) -> hata_mc::SideLook {
    let i = SIDES.iter().position(|s| *s == name).unwrap();
    look.sides[i]
        .clone()
        .unwrap_or_else(|| panic!("no {name} side"))
}

/// Which way the texture's v (down the image) runs on a side, in the world.
fn v_runs(look: &BlockLook, name: &str) -> [i32; 3] {
    let i = SIDES.iter().position(|s| *s == name).unwrap();
    let s = look.sides[i].as_ref().unwrap();
    let (u, v) = frame(i);
    let along = if s.swap { u } else { v };
    let k = if s.flip_v { -1 } else { 1 };
    [along[0] * k, along[1] * k, along[2] * k]
}

#[test]
fn a_log_shows_its_ends_on_its_axis_and_its_bark_runs_along_it() {
    let mut a = assets(&[]);
    for (axis, ends, along) in [
        ("y", ["up", "down"], 1usize),
        ("x", ["east", "west"], 0),
        ("z", ["south", "north"], 2),
    ] {
        let look = a
            .block(&format!("minecraft:test_log[axis={axis}]"))
            .unwrap();
        for name in SIDES {
            let s = side(&look, name);
            if ends.contains(&name) {
                assert_eq!(s.texture, "minecraft:block/log_end", "axis {axis}, {name}");
            } else {
                assert_eq!(s.texture, "minecraft:block/log_bark", "axis {axis}, {name}");
                // The bark's lines run down the image: along the log on every long side.
                let v = v_runs(&look, name);
                assert_eq!(v[along].abs(), 1, "axis {axis}, {name}: bark runs {v:?}");
            }
        }
    }
}

#[test]
fn a_turned_front_faces_where_the_state_says() {
    let mut a = assets(&[
        text(
            "assets/minecraft/models/block/crate.json",
            r#"{"parent":"block/box","textures":{"top":"block/crate_lid","bottom":"block/crate_base","side":"block/crate_side"}}"#,
        ),
        text(
            "assets/minecraft/blockstates/crate.json",
            r#"{"variants":{"facing=up":{"model":"block/crate"},
                "facing=north":{"model":"block/crate","x":90},
                "facing=east":{"model":"block/crate","x":90,"y":90},
                "facing=south":{"model":"block/crate","x":90,"y":180}}}"#,
        ),
    ]);
    for (facing, back) in [
        ("up", "down"),
        ("north", "south"),
        ("east", "west"),
        ("south", "north"),
    ] {
        let look = a
            .block(&format!("minecraft:crate[facing={facing}]"))
            .unwrap();
        assert_eq!(side(&look, facing).texture, "minecraft:block/crate_lid");
        assert_eq!(side(&look, back).texture, "minecraft:block/crate_base");
    }
}

#[test]
fn multipart_applies_every_matching_part_and_the_largest_face_wins() {
    let mut a = assets(&[
        // A thin post in the middle and a big plate toward north, when north is on.
        text(
            "assets/minecraft/models/block/post.json",
            r##"{"textures":{"t":"block/rim"},"elements":[{"from":[7,0,7],"to":[9,16,9],"faces":{
                "north":{"texture":"#t"},"east":{"texture":"#t"},"up":{"texture":"#t"}}}]}"##,
        ),
        // A texture given as an object naming its sprite, as 26.x writes glass.
        text(
            "assets/minecraft/models/block/plate.json",
            r##"{"textures":{"t":{"sprite":"block/pane","force_translucent":true}},
                "elements":[{"from":[0,0,7],"to":[16,16,9],"faces":{
                "north":{"texture":"#t","tintindex":0}}}]}"##,
        ),
        text(
            "assets/minecraft/blockstates/fence_glass.json",
            r#"{"multipart":[{"apply":{"model":"block/post"}},
                {"when":{"north":"true"},"apply":{"model":"block/plate"}},
                {"when":{"OR":[{"east":"true"},{"west":"low|tall"}]},"apply":{"model":"block/plate","y":90}}]}"#,
        ),
    ]);
    let both = a
        .block("minecraft:fence_glass[east=false,north=true,west=low]")
        .unwrap();
    assert_eq!(side(&both, "north").texture, "minecraft:block/pane");
    assert!(side(&both, "north").tint, "tintindex makes it tinted");
    // The plate turned by y = 90 looks east, and beats the post's small east face.
    assert_eq!(side(&both, "east").texture, "minecraft:block/pane");
    assert_eq!(side(&both, "up").texture, "minecraft:block/rim");
    let bare = a
        .block("minecraft:fence_glass[east=false,north=false,west=none]")
        .unwrap();
    assert_eq!(side(&bare, "north").texture, "minecraft:block/rim");
    assert!(!side(&bare, "north").tint);
}

#[test]
fn uvlock_keeps_the_texture_square_with_the_world() {
    let mut a = assets(&[
        text(
            "assets/minecraft/models/block/arrow.json",
            r#"{"parent":"block/box","textures":{"top":"block/arrow","bottom":"block/arrow","side":"block/arrow"}}"#,
        ),
        text(
            "assets/minecraft/blockstates/arrow.json",
            r#"{"variants":{"facing=east,locked=true":{"model":"block/arrow","y":90,"uvlock":true},
                "facing=east,locked=false":{"model":"block/arrow","y":90}}}"#,
        ),
    ]);
    let locked = a.block("minecraft:arrow[facing=east,locked=true]").unwrap();
    let up = side(&locked, "up");
    assert!(!up.swap && !up.flip_u && !up.flip_v, "{up:?}");
    let turned = a
        .block("minecraft:arrow[facing=east,locked=false]")
        .unwrap();
    let up = side(&turned, "up");
    assert!(up.swap, "a quarter turn swaps u and v on the top: {up:?}");
    // Unturned, the top's u runs east and its v south; y = 90 turns east to south and south
    // to west, and the texture turns with the model.
    assert_eq!(u_runs(&turned, "up"), [0, 0, 1]);
    assert_eq!(v_runs(&turned, "up"), [-1, 0, 0]);
}

/// Which way the texture's u (across the image) runs on a side, in the world.
fn u_runs(look: &BlockLook, name: &str) -> [i32; 3] {
    let i = SIDES.iter().position(|s| *s == name).unwrap();
    let s = look.sides[i].as_ref().unwrap();
    let (u, v) = frame(i);
    let along = if s.swap { v } else { u };
    let k = if s.flip_u { -1 } else { 1 };
    [along[0] * k, along[1] * k, along[2] * k]
}

#[test]
fn a_potted_plant_names_its_plant_and_skips_the_crossed_planes() {
    let mut a = assets(&[
        text(
            "assets/minecraft/models/block/pot_cross.json",
            r##"{"textures":{"pot":"block/pot"},"elements":[
                {"from":[5,0,5],"to":[11,6,11],"faces":{"north":{"texture":"#pot"},"up":{"texture":"#pot"}}},
                {"from":[0,0,8],"to":[16,16,8],"rotation":{"origin":[8,8,8],"axis":"y","angle":45},
                 "faces":{"north":{"texture":"#plant"}}}]}"##,
        ),
        text(
            "assets/minecraft/models/block/potted_rose.json",
            r#"{"parent":"block/pot_cross","textures":{"plant":"block/rose"}}"#,
        ),
        text(
            "assets/minecraft/blockstates/potted_rose.json",
            r#"{"variants":{"":{"model":"block/potted_rose"}}}"#,
        ),
    ]);
    let look = a.block("minecraft:potted_rose").unwrap();
    assert_eq!(look.plant.as_deref(), Some("minecraft:block/rose"));
    assert_eq!(side(&look, "north").texture, "minecraft:block/pot");
}

#[test]
fn an_unknown_block_or_state_has_no_look() {
    let mut a = assets(&[]);
    assert!(a.block("minecraft:nothing_like_this").is_none());
    assert!(a.block("minecraft:test_log[axis=w]").is_none());
}

fn png(width: u32, height: u32, at: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let image = image::RgbaImage::from_fn(width, height, |x, y| image::Rgba(at(x, y)));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

#[test]
fn textures_come_out_sixteen_square_from_any_size_and_from_strips() {
    let red = [200, 10, 10, 255];
    let blue = [10, 10, 200, 255];
    let mut a = assets(&[
        // 32 × 32, left half red: scaled to 16, left half still red.
        (
            "assets/minecraft/textures/block/big.png".into(),
            png(32, 32, |x, _| if x < 16 { red } else { blue }),
        ),
        // An animated strip: two 16 × 16 frames, red over blue: the first frame.
        (
            "assets/minecraft/textures/block/strip.png".into(),
            png(16, 32, |_, y| if y < 16 { red } else { blue }),
        ),
    ]);
    let big = a.texture("minecraft:block/big").unwrap();
    assert_eq!(big.len(), 16 * 16 * 4);
    assert_eq!(&big[0..4], &red);
    assert_eq!(&big[15 * 4..16 * 4], &blue);
    let strip = a.texture("block/strip").unwrap();
    assert!(strip.chunks(4).all(|p| p == red));
    assert!(a.texture("block/missing").is_none());
}

/// A zip holding these files, for a pack.
fn zipped(files: &[(&str, Vec<u8>)]) -> Cursor<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (path, bytes) in files {
        zip.start_file(*path, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    Cursor::new(zip.finish().unwrap().into_inner())
}

#[test]
fn r_look_packs_a_pack_wins_file_by_file_and_the_top_pack_wins() {
    let red = [200, 10, 10, 255];
    let green = [10, 200, 10, 255];
    let blue = [10, 10, 200, 255];
    let jar_files = files(&[(
        "assets/minecraft/textures/block/log_bark.png".into(),
        png(16, 16, |_, _| red),
    )]);
    let refs: Vec<(&str, Vec<u8>)> = jar_files
        .iter()
        .map(|(p, b)| (p.as_str(), b.clone()))
        .collect();
    let under = zipped(&[
        (
            "assets/minecraft/textures/block/log_bark.png",
            png(16, 16, |_, _| green),
        ),
        (
            "assets/minecraft/textures/block/log_end.png",
            png(16, 16, |_, _| green),
        ),
    ]);
    // An unzipped pack on top: a folder laid out the same way.
    let top = std::env::temp_dir().join(format!("hata-pack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let dir = top.join("assets/minecraft/textures/block");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("log_end.png"), png(16, 16, |_, _| blue)).unwrap();
    // It also turns the log's model: its ends now show the bark.
    let models = top.join("assets/minecraft/models/block");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::write(
        models.join("test_log.json"),
        r#"{"parent":"minecraft:block/pole","textures":{"end":"block/log_bark","side":"block/log_bark"}}"#,
    )
    .unwrap();

    let jar_only = || jar(&refs);
    // Looked up once before the packs come: what was read then must not stick.
    let mut layered = jar_only();
    assert!(layered.block("minecraft:test_log[axis=y]").is_some());
    let mut layered = layered
        .with_pack_reader(under.clone())
        .unwrap()
        .with_pack(&top)
        .unwrap();
    // Textures: the top pack's end, the lower pack's bark (the top has none), never the jar's.
    assert_eq!(&layered.texture("block/log_end").unwrap()[..4], &blue);
    assert_eq!(&layered.texture("block/log_bark").unwrap()[..4], &green);
    // Models too: the top pack's model replaces the jar's whole file.
    let look = layered.block("minecraft:test_log[axis=y]").unwrap();
    assert_eq!(side(&look, "up").texture, "minecraft:block/log_bark");
    // Without packs, the jar's own.
    let mut plain = jar_only();
    assert_eq!(&plain.texture("block/log_bark").unwrap()[..4], &red);
    assert_eq!(
        side(&plain.block("minecraft:test_log[axis=y]").unwrap(), "up").texture,
        "minecraft:block/log_end"
    );
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn r_look_atlas_a_texture_marked_translucent_is_see_through() {
    let mut a = assets(&[
        text(
            "assets/minecraft/models/block/pane_glass.json",
            r##"{"parent":"block/box","textures":{
                "top":{"sprite":"block/glass","force_translucent":true},
                "bottom":"block/glass","side":{"sprite":"block/glass"}}}"##,
        ),
        text(
            "assets/minecraft/blockstates/pane_glass.json",
            r#"{"variants":{"":{"model":"block/pane_glass"}}}"#,
        ),
    ]);
    let look = a.block("minecraft:pane_glass").unwrap();
    assert!(side(&look, "up").translucent);
    assert!(!side(&look, "down").translucent, "a plain name is not");
    assert!(
        !side(&look, "north").translucent,
        "nor a sprite without the mark"
    );
}
