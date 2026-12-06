# Reader fonts

Without the reader's font, text widths in inkemu differ from the device. This page covers how to supply it. The browser page takes the same BDF files under "Fonts..." (see [In the browser](../getting-started/browser.md)).

`ctx.fonts.small`, `medium` and `large` on the reader are the firmware's built-in bitmap font: line height 20/24/30,
ascent 17/21/26, proportional digits, no kerning. That font is proprietary and is not shipped with inkemu. By
default inkemu draws text in DejaVu Sans, bundled, at the same line heights and ascents (the baseline is drawn at
`y + ascent`); its widths differ from the reader's. Each character advances a whole number of pixels, so `measure`
is the drawn width.

If you have the reader's font as BDF files, point inkemu at them: set `INKEMU_FONTS=DIR`, or pass
`Emu(..., fonts_dir=DIR)`. `DIR` must hold `small.bdf`, `medium.bdf` and `large.bdf`; a missing or broken file stops
the start with an error. From each file inkemu takes:

- `FONT_ASCENT` as `ascent` and `FONT_ASCENT` + `FONT_DESCENT` as the line height (else they come from
  `FONTBOUNDINGBOX`; the line height last from `PIXEL_SIZE`);
- each glyph's `DWIDTH` as its advance and its `BBX`/`BITMAP`, drawn pixel for pixel with the baseline at
  `y + ascent`;
- `DEFAULT_CHAR` for characters the file lacks (the reader draws a box for them).

`measure` is the sum of the advances. The same fonts draw the host's dialogs and toasts. The reader's setting InkApp
→ "Fonts" does not change `ctx.fonts`.
