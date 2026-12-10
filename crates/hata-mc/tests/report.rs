//! Verdicts against a hand-written excerpt in the report's format.

use hata_mc::{BlockReport, Verdict};

fn report() -> BlockReport {
    BlockReport::from_json(include_str!("data/blocks-sample.json")).unwrap()
}

#[test]
fn a_full_state_is_valid_and_a_short_one_is_partial() {
    let r = report();
    assert_eq!(r.len(), 3);
    assert_eq!(r.check("minecraft:stone"), Verdict::Valid);
    assert_eq!(r.check("minecraft:oak_log[axis=y]"), Verdict::Valid);
    assert_eq!(
        r.check("minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]"),
        Verdict::Valid
    );
    assert_eq!(
        r.check("minecraft:oak_log"),
        Verdict::Partial(vec!["axis".into()])
    );
}

#[test]
fn unknown_blocks_properties_and_values_are_invalid_and_say_why() {
    let r = report();
    for (state, why) in [
        ("minecraft:granite", "no block"),
        ("minecraft:oak_log[axis=w]", "axis=w"),
        ("minecraft:oak_log[facing=up]", "no property facing"),
        ("minecraft:oak_log[axis=x,axis=y]", "twice"),
        ("minecraft:oak_log[axis=x", "unclosed"),
    ] {
        match r.check(state) {
            Verdict::Invalid(reason) => assert!(reason.contains(why), "{state}: {reason}"),
            other => panic!("{state}: {other:?}"),
        }
    }
}
