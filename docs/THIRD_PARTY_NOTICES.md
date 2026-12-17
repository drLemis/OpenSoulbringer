# OpenSoulbringer Third-Party Notices

Status: release notice, 2026-12-17.

OpenSoulbringer uses third-party Rust crates. The table lists direct
dependencies declared in `Cargo.toml` plus the `egui` and `glow` crates that
the optional launcher GUI links through `eframe`. The version and license
columns come from `Cargo.lock` and `cargo metadata --format-version 1 --locked
--features launcher` for this tree.

| Crate | Version | License expression | Notes |
|---|---|---|---|
| `bytemuck` | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | Direct dependency |
| `eframe` | 0.38.1 | `MIT OR Apache-2.0` | Direct optional dependency (`launcher` feature) |
| `egui` | 0.38.1 | `MIT OR Apache-2.0` | Used through `eframe` |
| `egui_glow` | 0.38.1 | `MIT OR Apache-2.0` | Used through `eframe` |
| `glow` | 0.17.0 | `MIT OR Apache-2.0 OR Zlib` | Used through `egui_glow` |
| `png` | 0.18.1 | `MIT OR Apache-2.0` | Direct dependency |
| `rfd` | 0.18.0 | `MIT` | Direct optional dependency (`launcher` feature) |
| `serde` | 1.0.230 | `MIT OR Apache-2.0` | Direct dependency |
| `serde_json` | 1.0.157 | `MIT OR Apache-2.0` | Direct dependency |
| `sha2` | 0.10.9 | `MIT OR Apache-2.0` | Direct dependency |
| `toml` | 0.8.23 | `MIT OR Apache-2.0` | Direct dependency |
| `wgpu` | 31.0.1 | `MIT OR Apache-2.0` | Direct dependency |
| `winit` | 0.30.13 | `Apache-2.0` | Direct dependency |

`Cargo.lock` records the full locked transitive dependency graph. The release
candidate must include the full license texts required by the selected license
for each distributed crate before a public release. The project license
decision is pending, and the repository has no `LICENSE` file as of
2026-12-17. See `DATA_POLICY.md`.
