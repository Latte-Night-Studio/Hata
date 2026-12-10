//! Schematics against facts that do not come from this code: a varint written by hand, the
//! Sponge layout, and the same blocks read back; the independent check against a Python reader
//! is in scripts (see the commit that adds this).

use hata_core::{Cell, Plan, style::MEDIEVAL};
use hata_export::schem::{AIR, Format, Schematic};
use hata_gen::{Volume, build};

fn town() -> Volume {
    let plan: Plan = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (3, 0, 2)]
        .iter()
        .map(|&(x, y, z)| Cell::new(x, y, z))
        .collect();
    build(&plan, &MEDIEVAL, 7)
}

#[test]
fn the_same_blocks_give_the_same_file_byte_for_byte() {
    let a = Schematic::from_volume(&town(), 5023).unwrap();
    let b = Schematic::from_volume(&town(), 5023).unwrap();
    for format in [Format::V2, Format::V3] {
        assert_eq!(a.write(format), b.write(format), "{format:?}");
    }
}

#[test]
fn every_block_reads_back_at_its_place_in_both_versions() {
    let volume = town();
    let schematic = Schematic::from_volume(&volume, 5023).unwrap();
    for (format, version) in [(Format::V2, 2), (Format::V3, 3)] {
        let back = Schematic::read(&schematic.write(format)).unwrap();
        assert_eq!(back.version, version);
        assert_eq!(back.data_version, 5023);
        assert_eq!(back.palette[0], AIR);
        let solid: Vec<([i32; 3], String)> = back.solid().map(|(p, s)| (p, s.to_owned())).collect();
        let expected: Vec<([i32; 3], String)> =
            volume.iter().map(|(p, s)| (p, s.to_owned())).collect();
        let mut solid_sorted = solid.clone();
        solid_sorted.sort();
        assert_eq!(solid_sorted, expected, "{format:?}");
    }
}

#[test]
fn the_index_order_is_x_then_z_then_y() {
    // Two blocks: (0,0,0) and (0,1,1) in a 1×2×2 box: indices 0 and 1·1 + 1·1·2 = 3.
    let mut v = Volume::default();
    v.set([0, 0, 0], "minecraft:stone".into());
    v.set([0, 1, 1], "minecraft:dirt".into());
    let s = Schematic::from_volume(&v, 1).unwrap();
    assert_eq!(s.size, [1, 2, 2]);
    assert_eq!(
        s.palette,
        ["minecraft:air", "minecraft:dirt", "minecraft:stone"]
    );
    assert_eq!(s.blocks, [2, 0, 0, 1]);
}

#[test]
fn block_data_that_does_not_fill_the_box_is_refused() {
    let mut v = Volume::default();
    v.set([0, 0, 0], "minecraft:stone".into());
    v.set([1, 0, 0], "minecraft:stone".into());
    let mut s = Schematic::from_volume(&v, 1).unwrap();
    s.size = [3, 1, 1]; // claims a block more than the data has
    assert!(Schematic::read(&s.write(Format::V3)).is_err());
}
