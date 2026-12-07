# uBlock Origin

Windows download pages use the unmodified official Chromium build of uBlock
Origin 1.75.0 by Raymond Hill and contributors, licensed under GPL-3.0.

- Release and source: https://github.com/gorhill/uBlock/releases/tag/1.75.0
- Archive: `uBlock0_1.75.0.chromium.zip`
- Archive SHA-256: `393cf95709d1074d4022970e9014e434395c53a822387f1e25f43be97cf4b582`
- Extension source, bundled filters and license: `src-tauri/resources/ublock/`

The extension runs in a separate WebView2 profile used only for mirror download
pages. The launcher and Store do not load it. Linux keeps its manual browser fallback.

# Noto Color Emoji

The Linux AppImages carry Noto Color Emoji (the bitmap build), copyright Google
LLC, licensed under the SIL Open Font License 1.1, taken unmodified from the
build machine's `fonts-noto-color-emoji` package at build time (Ubuntu 24.04's
for the AppImage for newer systems, 22.04's for the one for older systems;
`.github/workflows/release.yml`).

- Source and license: https://github.com/googlefonts/noto-emoji
- In the AppImage: `usr/share/kryoto/fonts/NotoColorEmoji.ttf`

Its WebKit cannot draw the COLRv1 emoji font some distributions install, so it
uses this one instead (`src-tauri/src/display_env.rs`). The .deb and .rpm do not
carry it.

# jpeg-encoder

Screenshots saved as JPEG, and screenshot thumbnails, are written with the
`jpeg-encoder` crate by Volker Ströbel, licensed under MIT or Apache-2.0, and
in part under the IJG license: this software is based in part on the work of
the Independent JPEG Group.

- Source and license: https://github.com/vstroebel/jpeg-encoder
