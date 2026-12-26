# Third-Party Licenses and Notices

ClearTerm is licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)** (see [LICENSE](LICENSE)).

ClearTerm builds upon the following open-source crates and runtime/toolchain components, all of which are fully compatible with GNU GPLv3:

## Direct Rust Dependencies

| Crate | Version | License (SPDX) | Source |
| :--- | :--- | :--- | :--- |
| `vte` | 0.13.1 | `Apache-2.0 OR MIT` | Alacritty project (`crates.io`) |
| `unicode-width` | 0.2.3 | `MIT OR Apache-2.0` | unicode-rs (`crates.io`) |
| `windows` | 0.58.0 | `MIT OR Apache-2.0` | Microsoft `windows-rs` (`crates.io`) |
| `windows-core` | 0.58.0 | `MIT OR Apache-2.0` | Microsoft `windows-rs` (`crates.io`) |

## Transitive Rust Dependencies

### Runtime-Linked Crates
| Crate | Version | License (SPDX) |
| :--- | :--- | :--- |
| `arrayvec` | 0.7.9 | `MIT OR Apache-2.0` |
| `utf8parse` | 0.2.2 | `Apache-2.0 OR MIT` |
| `windows-result` | 0.2.0 | `MIT OR Apache-2.0` |
| `windows-strings` | 0.1.0 | `MIT OR Apache-2.0` |
| `windows-targets` | 0.52.6 | `MIT OR Apache-2.0` |
| `windows_aarch64_gnullvm` / `windows_aarch64_msvc` / `windows_i686_*` / `windows_x86_64_*` | 0.52.6 | `MIT OR Apache-2.0` |

### Build-Time / Procedural Macro Crates
| Crate | Version | License (SPDX) |
| :--- | :--- | :--- |
| `proc-macro2` | 1.0.109 | `MIT OR Apache-2.0` |
| `quote` | 1.0.47 | `MIT OR Apache-2.0` |
| `syn` | 2.0.119 | `MIT OR Apache-2.0` |
| `unicode-ident` | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` |
| `vte_generate_state_changes` | 0.1.2 | `Apache-2.0 OR MIT` |
| `windows-implement` | 0.58.0 | `MIT OR Apache-2.0` |
| `windows-interface` | 0.58.0 | `MIT OR Apache-2.0` |

## Language Runtime & Operating System Libraries

- **Rust Standard Library (`std`, `core`, `alloc`)**: Dual-licensed under `MIT OR Apache-2.0` (both GPLv3-compatible).
- **Windows OS System Libraries & MSVC / Windows SDK**: Standard operating system DLLs (`kernel32.dll`, `user32.dll`, `gdi32.dll`, `comctl32.dll`, `ole32.dll`, `oleaut32.dll`, `imm32.dll`, `uiautomationcore.dll`, Universal C Runtime) and toolchain components (`rc.exe`, MSVC import libraries) fall under the **System Libraries** exception in Section 1 of the GNU General Public License v3.0.
