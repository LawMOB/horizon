# Sinkronisasi upstream resmi — 10 Desember 2026

- Target lokal: `horizon-main/`.
- Dasar resmi: `a94df9a3d0b894a88bb44c990c800b78ab46ae39` (9 Desember 2026).
- Snapshot tujuan: `db95ddea98211f3059c0e2b90275b2900b033b04`.
- Sumber: [GitLab resmi](https://gitlab.com/horizon-rust/horizon/-/tree/db95ddea98211f3059c0e2b90275b2900b033b04).
- Cakupan: 25 commit tanggal 10 Desember, beserta empat commit lanjutan tanggal 9 Desember di antara dasar lokal dan snapshot tujuan. Seluruh 256 file dalam selisih snapshot disinkronkan.
- Metode: arsip resmi dan penggabungan tiga arah, tanpa perintah Git. Metadata `.git` tetap menunjuk dasar lama; gunakan SHA tujuan di catatan ini sebagai dasar pembaruan berikutnya.

## Integrasi port iOS

Enam file kode lokal digabung dengan perubahan resmi:

- `crates/horizon-client-render/src/gfx.rs`: pengecualian API Vulkan HDR pada iOS dipertahankan.
- `crates/horizon-client-render/src/gfx/device.rs`: backend Metal, pesan perangkat Metal, dan test iOS dipertahankan bersama test fallback adapter resmi. Konflik impor test diselesaikan dengan menggabungkan kedua set impor.
- `crates/horizon-client-render/src/gfx/surface_setup.rs`: konfigurasi surface/HDR iOS dipertahankan.
- `crates/horizon-client/src/client_lib.rs`: ekspor modul touch dan keyboard layar dipertahankan.
- `crates/horizon-client/src/game.rs`: Return/Backspace UIKit, gambar kontrol touch, dan penerusan event touch dipertahankan.
- `crates/horizon-client/src/game/runtime/loading_screen.rs`: touch menjadi mouse dipertahankan bersama pemulihan MSAA setelah startup tidak selesai dari upstream.

`THIRD_PARTY_NOTICES.md` memakai notice resmi terbaru dan mempertahankan entri winit iOS serta aset Bedrock. Uraian komponen resmi yang sempat tertimpa notice port lama dipulihkan.

Workflow iOS, packaging, ikon IPA, konfigurasi Cargo iOS, `third_party/winit`, dan aset touch dipertahankan. Tidak ada optimasi eksperimental tambahan dari `horizon-upstream`; folder tersebut tidak dimodifikasi.

## Validasi

- File tanpa perubahan port dibandingkan dengan snapshot tujuan; selisih hasil terhadap snapshot resmi dibatasi pada tujuh file integrasi di atas.
- Hash 250 file port yang tidak terkena delta upstream diperiksa agar tetap sama.
- Sintaks shell packaging/toolchain dan plist iOS diperiksa.
- Build/test Rust, rustfmt, dan build IPA belum dapat dijalankan: Cargo, rustc, rustfmt, serta Xcode tidak tersedia. Uji perangkat tetap diperlukan.

Daftar file: [upstream-sync-2026-12-10-files.tsv](upstream-sync-2026-12-10-files.tsv).

## Commit yang diambil

| SHA | Waktu commit | Perubahan |
| --- | --- | --- |
| [0e841d51](https://gitlab.com/horizon-rust/horizon/-/commit/0e841d519651fdc6775aa1e9949ca476762d4119) | 2026-12-09T14:23:58.000+00:00 | fix(ci): main's verify passes again: rustfmt, a process-starting prepare test, and the 26.2 lan_bot read (horizon-rust/horizon!21535) |
| [d1a2589a](https://gitlab.com/horizon-rust/horizon/-/commit/d1a2589a8f45a02d6399c5926b0ebe75fae7549f) | 2026-12-09T14:23:58.000+00:00 | Merge branch 't3/fix-main-verify' into 'main' |
| [57d683eb](https://gitlab.com/horizon-rust/horizon/-/commit/57d683ebe49b87ab2a420da44bacac216c58e4b2) | 2026-12-09T15:19:18.000+00:00 | Fix license detection for gitlab (horizon-rust/horizon!21536) |
| [7fc2a3d3](https://gitlab.com/horizon-rust/horizon/-/commit/7fc2a3d3f2bdd3dfc1516c8d0e3c92de5fdc02ba) | 2026-12-09T15:19:18.000+00:00 | Merge branch 'rdbtCVS-main-patch-02235' into 'main' |
| [6e51d037](https://gitlab.com/horizon-rust/horizon/-/commit/6e51d0376a684b3b24d0e4e933ef45720230c31a) | 2026-12-10T01:55:11.000+01:00 | fix(ci): sync the launcher lockfile |
| [2d7de4a4](https://gitlab.com/horizon-rust/horizon/-/commit/2d7de4a40936ef2e854046adecc45cf2a5f2fa31) | 2026-12-10T15:03:38.000+01:00 | docs: point the links back to GitHub (#21348) |
| [f52e81bc](https://gitlab.com/horizon-rust/horizon/-/commit/f52e81bc237cdfd02a64f8f6cc4eba12d212e780) | 2026-12-10T15:20:01.000+01:00 | fix(launcher): offer the newest Nightly for this platform (#21301) |
| [96605726](https://gitlab.com/horizon-rust/horizon/-/commit/9660572641b686932ff2b781cfe962604af53d46) | 2026-12-10T15:20:06.000+01:00 | tooling(launcher): build Mac launchers on hosted runners when requested (#21344) |
| [c45db89a](https://gitlab.com/horizon-rust/horizon/-/commit/c45db89a2894a3e12fa2fb77d9e5236fb052cc2f) | 2026-12-10T16:59:28.000+01:00 | fix: restore GitHub help and CI links (#21289) |
| [344a429c](https://gitlab.com/horizon-rust/horizon/-/commit/344a429c388c9df8ef8d377377a67dfe13d8ef94) | 2026-12-10T17:00:51.000+01:00 | docs: credit the authors of the GitLab-period commits (#21416) |
| [c149be2a](https://gitlab.com/horizon-rust/horizon/-/commit/c149be2aa89ce1b3c25d45737f6ca03b7cf27b49) | 2026-12-10T17:10:00.000+01:00 | fix(server): new server installs no longer need GitHub (#21413) |
| [9a34d3b1](https://gitlab.com/horizon-rust/horizon/-/commit/9a34d3b1b58b92eb98d6938d46ab703fd5a587b4) | 2026-12-10T16:15:00.000+00:00 | fix(launcher,prepare): detect CurseForge App installs and report invalid --prism-dir (#21315) |
| [31e0dcb1](https://gitlab.com/horizon-rust/horizon/-/commit/31e0dcb19f0a07c174f200eaa871c925d11162f9) | 2026-12-10T16:15:06.000+00:00 | fix(launcher): refresh Minecraft token on HTTP 401 during account check (#21316) |
| [364072f8](https://gitlab.com/horizon-rust/horizon/-/commit/364072f85f9c1833c6a6c333ed1a1a13795e1044) | 2026-12-10T16:15:13.000+00:00 | bug(launcher): guide players when a manually chosen graphics API crashes on startup (#21311) |
| [35e042e0](https://gitlab.com/horizon-rust/horizon/-/commit/35e042e0c5d914d92bcfeb596a1e414e84e808b8) | 2026-12-10T16:15:19.000+00:00 | bug(rendering): the ender dragon's eyes take entity depth bias and drop face shading (#21370) |
| [232e888f](https://gitlab.com/horizon-rust/horizon/-/commit/232e888f3ea0cb6f412fa7633b1fd80e00afcd76) | 2026-12-10T16:15:24.000+00:00 | bug(render): emit SampleMask as 1-element u32 array in SPIR-V and reset msaa4x on unclean start (#21309) |
| [f0fd6f99](https://gitlab.com/horizon-rust/horizon/-/commit/f0fd6f9985933db755ba11ced2b72a038e7f8a22) | 2026-12-10T16:15:30.000+00:00 | parity(mobs): apply mannequin profile.body and profile.slim skin/model overrides (RD-0023) (#21312) |
| [1708dc16](https://gitlab.com/horizon-rust/horizon/-/commit/1708dc1647eed5309851f9e46578afbb67236ed2) | 2026-12-10T16:24:55.000+00:00 | fix(protocol): support inline ChatType in ChatTypeBound (#21319) |
| [75caf131](https://gitlab.com/horizon-rust/horizon/-/commit/75caf131ca21a132bef67c254ce3265fa097aeb2) | 2026-12-10T16:25:01.000+00:00 | fix(render): add GL/legacy GPU capability guards and hybrid iGPU fallback (#21321) |
| [7da26d0d](https://gitlab.com/horizon-rust/horizon/-/commit/7da26d0d4c98d16b2cfddbdde3ece18d0cde26ba) | 2026-12-10T16:25:07.000+00:00 | perf(chunks): a ticket grid cell's column is a counter, not a divide (#21381) |
| [96fd9c25](https://gitlab.com/horizon-rust/horizon/-/commit/96fd9c25ad1b371652025a2bd7c502fb7d4c9c1c) | 2026-12-10T16:25:13.000+00:00 | perf(core): floor a coordinate in instructions, not a libm call (#21383) |
| [a5184771](https://gitlab.com/horizon-rust/horizon/-/commit/a5184771c24371c09c309d61b5346345b7933ef7) | 2026-12-10T16:23:13.000+00:00 | Fix /compute's condition chance provider and non-finite binomial p (#16973) |
| [c7bbd55d](https://gitlab.com/horizon-rust/horizon/-/commit/c7bbd55d00b170697a696963173e6045df26ece2) | 2026-12-10T16:23:17.000+00:00 | Keep the Nether and the End on a full moon (#16726) |
| [dfb1b94a](https://gitlab.com/horizon-rust/horizon/-/commit/dfb1b94a2db11072070bc2480dfec43e7575ab5d) | 2026-12-10T16:23:22.000+00:00 | fix(native): share render registries between the host and patch (#20206) |
| [c6767728](https://gitlab.com/horizon-rust/horizon/-/commit/c676772842dc101eda5b40eb16cec3b74e01d4a0) | 2026-12-10T16:35:10.000+00:00 | Keep a relative /tp's momentum, wake a sleeper it moves, and stop the item a dimension change interrupts (#16440) |
| [710979f4](https://gitlab.com/horizon-rust/horizon/-/commit/710979f4777ed682768cc7929fff145bcd8116ee) | 2026-12-10T16:54:52.000+00:00 | build(launcher): keep line tables only in debug builds (#21384) |
| [e90807ca](https://gitlab.com/horizon-rust/horizon/-/commit/e90807ca0dd21b5031303066eb12acc47ecb405b) | 2026-12-10T16:51:12.000+00:00 | Fix mouse-bound Toggle Sprint and Toggle Sneak (#21349) |
| [ecd66ceb](https://gitlab.com/horizon-rust/horizon/-/commit/ecd66ceb9fbd322dc701e6f36e5cf6e810586d48) | 2026-12-10T16:51:18.000+00:00 | Keep sculk item block-entity data through placement (#20173) |
| [db95ddea](https://gitlab.com/horizon-rust/horizon/-/commit/db95ddea98211f3059c0e2b90275b2900b033b04) | 2026-12-10T16:51:23.000+00:00 | Match command harness simulation radius to vanilla (#15561) |

## Melanjutkan dan rollback

Gunakan snapshot resmi tujuan sebagai dasar perbandingan untuk pembaruan berikutnya, lalu gabungkan delta baru dengan file lokal yang memiliki port iOS.

Salinan file sebelum sinkronisasi tersedia sementara di `/private/var/tmp/horizon-sync-backup/`. Rollback lengkap memerlukan pemulihan file lama dan penghapusan hanya file berstatus `upstream-new` pada manifest. Direktori sementara dapat dibersihkan sistem dan tidak menjadi cadangan permanen.
