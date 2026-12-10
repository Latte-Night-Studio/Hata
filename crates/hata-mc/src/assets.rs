//! Block looks out of a client jar and the resource packs laid over it: blockstate → model →
//! textures, resolved as the game does, and reduced to what Hata draws. For each side of a block that is the texture of the largest
//! model face toward that side, and how that texture lies on the side once the model is turned
//! (its `x` and `y`, the face's own `rotation`, `uvlock`).

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// The six sides of a block, in the order the renderer numbers them.
pub const SIDES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];

/// The pixels of one block texture: 16 × 16, RGBA, sRGB.
pub const TEXTURE_SIZE: usize = 16;
pub type Pixels = Vec<u8>;

/// How a texture lies on one side of a block.
///
/// On every side the renderer measures (s, t) from 0 to 1 along that side's own [`frame`]. The
/// texture's u is s, or t when `swap`; its v is the other one; `flip_u` and `flip_v` turn them
/// to 1 − u and 1 − v.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideLook {
    /// The texture, as models name it: `minecraft:block/spruce_log`.
    pub texture: String,
    pub swap: bool,
    pub flip_u: bool,
    pub flip_v: bool,
    /// Coloured by the biome (leaves, grass): the renderer multiplies it by a tint.
    pub tint: bool,
    /// Drawn see-through, its alpha blended (`force_translucent`, as the game's glass): a pack
    /// may give such a texture half-clear pixels. Otherwise clear pixels are holes.
    pub translucent: bool,
}

/// What a block looks like, side by side ([`SIDES`] order); `None` where no model face looks
/// that way. A potted plant also names its plant, drawn as a cross.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockLook {
    pub sides: [Option<SideLook>; 6],
    pub plant: Option<String>,
}

#[derive(Debug)]
pub struct AssetError(pub String);

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Minecraft assets: {}", self.0)
    }
}

impl std::error::Error for AssetError {}

trait ReadSeek: Read + Seek {}

impl<T: Read + Seek> ReadSeek for T {}

/// One place assets are read from: a zip (the client jar, a zipped pack) or a folder (an
/// unzipped pack), both laid out as `assets/<namespace>/…`.
enum Source {
    Zip(zip::ZipArchive<Box<dyn ReadSeek>>),
    Dir(PathBuf),
}

impl Source {
    fn open(path: &Path) -> Result<Self, AssetError> {
        if path.is_dir() {
            return Ok(Source::Dir(path.to_owned()));
        }
        let file = std::fs::File::open(path)
            .map_err(|e| AssetError(format!("{}: {e}", path.display())))?;
        Self::zip(file).map_err(|e| AssetError(format!("{}: {}", path.display(), e.0)))
    }

    fn zip(reader: impl Read + Seek + 'static) -> Result<Self, AssetError> {
        let reader: Box<dyn ReadSeek> = Box::new(reader);
        zip::ZipArchive::new(reader)
            .map(Source::Zip)
            .map_err(|e| AssetError(e.to_string()))
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        match self {
            Source::Zip(zip) => {
                let mut file = zip.by_name(path).ok()?;
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes).ok()?;
                Some(bytes)
            }
            Source::Dir(root) => std::fs::read(root.join(path)).ok(),
        }
    }
}

/// The assets of a client jar and the resource packs laid over it (R-LOOK-PACKS): a file is
/// read from the first source that has it, packs before the jar, as the game reads them.
pub struct Assets {
    sources: Vec<Source>,
    models: HashMap<String, Option<Value>>,
}

impl Assets {
    /// The jar (or any zip or folder laid out like one).
    pub fn open(path: &Path) -> Result<Self, AssetError> {
        Ok(Self::from_source(Source::open(path)?))
    }

    /// A zip read from memory or any other reader.
    pub fn from_reader(reader: impl Read + Seek + 'static) -> Result<Self, AssetError> {
        Ok(Self::from_source(Source::zip(reader)?))
    }

    fn from_source(source: Source) -> Self {
        Assets {
            sources: vec![source],
            models: HashMap::new(),
        }
    }

    /// Lay a resource pack (a zip or a folder) over what is there: its files win over every
    /// source laid before it.
    pub fn with_pack(self, path: &Path) -> Result<Self, AssetError> {
        Ok(self.over(Source::open(path)?))
    }

    /// [`Assets::with_pack`] for a zipped pack read from memory.
    pub fn with_pack_reader(self, reader: impl Read + Seek + 'static) -> Result<Self, AssetError> {
        Ok(self.over(Source::zip(reader)?))
    }

    fn over(mut self, source: Source) -> Self {
        self.sources.insert(0, source);
        self.models.clear();
        self
    }
}

/// A direction as a unit vector.
type Dir = [i32; 3];

fn dir(side: &str) -> Option<Dir> {
    Some(match side {
        "east" => [1, 0, 0],
        "west" => [-1, 0, 0],
        "up" => [0, 1, 0],
        "down" => [0, -1, 0],
        "south" => [0, 0, 1],
        "north" => [0, 0, -1],
        _ => return None,
    })
}

fn side_of(d: Dir) -> usize {
    SIDES
        .iter()
        .position(|s| dir(s) == Some(d))
        .expect("a unit axis")
}

fn neg(d: Dir) -> Dir {
    [-d[0], -d[1], -d[2]]
}

/// The directions u and v grow along on a side when a model gives no `uv`: the game's own
/// defaults (u = x on the south side, 16 − x on the north side, v down the sides, …).
pub fn frame(side: usize) -> (Dir, Dir) {
    match SIDES[side] {
        "east" => ([0, 0, -1], [0, -1, 0]),
        "west" => ([0, 0, 1], [0, -1, 0]),
        "up" => ([1, 0, 0], [0, 0, 1]),
        "down" => ([1, 0, 0], [0, 0, -1]),
        "south" => ([1, 0, 0], [0, -1, 0]),
        _ => ([-1, 0, 0], [0, -1, 0]),
    }
}

/// A blockstate's turn of a model: `x` then `y`, each a quarter turn at a time. The game's
/// x = 90 takes up to north, y = 90 takes north to east.
fn turn(d: Dir, x: i64, y: i64) -> Dir {
    let mut v = d;
    for _ in 0..(x / 90).rem_euclid(4) {
        v = [v[0], v[2], -v[1]];
    }
    for _ in 0..(y / 90).rem_euclid(4) {
        v = [-v[2], v[1], v[0]];
    }
    v
}

/// A face's `rotation`: the texture turned clockwise on the face, a quarter at a time.
fn rotate_frame((u, v): (Dir, Dir), degrees: i64) -> (Dir, Dir) {
    let mut f = (u, v);
    for _ in 0..(degrees / 90).rem_euclid(4) {
        f = (f.1, neg(f.0));
    }
    f
}

/// One model face, as a candidate for a side.
struct Candidate {
    side: usize,
    area: f64,
    look: SideLook,
}

/// `minecraft:block/x` for `block/x` or `minecraft:block/x`.
fn namespaced(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

/// The path inside the jar of a namespaced resource.
fn path_of(kind: &str, name: &str, ext: &str) -> String {
    let name = namespaced(name);
    let (ns, rest) = name.split_once(':').expect("namespaced");
    format!("assets/{ns}/{kind}/{rest}.{ext}")
}

/// A block state's id and properties: `minecraft:oak_stairs[facing=east]` → (`oak_stairs`, …).
fn parse_state(state: &str) -> (String, BTreeMap<String, String>) {
    let (id, props) = match state.split_once('[') {
        Some((id, rest)) => (id, rest.trim_end_matches(']')),
        None => (state, ""),
    };
    let id = id.strip_prefix("minecraft:").unwrap_or(id).to_owned();
    let props = props
        .split(',')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    (id, props)
}

/// Whether a multipart `when` holds for these properties.
fn when(condition: &Value, props: &BTreeMap<String, String>) -> bool {
    let Some(map) = condition.as_object() else {
        return false;
    };
    if let Some(any) = map.get("OR").and_then(Value::as_array) {
        return any.iter().any(|c| when(c, props));
    }
    if let Some(all) = map.get("AND").and_then(Value::as_array) {
        return all.iter().all(|c| when(c, props));
    }
    map.iter().all(|(k, v)| {
        let wanted = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        props
            .get(k)
            .is_some_and(|have| wanted.split('|').any(|w| w == have))
    })
}

/// A blockstate's model reference: the model and how it is turned.
struct Placed {
    model: String,
    x: i64,
    y: i64,
    uvlock: bool,
}

fn placed(apply: &Value) -> Option<Placed> {
    // A list is a weighted random choice; the first is as good as any for a picture.
    let apply = match apply {
        Value::Array(list) => list.first()?,
        other => other,
    };
    Some(Placed {
        model: apply.get("model")?.as_str()?.to_owned(),
        x: apply.get("x").and_then(Value::as_i64).unwrap_or(0),
        y: apply.get("y").and_then(Value::as_i64).unwrap_or(0),
        uvlock: apply
            .get("uvlock")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

impl Assets {
    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        self.sources.iter_mut().find_map(|source| source.read(path))
    }

    fn json(&mut self, path: &str) -> Option<Value> {
        serde_json::from_slice(&self.read(path)?).ok()
    }

    fn model(&mut self, name: &str) -> Option<Value> {
        let key = namespaced(name);
        if let Some(cached) = self.models.get(&key) {
            return cached.clone();
        }
        let model = self.json(&path_of("models", &key, "json"));
        self.models.insert(key, model.clone());
        model
    }

    /// A model with its parents folded in: the textures of all of them (the child's win) and
    /// the elements of the nearest that has any.
    fn resolved(&mut self, name: &str) -> Option<(Map<String, Value>, Vec<Value>)> {
        let mut textures = Map::new();
        let mut elements = None;
        let mut next = Some(name.to_owned());
        let mut depth = 0;
        while let Some(name) = next.take() {
            depth += 1;
            if depth > 32 {
                return None; // a loop of parents
            }
            let model = self.model(&name)?;
            if let Some(own) = model.get("textures").and_then(Value::as_object) {
                for (k, v) in own {
                    textures.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            if elements.is_none() {
                elements = model.get("elements").and_then(Value::as_array).cloned();
            }
            next = model
                .get("parent")
                .and_then(Value::as_str)
                .filter(|p| !p.starts_with("builtin/"))
                .map(str::to_owned);
        }
        Some((textures, elements.unwrap_or_default()))
    }

    /// The look of a block state, or `None` when the jar has no blockstate for it.
    pub fn block(&mut self, state: &str) -> Option<BlockLook> {
        let (id, props) = parse_state(state);
        let states = self.json(&path_of("blockstates", &id, "json"))?;
        let mut parts: Vec<Placed> = Vec::new();
        if let Some(variants) = states.get("variants").and_then(Value::as_object) {
            let matching = variants.iter().find(|(key, _)| {
                key.split(',')
                    .filter(|kv| !kv.is_empty())
                    .all(|kv| match kv.split_once('=') {
                        Some((k, v)) => props.get(k).is_some_and(|have| have == v),
                        None => false,
                    })
            });
            parts.extend(matching.and_then(|(_, v)| placed(v)));
        } else if let Some(multipart) = states.get("multipart").and_then(Value::as_array) {
            for part in multipart {
                let applies = part.get("when").is_none_or(|w| when(w, &props));
                if applies {
                    parts.extend(part.get("apply").and_then(placed));
                }
            }
        }
        if parts.is_empty() {
            return None;
        }
        let mut look = BlockLook::default();
        let mut best: [f64; 6] = [0.0; 6];
        for part in parts {
            let Some((textures, elements)) = self.resolved(&part.model) else {
                continue;
            };
            // A texture's name and whether it is see-through.
            let texture = |reference: &str| -> Option<(String, bool)> {
                let mut r = reference.to_owned();
                let mut translucent = false;
                for _ in 0..16 {
                    match r.strip_prefix('#') {
                        // A name, or (since 26.1) an object naming its sprite.
                        Some(var) => {
                            let value = textures.get(var)?;
                            translucent |= value
                                .get("force_translucent")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let name = value.as_str().or_else(|| value.get("sprite")?.as_str());
                            r = name?.to_owned();
                        }
                        None => return Some((namespaced(&r), translucent)),
                    }
                }
                None
            };
            if look.plant.is_none() {
                look.plant = textures
                    .contains_key("plant")
                    .then(|| texture("#plant"))
                    .flatten()
                    .map(|(name, _)| name);
            }
            for candidate in faces(&elements, &part, &texture) {
                if candidate.area > best[candidate.side] {
                    best[candidate.side] = candidate.area;
                    look.sides[candidate.side] = Some(candidate.look);
                }
            }
        }
        Some(look)
    }

    /// A block texture's pixels: 16 × 16 RGBA. An animated strip gives its first frame; a
    /// texture of another size is scaled to 16 by nearest pixels.
    pub fn texture(&mut self, name: &str) -> Option<Pixels> {
        let bytes = self.read(&path_of("textures", name, "png"))?;
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .ok()?
            .to_rgba8();
        let side = image.width();
        if side == 0 || image.height() < side {
            return None;
        }
        let mut out = Vec::with_capacity(TEXTURE_SIZE * TEXTURE_SIZE * 4);
        for y in 0..TEXTURE_SIZE as u32 {
            for x in 0..TEXTURE_SIZE as u32 {
                let px = image.get_pixel(x * side / 16, y * side / 16);
                out.extend_from_slice(&px.0);
            }
        }
        Some(out)
    }
}

/// The faces of a model's elements, turned as the blockstate turns them. Elements turned on
/// their own (the crossed planes of plants) are not sides of the block and are left out.
fn faces(
    elements: &[Value],
    part: &Placed,
    texture: &dyn Fn(&str) -> Option<(String, bool)>,
) -> Vec<Candidate> {
    let mut out = Vec::new();
    for element in elements {
        let turned = element
            .get("rotation")
            .and_then(|r| r.get("angle"))
            .and_then(Value::as_f64)
            .is_some_and(|a| a != 0.0);
        if turned {
            continue;
        }
        let corner = |key: &str| -> Option<[f64; 3]> {
            let v = element.get(key)?.as_array()?;
            Some([
                v.first()?.as_f64()?,
                v.get(1)?.as_f64()?,
                v.get(2)?.as_f64()?,
            ])
        };
        let (Some(from), Some(to)) = (corner("from"), corner("to")) else {
            continue;
        };
        let size = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let Some(model_faces) = element.get("faces").and_then(Value::as_object) else {
            continue;
        };
        for (name, face) in model_faces {
            let Some(d) = dir(name) else { continue };
            let Some(reference) = face.get("texture").and_then(Value::as_str) else {
                continue;
            };
            let Some((texture, translucent)) = texture(reference) else {
                continue;
            };
            let area = match name.as_str() {
                "east" | "west" => size[1] * size[2],
                "up" | "down" => size[0] * size[2],
                _ => size[0] * size[1],
            };
            let rotation = face.get("rotation").and_then(Value::as_i64).unwrap_or(0);
            let (u, v) = rotate_frame(frame(side_of(d)), rotation);
            let side = side_of(turn(d, part.x, part.y));
            let (a, b) = if part.uvlock {
                frame(side)
            } else {
                (turn(u, part.x, part.y), turn(v, part.x, part.y))
            };
            let (big_u, big_v) = frame(side);
            let swap = a == big_v || a == neg(big_v);
            out.push(Candidate {
                side,
                area,
                look: SideLook {
                    texture,
                    swap,
                    flip_u: a == neg(big_u) || a == neg(big_v),
                    flip_v: b == neg(big_u) || b == neg(big_v),
                    tint: face.get("tintindex").is_some(),
                    translucent,
                },
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_follow_the_game() {
        // x = 90 takes up to north (barrel facing north), y = 90 north to east (stairs).
        assert_eq!(turn([0, 1, 0], 90, 0), [0, 0, -1]);
        assert_eq!(turn([0, 0, -1], 0, 90), [1, 0, 0]);
        assert_eq!(turn([0, 1, 0], 90, 90), [1, 0, 0], "barrel facing east");
        assert_eq!(turn([0, 1, 0], 90, 180), [0, 0, 1], "barrel facing south");
        assert_eq!(turn([0, 1, 0], 180, 0), [0, -1, 0]);
    }

    #[test]
    fn a_state_parses_into_its_id_and_properties() {
        let (id, props) = parse_state("minecraft:oak_stairs[facing=east,half=top]");
        assert_eq!(id, "oak_stairs");
        assert_eq!(props["facing"], "east");
        assert_eq!(props["half"], "top");
        assert!(parse_state("minecraft:stone").1.is_empty());
    }
}
