# Font licenses

The app's UI font is **Liberation Sans** (Regular and Bold), bundled in `ui/fonts/` so that Linux,
Windows and macOS render the same face in FemtoVG.

- Version: 2.1.5 (`liberation-fonts-ttf-2.1.5_3`)
- License: SIL Open Font License 1.1
- Copyright: digitized data copyright (c) 2010 Google Corporation with Reserved Font Arimo, Tinos
  and Cousine; copyright (c) 2012 Red Hat, Inc. with Reserved Font Name Liberation.
- Full license text: `ui/fonts/LICENSE-LiberationSans.txt`

## Trials

All trials used the same 1× window and the FemtoVG renderer in Slint 1.19.1. Fonts were installed
on the system for the trial; only Liberation Sans is bundled.

| Font | Version / package | License | Result |
| --- | --- | --- | --- |
| Open Sans | 3.001, `ttf-opensans` | Apache-2.0 | Baseline; soft, low-contrast stems in FemtoVG at 12–17 px |
| Noto Sans | 2026.11.01, `noto-fonts-ttf` | OFL-1.1 | Similar softness to Open Sans |
| DejaVu Sans | 2.37, `dejavu-fonts-ttf` | MIT, Public Domain (Bitstream Vera/Arev) | Crisp, but wider and heavier than the original design |
| Carlito | 20220224, `font-crosextra-carlito-ttf` | OFL-1.1 | Thin and soft |
| Source Sans Pro | 2.045, `source-sans-pro` | OFL-1.1 | Thin, smaller x-height |
| Liberation Sans | 2.1.5, `liberation-fonts-ttf` | OFL-1.1 | Crisp at 12–17 px; closest proportions to the original; adopted and bundled |

The integer-pixel font sizes introduced during the trials are kept: caption 12 px, small 13 px,
body 14 px, count 15 px, title 17 px, drop-target 22 px, add-entry 28 px.
