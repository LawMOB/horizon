# Integration into horizon-main

Imported from the local `horizon-upstream/third_party/winit`, whose UIKit fork came
from `horizon-pocket-edition-ios` revision
`f18849350d337192a985d97c397d875d57787ffd`, on 2026-12-10.
This integration note is the only changed vendor file; the other 197 supplied files
retain their original bytes. The crate version remains 0.30.13.

Root `Cargo.toml` patches crates.io to this directory and excludes it from workspace
membership. `Cargo.lock` retains the official dependency versions and removes only
winit's registry source and checksum so Cargo resolves the local package.

The import supplies UIKit window/view sizing and input support, including physical
keyboard events and relative hardware mouse input. Apple's public GameController
framework is linked by winit for the hardware mouse path. Scene support is available
when the application's plist declares a scene manifest; legacy clients retain the
notification and `initWithFrame` path.

The fork also contains Pocket's Android input-hook extension. No android-activity
or libadrenotools fork is imported, and no Android call site is changed by this
integration. File-import and exit-request polling remain application-level APIs.

This import does not bring the former port's renderer changes, GPU culling,
MetalFX, thermal governor, or game-loop frame pacing. Those are separate from the
window/input backend. Official `horizon-main` rendering dependencies are retained.

See [IOS_PATCHES.md](IOS_PATCHES.md) for the original archive checksum and UIKit
patch details, and [LICENSE](LICENSE) for winit's Apache-2.0 license. Provenance is
also recorded in the repository's `THIRD_PARTY_NOTICES.md`.

Retire this override after an upstream winit release supplies equivalent UIKit
behavior and physical-device tests confirm rendering, touch, background/resume,
and hardware input.
