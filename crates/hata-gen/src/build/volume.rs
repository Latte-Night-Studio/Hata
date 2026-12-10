use std::collections::BTreeMap;

/// A block state as Minecraft writes it: `minecraft:name` or `minecraft:name[a=1,b=2]`, with
/// the properties sorted by name, so one state has one spelling.
pub fn state(name: &str, properties: &[(&str, &str)]) -> String {
    let id = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    if properties.is_empty() {
        return id;
    }
    let mut properties = properties.to_vec();
    properties.sort();
    let inner: Vec<String> = properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{id}[{}]", inner.join(","))
}

/// The blocks of a town: world block positions `[x, y, z]` to block states, ordered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    blocks: BTreeMap<[i32; 3], String>,
}

impl Volume {
    pub fn set(&mut self, at: [i32; 3], block: String) {
        self.blocks.insert(at, block);
    }

    pub fn get(&self, at: [i32; 3]) -> Option<&str> {
        self.blocks.get(&at).map(String::as_str)
    }

    pub fn remove(&mut self, at: [i32; 3]) -> Option<String> {
        self.blocks.remove(&at)
    }

    pub fn iter(&self) -> impl Iterator<Item = ([i32; 3], &str)> + '_ {
        self.blocks.iter().map(|(&at, b)| (at, b.as_str()))
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// The smallest and largest corner of all blocks.
    pub fn bounds(&self) -> Option<([i32; 3], [i32; 3])> {
        let mut it = self.blocks.keys();
        let first = *it.next()?;
        Some(it.fold((first, first), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
            )
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_has_one_spelling() {
        assert_eq!(state("stone", &[]), "minecraft:stone");
        assert_eq!(
            state("oak_stairs", &[("half", "bottom"), ("facing", "north")]),
            "minecraft:oak_stairs[facing=north,half=bottom]"
        );
    }
}
