# iOS native mods

Place native mod bundles (`*.hnmod`) directly in this directory. The iOS
workflow discovers every bundle and checks that all bundles target the
upstream Horizon source revision configured in
`.github/workflows/ios-build.yml`, as well as the same `horizon-mixins`
revision. This source revision is deliberately separate from the Git `HEAD`
of the iOS fork, since commits that only add build files or mod bundles do not
change the Horizon source baseline. Update the configured revision when the
Horizon source baseline changes.

The workflow builds the pinned `horizon-mixins` CLI from the local source
archive `horizon-mixins-e59da9094f0c-patched-52eaeef7cac1-src.tar.gz`, so the
build does not fetch the tool from GitHub. It extracts and compiles that
archive on the macOS runner. Update the archive and expected revision in the
workflow together when changing the bundle Mixins pin. The Linux ARM64 binary
in `native/tools/` is not used by the macOS IPA runner.

Before applying mods, the workflow copies the checkout to a temporary input
tree and materializes the repository's `CLAUDE.md -> AGENTS.md` documentation
symlink as a regular file. The source checkout itself is left untouched. The
mixin tool rejects symlinks in staged input, and this documentation link is
unrelated to the waypoint mod.

The workflow applies extracted bundles to a separate temporary source tree
before compiling the IPA. A failed validation or mixin application stops the
build, and the workflow uploads `native-mods-build.log` with the reason.

A source package in a subdirectory (such as `waypoints/`) is a regular Horizon
native mod project. The iOS bundle step does not compile or inject those source
packages; it only accepts `.hnmod` bundles placed directly in this directory.
