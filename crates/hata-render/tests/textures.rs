//! From a jar to what the GPU gets: a block state's look becomes a skin whose layers hold the
//! texture's pixels and whose bits say how each side's texture lies, and a block scene wears it.
//! The jar is made here, with models and pictures of our own in the game's layout.

use std::io::{Cursor, Write};

use hata_mc::{Assets, SIDES};
use hata_render::{NO_LAYER, Skin, Textures, textured_block_scene};

fn jar() -> Cursor<Vec<u8>> {
    let png = |rgba: [u8; 4]| {
        let image = image::RgbaImage::from_pixel(16, 16, image::Rgba(rgba));
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    };
    let files: Vec<(&str, Vec<u8>)> = vec![
        (
            "assets/minecraft/models/block/post.json",
            br##"{"textures":{"top":"block/post_end","side":"block/post_bark"},
                "elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{
                "up":{"texture":"#top"},"down":{"texture":"#top"},
                "north":{"texture":"#side"},"south":{"texture":"#side"},
                "west":{"texture":"#side"},"east":{"texture":"#side","tintindex":0}}}]}"##
                .to_vec(),
        ),
        (
            "assets/minecraft/blockstates/post.json",
            br#"{"variants":{"axis=x":{"model":"block/post","x":90,"y":90}}}"#.to_vec(),
        ),
        // A see-through block, as the game marks glass.
        (
            "assets/minecraft/blockstates/glassy.json",
            br#"{"variants":{"":{"model":"block/glassy"}}}"#.to_vec(),
        ),
        (
            "assets/minecraft/models/block/glassy.json",
            br##"{"textures":{"t":{"sprite":"block/post_end","force_translucent":true}},
                "elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{"up":{"texture":"#t"}}}]}"##
                .to_vec(),
        ),
        // A block the jar knows whose picture is missing.
        (
            "assets/minecraft/blockstates/ghost.json",
            br#"{"variants":{"":{"model":"block/ghost"}}}"#.to_vec(),
        ),
        (
            "assets/minecraft/models/block/ghost.json",
            br##"{"textures":{"t":"block/nowhere"},"elements":[{"from":[0,0,0],"to":[16,16,16],
                "faces":{"up":{"texture":"#t"},"north":{"texture":"#t"}}}]}"##
                .to_vec(),
        ),
        (
            "assets/minecraft/textures/block/post_end.png",
            png([200, 150, 100, 255]),
        ),
        (
            "assets/minecraft/textures/block/post_bark.png",
            png([60, 40, 20, 255]),
        ),
    ];
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (path, bytes) in files {
        zip.start_file(path, options).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    Cursor::new(zip.finish().unwrap().into_inner())
}

#[test]
fn a_look_becomes_a_skin_with_the_texture_s_pixels_and_its_lie() {
    let state = "minecraft:post[axis=x]";
    let block = Assets::from_reader(jar()).unwrap().block(state).unwrap();
    let mut textures = Textures::new(Assets::from_reader(jar()).unwrap());
    let look = textures.look(state).unwrap();
    assert_eq!(textures.atlas().len(), 2, "each texture once");
    for (i, side) in block.sides.iter().enumerate() {
        let side = side.as_ref().unwrap();
        let layer = look.skin.layers[i];
        assert_ne!(layer, NO_LAYER, "{}", SIDES[i]);
        let expected = if side.texture.ends_with("post_end") {
            [200, 150, 100, 255]
        } else {
            [60, 40, 20, 255]
        };
        assert_eq!(&textures.atlas().layer(layer as usize)[..4], &expected);
        let bits = [
            (side.swap, Skin::SWAP),
            (side.flip_u, Skin::FLIP_U),
            (side.flip_v, Skin::FLIP_V),
            (side.tint, Skin::TINT),
        ]
        .into_iter()
        .filter(|&(on, _)| on)
        .fold(0, |bits, (_, bit)| bits | bit);
        assert_eq!(look.skin.side_bits(i), bits, "{}", SIDES[i]);
    }
    // Some side of a log lying along X has its texture turned: the bits are not all zero.
    assert_ne!(look.skin.bits & 0x777777, 0);
    // A block scene wears it: a tinted block takes the biome's colour, the others show white.
    let mut volume = hata_gen::Volume::default();
    volume.set([0, 0, 0], state.to_owned());
    volume.set([3, 0, 0], "minecraft:unknown_block".to_owned());
    let scene = textured_block_scene(&volume, &mut textures);
    let worn: Vec<_> = scene
        .opaque
        .iter()
        .filter(|p| p.skin == look.skin)
        .collect();
    assert_eq!(worn.len(), 1);
    assert!(
        worn[0].color[1] > worn[0].color[0],
        "tinted green: {:?}",
        worn[0].color
    );
    assert!(!look.translucent && look.skin.bits & Skin::TRANSLUCENT == 0);
    // R-LOOK-ATLAS: a see-through block wears the mark and is drawn in the blended pass.
    let glassy = textures.look("minecraft:glassy").unwrap();
    assert!(glassy.translucent && glassy.skin.bits & Skin::TRANSLUCENT != 0);
    let mut glass = hata_gen::Volume::default();
    glass.set([0, 0, 0], "minecraft:glassy".to_owned());
    let drawn = textured_block_scene(&glass, &mut textures);
    assert!(drawn.opaque.is_empty() && drawn.translucent.len() == 1);
    let bare = scene
        .opaque
        .iter()
        .find(|p| p.origin.x == 3.0)
        .expect("the unknown block");
    assert_eq!(
        bare.skin,
        Skin::NONE,
        "a block the jar does not know keeps its colour"
    );
    // R-LOOK-FALLBACK: a block whose textures cannot be read keeps its colour too.
    assert_eq!(textures.look("minecraft:ghost"), None);
}

#[test]
fn r_look_packs_the_first_pack_named_lies_on_top() {
    // A jar on disk and two unzipped packs that both recolour the same texture.
    let root = std::env::temp_dir().join(format!("hata-packs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let jar_path = root.join("client.jar");
    std::fs::write(&jar_path, jar().into_inner()).unwrap();
    let pack = |name: &str, rgba: [u8; 4]| {
        let dir = root.join(name).join("assets/minecraft/textures/block");
        std::fs::create_dir_all(&dir).unwrap();
        let image = image::RgbaImage::from_pixel(16, 16, image::Rgba(rgba));
        image.save(dir.join("post_bark.png")).unwrap();
        root.join(name)
    };
    let top = pack("top", [1, 2, 3, 255]);
    let under = pack("under", [9, 9, 9, 255]);
    let jar = hata_mc::ClientJar {
        path: jar_path,
        version: "test".into(),
    };
    let mut textures = Textures::open(&jar, &[top, under]).unwrap();
    let look = textures.look("minecraft:post[axis=x]").unwrap();
    let bark = look
        .skin
        .layers
        .iter()
        .map(|&l| textures.atlas().layer(l as usize)[..4].to_vec())
        .find(|p| p != &[200, 150, 100, 255])
        .unwrap();
    assert_eq!(bark, vec![1, 2, 3, 255], "the first pack named is on top");
    let _ = std::fs::remove_dir_all(&root);
}
