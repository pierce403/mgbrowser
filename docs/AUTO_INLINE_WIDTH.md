# Automatic inline widths with horizontal edges

This addendum starts at `43e2c36`. It covers ordinary inline-block,
inline-flex and inline-grid boxes in normal flow whose width is auto
and whose resolved horizontal margins, padding or borders affect the
allocation. It extends the separate [height contract](AUTO_INLINE_HEIGHT.md).
Keep numeric, ratio-derived and keyword widths, inline tables, replaced
boxes and structured buttons on their existing paths. Preserve the
original height matrix, including the edge-free 30 px allocation with
3 px top padding in a 100 px line.

## Sizing

Use the [CSS 2.2 inline-block width rule](https://www.w3.org/TR/CSS22/visudet.html#inlineblock-width)
and the content-only intrinsic measurement. For the covered boxes,
resolve edges from the containing line width. Subtract horizontal
margins, border and padding to find the space for content. Clamp the
available content width to the measured intrinsic range. Apply numeric
or intrinsic maximum and minimum constraints in the existing sizing
box, with the minimum taking precedence. Add each horizontal edge once.
Automatic margins contribute zero. The signed margin box supplies the
line advance. A negative trailing margin can overlap a following box.

Wrapping admission should calculate a width without laying out a second
block. Line metrics and emission use the same border width and the same
containing height. Preserve the original call to block layout at line
depth plus one. Keep measurement free of scene writes, including with
a populated scene. Keep every depth, work, memory and input limit.

## Checks fixed before implementation

- With 16 px text of advance T, 4 px padding, 1 px border and 12 px
  margin on each side, the border width is T + 10 and the next origin
  is T + 34.
- A 30 px child in a 200 px line with 10% left margin, −5% right
  margin, 5% padding per side and 2 px borders starts its parent at
  x=20. The border width is 54, the child starts at x=32 and the next
  origin is 64. At width 300 those values are 30, 64, 47 and 79.
- For all four contexts (block, flex row, flex column and grid), use
  30 px children, 4 px of padding, 1 px border and 5 px margin on
  each side. Two 50 px advances fit at 100 px and wrap at 99 px.
  Verify paint, hit testing and the parent height at multiple scales.
- Check both sizing boxes and conflicting bounds. Keep the existing
  cold and warm depth tests, cache and scene controls. Run both full
  WPT selections with every prior pass and the 949 runnable static
  cases protected. Review both native and CDP input separately.

General intrinsic sizing, vertical writing and baseline algorithms
remain separate work.
