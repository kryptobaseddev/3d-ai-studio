# Bambuly design kit

Open [the guide](index.html) in a browser; it works offline. It includes a model detail study with a real STL download.

## Assets

- [Nozzle B](identity/mark.svg) is the master. Use [ink](identity/mark-ink.svg) or [white](identity/mark-white.svg) for one-color work. Preserve the gap under the nozzle.
- Use the [light](identity/lockup-on-light.svg) or [dark](identity/lockup-on-dark.svg) signature. Both include the outlined wordmark. The app gets its name and tagline from `harness/studio3d/app/brand.json`.
- The app's [icons](../web/public/) include an optically adjusted 16 px favicon, a three-size ICO, an SVG tile, an opaque Apple icon and regular, maskable and one-color PWA icons.
- [Share picture](social/share.html) is the source of what a shared link shows: `web/public/share.jpg` for the app and [github.jpg](social/github.jpg) for this repository's social preview, which is set by hand in GitHub's settings.
- [Nozzle B STL](print/nozzle-b.stl) is one closed solid. Import in millimeters at 50.5 × 54 × 3. Its [render](print/nozzle-b.jpg) illustrates the design. Check the slicer preview for the intended material and printer. No physical print was tested.

## Implementation

The app follows the device with `color-scheme: light dark`, CSS `light-dark()` and two media-specific browser colors. Its manifest has one dark launch background. Keep that behavior. The three preview buttons apply only to this guide. Use the [tokens](ui/tokens.css) in the app stylesheet and keep the browser colors and manifest synchronized. Leave actual filament colors independent.

Use Outfit Variable for product text. Use IBM Plex Mono Medium sparingly for dimensions and identifiers in the guide. Both Latin web fonts ship locally. The runtime can keep its existing monospace fallback. After changing the mark, make the icons in `web/public` again, the construction diagram and the printable badge.

## Rights

The Bambuly name and logo are excluded from the repository’s MIT license. The two bundled fonts retain their individual SIL Open Font Licenses. See [Outfit](fonts/Outfit-OFL.txt) and [IBM Plex Mono](fonts/Plex-OFL.txt). The logo was drawn for Bambuly and uses no printer manufacturer’s artwork.
