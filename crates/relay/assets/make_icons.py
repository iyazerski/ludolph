"""Draw Piron's app icons: the Forged Monolith pi mark.

Run: uv run --with pillow --with resvg-py python crates/relay/assets/make_icons.py crates/relay/assets assets site
"""

import io
import subprocess
import sys
import tempfile
from pathlib import Path

import resvg_py
from PIL import Image

GLYPH_PATHS = """\
<path d="M 294 292 L 750 292 C 757 292 762 297 762 304 L 762 348 L 726 384 L 258 384 C 251 384 246 379 246 372 L 246 340 Z" fill="url(#bar)"/>
<rect x="276" y="377" width="444" height="7" rx="3.5" fill="url(#accent)"/>
<path d="M 332 422 C 332 418 335 415 339 415 L 424 415 C 428 415 431 418 431 422 L 431 738 C 431 745 425 751 418 751 L 364 751 L 332 719 Z" fill="url(#leg)"/>
<path d="M 573 422 C 573 418 576 415 580 415 L 665 415 C 669 415 672 418 672 422 L 672 664 L 722 664 C 729 664 735 670 735 677 L 735 718 L 702 751 L 586 751 C 579 751 573 745 573 738 Z" fill="url(#leg)"/>"""


def app_svg() -> str:
    """Home screen and desktop app icon: 80.5% squircle plate matching macOS conventions."""
    return f"""<svg width="1024" height="1024" viewBox="0 0 1024 1024" fill="none" xmlns="http://www.w3.org/2000/svg">
  <defs>
    <linearGradient id="bg" x1="512" y1="100" x2="512" y2="924" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#222836"/>
      <stop offset="48%" stop-color="#121620"/>
      <stop offset="100%" stop-color="#080A0F"/>
    </linearGradient>
    <linearGradient id="rim" x1="512" y1="100" x2="512" y2="924" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#FFFFFF" stop-opacity="0.28"/>
      <stop offset="35%" stop-color="#FFFFFF" stop-opacity="0.08"/>
      <stop offset="100%" stop-color="#FFFFFF" stop-opacity="0.03"/>
    </linearGradient>
    <radialGradient id="glow" cx="512" cy="436" r="300" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#3B82F6" stop-opacity="0.42"/>
      <stop offset="52%" stop-color="#2563EB" stop-opacity="0.14"/>
      <stop offset="100%" stop-color="#2563EB" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="bar" x1="512" y1="292" x2="512" y2="384" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#FFFFFF"/>
      <stop offset="100%" stop-color="#CBD5E1"/>
    </linearGradient>
    <linearGradient id="leg" x1="512" y1="416" x2="512" y2="752" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#F1F5F9"/>
      <stop offset="100%" stop-color="#94A3B8"/>
    </linearGradient>
    <linearGradient id="accent" x1="276" y1="380" x2="720" y2="380" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#60A5FA" stop-opacity="0"/>
      <stop offset="22%" stop-color="#60A5FA" stop-opacity="1"/>
      <stop offset="78%" stop-color="#38BDF8" stop-opacity="1"/>
      <stop offset="100%" stop-color="#38BDF8" stop-opacity="0"/>
    </linearGradient>
    <filter id="shadow" x="180" y="240" width="664" height="584" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
      <feDropShadow dx="0" dy="18" stdDeviation="20" flood-color="#000000" flood-opacity="0.55"/>
    </filter>
    <clipPath id="clip">
      <rect x="100" y="100" width="824" height="824" rx="185"/>
    </clipPath>
  </defs>
  <g clip-path="url(#clip)">
    <rect x="100" y="100" width="824" height="824" rx="185" fill="url(#bg)"/>
    <rect x="100" y="100" width="824" height="824" rx="185" fill="url(#glow)"/>
    <g filter="url(#shadow)">
      {GLYPH_PATHS}
    </g>
    <rect x="102" y="102" width="820" height="820" rx="183" stroke="url(#rim)" stroke-width="4"/>
  </g>
</svg>
"""


def maskable_svg() -> str:
    """Full-bleed icon for Android/PWA maskable launchers, glyph inside the safe zone."""
    return f"""<svg width="1024" height="1024" viewBox="0 0 1024 1024" fill="none" xmlns="http://www.w3.org/2000/svg">
  <defs>
    <linearGradient id="bg" x1="512" y1="0" x2="512" y2="1024" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#222836"/>
      <stop offset="48%" stop-color="#121620"/>
      <stop offset="100%" stop-color="#080A0F"/>
    </linearGradient>
    <radialGradient id="glow" cx="512" cy="448" r="320" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#3B82F6" stop-opacity="0.42"/>
      <stop offset="52%" stop-color="#2563EB" stop-opacity="0.14"/>
      <stop offset="100%" stop-color="#2563EB" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="bar" x1="512" y1="292" x2="512" y2="384" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#FFFFFF"/>
      <stop offset="100%" stop-color="#CBD5E1"/>
    </linearGradient>
    <linearGradient id="leg" x1="512" y1="416" x2="512" y2="752" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#F1F5F9"/>
      <stop offset="100%" stop-color="#94A3B8"/>
    </linearGradient>
    <linearGradient id="accent" x1="276" y1="380" x2="720" y2="380" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#60A5FA" stop-opacity="0"/>
      <stop offset="22%" stop-color="#60A5FA" stop-opacity="1"/>
      <stop offset="78%" stop-color="#38BDF8" stop-opacity="1"/>
      <stop offset="100%" stop-color="#38BDF8" stop-opacity="0"/>
    </linearGradient>
    <filter id="shadow" x="180" y="240" width="664" height="584" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
      <feDropShadow dx="0" dy="18" stdDeviation="20" flood-color="#000000" flood-opacity="0.55"/>
    </filter>
  </defs>
  <rect width="1024" height="1024" fill="url(#bg)"/>
  <rect width="1024" height="1024" fill="url(#glow)"/>
  <g transform="translate(512 512) scale(0.86) translate(-512 -512)" filter="url(#shadow)">
    {GLYPH_PATHS}
  </g>
</svg>
"""


def badge_svg() -> str:
    """Monochrome alpha silhouette for Android push notification badges."""
    return """<svg width="1024" height="1024" viewBox="0 0 1024 1024" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M 230 200 L 810 200 L 810 280 L 750 340 L 170 340 L 170 260 Z" fill="#FFFFFF"/>
  <path d="M 290 385 L 420 385 L 420 820 L 330 820 L 290 780 Z" fill="#FFFFFF"/>
  <path d="M 570 385 L 700 385 L 700 698 L 780 698 L 780 775 L 735 820 L 570 820 Z" fill="#FFFFFF"/>
</svg>
"""


def render(svg_text: str, size: int) -> Image.Image:
    """Rasterize `svg_text` to an RGBA Pillow image at `size`x`size` via resvg."""
    png = resvg_py.svg_to_bytes(svg_string=svg_text, width=size, height=size)
    return Image.open(io.BytesIO(png)).convert("RGBA")


def icns(svg_text: str, path: Path) -> None:
    """Write the Mac app's icon to `path`, each size rasterized directly for `iconutil`."""
    with tempfile.TemporaryDirectory() as tmp:
        iconset = Path(tmp) / "Piron.iconset"
        iconset.mkdir()
        for size in (16, 32, 128, 256, 512):
            render(svg_text, size).save(iconset / f"icon_{size}x{size}.png")
            render(svg_text, size * 2).save(iconset / f"icon_{size}x{size}@2x.png")
        subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(path)], check=True)


def main() -> None:
    """Write phone icons into argv[1], desktop icons into argv[2], and optional site icons into argv[3]."""
    out, desktop = Path(sys.argv[1]), Path(sys.argv[2])
    site = Path(sys.argv[3]) if len(sys.argv) > 3 else None

    home_svg = app_svg()
    for size in (192, 512):
        render(home_svg, size).save(out / f"icon-{size}.png")
    (out / "icon.svg").write_text(home_svg)
    render(maskable_svg(), 512).save(out / "icon-maskable.png")
    render(badge_svg(), 96).save(out / "badge.png")

    if site is not None:
        (site / "icon.svg").write_text(home_svg)
        render(home_svg, 512).save(site / "icon.png")

    icns(home_svg, desktop / "Piron.icns")
    sizes = (16, 24, 32, 48, 64, 128, 256)
    *smaller, largest = [render(home_svg, size) for size in sizes]
    # Bitmap resources avoid loading Windows image codecs before the first frame.
    largest.save(desktop / "Piron.ico", sizes=[(size, size) for size in sizes], append_images=smaller, bitmap_format="bmp")


if __name__ == "__main__":
    main()
