# Hata

Редактор і генератор будівель для кубічних ігор. Пензель ставить модулі, генератор зводить із
них будинок, результат експортується схематикою (насамперед для Minecraft).

Що і навіщо — [CONCEPT.md](CONCEPT.md); що далі — [ROADMAP.md](ROADMAP.md).

## Стан

Редактор: пензель «Будівельник» ставить модулі 7×7×7 блоків — на землю, поруч або згори, по
одному або квадратом 3×3 чи 5×5 (`[`, `]`); протяг малює ряд на тому ж рівні; гумка прибирає;
пензлі «Ґанок», «Навіс», «Сходи» (G, N, S) ставлять прибудови на стіни. Вигляд «Каркас» показує модулі з дахами, «Будинок» —
будинки з блоків (стиль Medieval, правила в `docs/building.md`): дах кожного будинку за його
кубиком (звичайний, зі звісом, крутий, пологий), горище з мансардним вікном, ендови там, де
сходяться дахи «Г» і «Т». «Перекинути кубики» дає інші будинки з тієї ж форми; пензель «Кубики
будинку» (D) — новий вигляд лише того будинку, на який клацнули. Будинки вбрані в текстури
Minecraft із вашого jar (Prism або офіційний лаунчер; `HATA_MINECRAFT_JAR` — свій шлях, `none` —
кольори) і ресурс-паків поверх нього (`HATA_RESOURCE_PACKS`); без jar — кольори. «Експорт .schem» пише схематику для WorldEdit поруч із проєктом.
Undo/redo, збереження проєкту, оновлення до будь-якої альфи з GitHub (`docs/updates.md`).

## Збірка

Потрібен Rust (версія закріплена в `rust-toolchain.toml`) і GPU з Vulkan, DirectX 12 або Metal.

```sh
cargo run -p hata-app -- my-town.json     # редактор
cargo run -p hata-cli -- info my-town.json
cargo run -p hata-cli -- render my-town.json town.png --size 1280x800
cargo run -p hata-cli -- generate my-town.json town.schem --seed 1   # будинки → .schem
cargo run -p hata-cli -- validate --blocks <звіт blocks.json> town.schem --sweep 50
cargo run -p hata-cli -- bench --blocks 100000       # час кадру
cargo test --workspace
```

На Linux GPUI потребує бібліотек Wayland/X11, xkbcommon, fontconfig і freetype (пакети розробки).
Тести рендера потребують GPU; на машині без нього: `HATA_NO_GPU=1 cargo test`.

### Windows

На Windows збирається звичайним `cargo build` (потрібен Windows SDK: GPUI компілює свої шейдери
`fxc.exe`). Крос-збірка з Linux — таргет `x86_64-pc-windows-gnu` і mingw; шейдери GPUI тоді
компілює Windows-машина по SSH:

```sh
scripts/gpui-shaders.sh <windows-host>            # → target/gpui-shaders/<версія>
scripts/windows-tests.sh <windows-host>           # усі тести на справжньому Windows
GPUI_SHADERS_DIR=$PWD/target/gpui-shaders/0.3.0 cargo build -p hata-app --target x86_64-pc-windows-gnu
scripts/windows-shot.sh <windows-host> <user> shot.png town.json   # редактор на робочому столі, знімок
```

Перевірено 2026-12-10: Windows 11, AMD Radeon Vega 8 — усі тести зелені, редактор працює.
Рендер бере Vulkan, DX12 або Metal; GPU-бекенд OpenGL на Windows вимкнено (див. `hata-render`).

## Крейти

| Крейт | Що робить |
| --- | --- |
| `hata-core` | модель: модулі на сітці, команди, журнал (undo/redo), пікінг, формат проєкту |
| `hata-gen` | генератор: обробка (будинки, верхні модулі, гребені) і будування з блоків (`docs/building.md`) |
| `hata-render` | 3D: сцена каркаса й блоків, камера, рендер wgpu |
| `hata-export` | `.schem` (Sponge v2 і v3), байт у байт однаковий для тих самих блоків |
| `hata-mc` | перевірка станів блоків за звітом `blocks.json` самого Minecraft |
| `hata-update` | оновлення: маніфести релізів, встановлення версій поруч, перемикання (`docs/updates.md`) |
| `hata-app` | редактор на GPUI (`hata`) |
| `hata-cli` | те саме без вікна (`hata-cli …`), відповідь — JSON |

## Ліцензія

MIT — [LICENSE](LICENSE).
