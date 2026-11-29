# iOS native mods

Place native mod bundles (`*.hnmod`) directly in this directory. The iOS
workflow discovers every bundle automatically, checks that all bundles target
the checked-out Horizon revision and the same horizon-mixins revision, then
applies them in a temporary source tree before compiling the IPA.

A failed compatibility or mixin check stops the workflow and uploads
`native-mods-build.log` with the reason. This directory is intentionally kept
separate from the game source; the workflow never edits the checkout in place.
