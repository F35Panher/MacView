# MacView

MacView is a native Rust/egui image viewer using eframe's wgpu backend. It has no web runtime. Image decoding and the one-before/two-after cache run on a two-thread Rayon pool; decoded buffers are converted to RGBA and held only for the current sliding window. On Apple Silicon, the target's baseline NEON feature enables zune's NEON SIMD paths.

## Contributing and license

Contributions are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md) for development and pull request guidance. MacView is licensed under Apache-2.0; see [LICENSE](LICENSE) and [NOTICE](NOTICE).

## Run

```sh
cargo run --release -- /path/to/photo.jpg
```

## Build a macOS app bundle

The packaging script creates `target/package/MacView.app` and a ZIP containing the app:

```sh
MACVIEW_ARCH=arm64 ./scripts/package-macos.sh
```

For a universal Apple Silicon + Intel build, install both Rust targets and package with:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
MACVIEW_ARCH=universal ./scripts/package-macos.sh
```

Before distributing, set `MACVIEW_BUNDLE_ID` to a unique reverse-DNS identifier under a domain you control. Sign with a **Developer ID Application** certificate and notarize through Apple using a notarytool Keychain profile:

```sh
MACVIEW_BUNDLE_ID=org.yourcompany.macview \
MACVIEW_SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
MACVIEW_NOTARY_PROFILE=MacViewNotary \
MACVIEW_ARCH=universal \
./scripts/package-macos.sh
```

Replace the example bundle ID and signing identity with your own. The script signs with hardened runtime, submits the app archive for notarization, staples the accepted ticket to the app, and writes the final ZIP. It does not store credentials; configure the notarytool Keychain profile once on your Mac. Apple’s [notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) covers Developer ID certificates and credential setup.

An unsigned local build can be created without Apple signing credentials, but it is for development/testing—not recommended for public downloads. The app bundle currently has no custom `.icns` icon or Finder/Dock “open file” delegate. CLI paths, the native Open dialog, the in-window path field, and window drag-and-drop are supported.

## Mac App Store security build

`Entitlements.plist` enables App Sandbox and read/write access only to files or folders the user selects. It does not enable network, camera, microphone, or broad filesystem access. The selected-file read/write entitlement is needed for opening images and moving the selected image to Trash. In the sandbox, CLI and typed paths are best-effort; they do not grant access to arbitrary locations.

The Mac App Store packaging script builds both Apple Silicon and Intel targets, signs nested Mach-O code from the inside out with Hardened Runtime, signs the app with the entitlements, embeds the provisioning profile, and creates a signed installer package. Configure an explicit App Store provisioning profile and both signing identities locally; no credentials or profiles should be committed:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
MACVIEW_BUNDLE_ID=org.yourcompany.macview \
MACVIEW_APP_SIGN_IDENTITY="YOUR_APP_SIGNING_IDENTITY" \
MACVIEW_INSTALLER_IDENTITY="YOUR_INSTALLER_SIGNING_IDENTITY" \
MACVIEW_PROVISION_PROFILE="/path/to/MacView.provisionprofile" \
./scripts/package-mas.sh
```

The app's entitlements are applied to the top-level app signature; nested code receives Hardened Runtime without inheriting unnecessary entitlements. Mac App Store distribution uses its provisioning/signing and App Store submission flow, not the Developer ID notarization workflow above. A custom App Store icon and the remaining App Store metadata/review requirements still need to be supplied.

## Source releases

The **Source release** GitHub Actions workflow runs formatting, tests, Clippy, and a release build on macOS, then creates a `vX.Y.Z` tag and GitHub Release from `main`. Run it from the Actions tab and enter the version from `Cargo.toml` (currently `0.1.0`). It rejects mismatched versions and tags that already exist. GitHub automatically attaches source archives; this workflow does not publish an unsigned Mac app binary. Signed and notarized app downloads can be added after the Developer ID and notarization credentials are configured.

## Dependency security

`cargo-audit` is a CLI tool, not an application dependency. Install the same pinned version used by CI and run it locally with:

```sh
cargo install cargo-audit --locked --version 0.23.0
cargo audit
```

The [Cargo audit workflow](.github/workflows/cargo-audit.yml) checks dependency changes on pushes and pull requests and runs weekly to catch newly published RustSec advisories. It audits the committed `Cargo.lock`; do not add advisory ignores without documenting why they do not affect MacView. `cargo deny check advisories bans licenses sources` can also be used with a project-approved `deny.toml` policy.

Prioritize untrusted-input parsers (`zune-image` and its JPEG/PNG/WebP/HEIC/TIFF/BMP/PSD codec crates, plus `kamadak-exif`), native window/GPU/dialog code (`eframe`, `wgpu`, `winit`, `rfd`, `muda`), and filesystem effects (`trash`). The project currently disables default features on its larger UI/decoder dependencies and explicitly enables the image formats it supports; keep that feature set intentional and review it whenever formats or UI capabilities change.

Opening a file indexes supported images in its parent folder using a case-insensitive natural filename sort. Supported extensions: JPEG, PNG, WebP, HEIC/HEIF, TIFF, BMP, and PSD.

The toolbar provides Open, Previous/Next, Rotate Left/Right, 🗑 Delete to Trash, Show/Hide Folder, and Show/Hide Info buttons. The folder sidebar lists every indexed image in natural order; select any filename to view it directly. Use **Open Folder…** to browse to a folder, or enter an image/folder path in the Path field and choose **Open Path** (press Enter; `⌘L` focuses the field).

On macOS, the app installs a native menu bar with **MacView, File, Edit, View, and Help** menus. The same menus are also available inside the app window.

## Keys and gestures

| Input | Action |
| --- | --- |
| `⌘O` | Open image with the native file picker |
| `⌘L` | Focus the direct image/folder path field |
| Right Arrow / Space | Next image |
| Left Arrow | Previous image |
| `R` / `L` | Rotate clockwise / counter-clockwise |
| `H` / `V` | Flip horizontally / vertically |
| Delete / Backspace / `⌘Backspace` | Move image to Trash and advance |
| `I` | Toggle filename, dimensions, size, zoom, and available EXIF details |
| `F` / `1` | Fit to window / actual physical-pixel size |
| `+` / `-`, wheel, trackpad pinch | Zoom |
| Drag | Pan |
| Enter / `⌘⌃F` | Toggle fullscreen |
| Escape | Hide HUD, or exit fullscreen |

Zoom is represented as physical display pixels per source pixel. For a Retina scale factor `p`, an image is drawn in egui points at `image_pixels * zoom / p`; Fit computes `min(viewport_points * p / image_pixels)`. When zooming at a cursor offset `c` from the viewport center, pan is updated to `c - (c - pan) * (new_zoom / old_zoom)`, preserving the source pixel under the pointer.

## macOS integration notes

The window accepts file drops, `rfd` uses the native macOS file picker, and `muda` installs the native macOS menu bar. Finder/Dock file-open delegation is not implemented yet; use CLI file opening, the in-app path field, the Open dialog, or drop an image onto the window.
