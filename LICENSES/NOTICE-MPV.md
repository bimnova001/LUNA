# NOTICE — libmpv (dynamically linked)

LUNA bundles **`libmpv-2.dll`** (and `libmpv.dll.a`/headers for building only), **dynamically
linked**, not statically linked into LUNA.

- **libmpv / mpv** is **LGPLv2.1+**. mpv itself is licensed under the **GNU Lesser General Public
  License version 2.1 or (at your option) any later version**. A full copy is in
  `LICENSES/LGPL-2.1.txt`. mpv's own `LICENSE` + list of licenses is upstream.
- **NOT a GPL build.** `pwsh tools/fetch-mpv.ps1 -Lgpl` fetches a documented **LGPLv2.1+**
  `mpv-dev-lgpl-x86_64-*.7z` build from `zhongfly/mpv-winbuild`, which disables
  LGPLv2.1+-incompatible packages and statically links **ffmpeg under LGPLv3**. LUNA's
  `Test-MpvLgplMarker` is a **best-effort marker scan, NOT proof** of no-GPL linkage.
- **The default `pwsh tools/fetch-mpv.ps1` (no `-Lgpl`) downloads a GPL shinchiro dev build for
  LOCAL testing only — it MUST NOT be shipped.**
- **Corresponding source / build recipe (LGPL source offer).** The exact `libmpv-2.dll` shipped is
  built by a third party; **the corresponding source code, build recipe, and any patches** are
  available from:
  - `https://github.com/zhongfly/mpv-winbuild` (release tag matching the asset used; e.g.
    `mpv-dev-lgpl-x86_64-<date>-git-<sha>.7z`, retained ~30 days; `sha256.txt` provided upstream)
  - mpv source: `https://github.com/mpv-player/mpv`
  - LGPL patch applied by the builder: `zhongfly/mpv-winbuild` `compile-lgpl-libmpv.patch`
  We will provide corresponding source on request for at least three years. **LUNA does not assert
  a complete legal review.**
- **You may** replace `libmpv-2.dll` with a compatible LGPLv2.1+ build; it is a separate library
  under its own license, not covered by LUNA's MIT license.
- **"I'm not a lawyer and can't guarantee that I've disabled all LGPL-incompatible packages, use at
  your own risk."** (zhongfly). **A legal review of the shipped artifacts is required before public
  distribution.**

## ffmpeg / ffprobe

`ffmpeg.exe` / `ffprobe.exe` are bundled (optional; import-time thumbnailing; falls back cleanly)
for Windows. **Their exact license + corresponding source are NOT verified by LUNA**; the packager
must confirm `C:\ffmpeg\bin` (or `-FfmpegDir`) provenance and ship ffmpeg's license + source
notice. If ffmpeg is absent, thumbnailing falls back cleanly.
