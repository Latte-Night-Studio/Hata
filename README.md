# Hata

Редактор і генератор будівель для кубічних ігор. Пензель ставить модулі, генератор зводить із
них будинок, результат експортується схематикою (насамперед для Minecraft).

Що і навіщо — [CONCEPT.md](CONCEPT.md); що далі — [ROADMAP.md](ROADMAP.md).

## Стан

Перший етап (M1): редактор. Пензель «Будівельник» ставить модулі 7×7×7 блоків — на землю, поруч
або згори; протяг малює ряд на тому ж рівні; гумка прибирає. Найвищий модуль стосу показано з
дахом. Undo/redo, збереження проєкту. Будування з блоків — далі за дорожньою картою.

## Збірка

Потрібен Rust (версія закріплена в `rust-toolchain.toml`) і GPU з Vulkan, DirectX 12 або Metal.

```sh
cargo run -p hata-app -- my-town.json     # редактор
cargo run -p hata-cli -- info my-town.json
cargo run -p hata-cli -- render my-town.json town.png --size 1280x800
cargo run -p hata-cli -- bench --blocks 100000       # час кадру
cargo test --workspace
```

На Linux GPUI потребує бібліотек Wayland/X11, xkbcommon, fontconfig і freetype (пакети розробки).
Тести рендера потребують GPU; на машині без нього: `HATA_NO_GPU=1 cargo test`.

## Крейти

| Крейт | Що робить |
| --- | --- |
| `hata-core` | модель: модулі на сітці, команди, журнал (undo/redo), пікінг, формат проєкту |
| `hata-gen` | генератор: поки перший крок обробки — верхні модулі й напрям гребеня |
| `hata-render` | 3D: сцена каркаса, камера, рендер wgpu у текстуру |
| `hata-app` | редактор на GPUI (`hata`) |
| `hata-cli` | те саме без вікна (`hata-cli info / render`), відповідь — JSON |

## Ліцензія

MIT — [LICENSE](LICENSE).
