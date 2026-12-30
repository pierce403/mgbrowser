# Inline-block text baselines

This addendum starts at `c435d70` and extends the [atomic inline
height contract](AUTO_INLINE_HEIGHT.md). It covers ordinary horizontal
inline-blocks with baseline alignment, visible overflow and direct
in-flow text lines, including wrapped text and inline descendants.
Keep the existing line height and font metrics within each text line.

## Layout rule

Use the [CSS 2.2 last-line rule](https://www.w3.org/TR/CSS22/visudet.html#propdef-vertical-align).
Take the last text line's baseline during normal layout. Include the
top margin, border and padding in the distance from the box's start.
A relative offset moves the visual result only. On a line with a
participating label, align a clipped or empty peer by its bottom
margin edge. Include any surrounding text and its strut. Combine the
maximum distance above the shared baseline with the maximum distance
below it, even when they come from different boxes.

Preserve the previous controls for lines without participating text,
including empty and zero-line-height boxes, signed advances, floats,
percentage sizing and the existing depth and work charges. Leave the
other vertical alignment modes and the export of baselines from inner
flex, grid, table and nested block formatting contexts for separate
work. No changes to font shaping, dependencies, worker limits, test
inputs or viewport.

## Checks fixed before implementation

- A 14 px label alongside a 22 px label in a 46 px tall box starts at
  y=8. Its link and background occupy [8,22) at scales 1, 1.25 and 2.
- A 12 px label next to one 16 px line starts at y=4. A second line,
  from a break or wrapping, moves it to y=20. Empty or hidden-overflow
  content in a 56 px box with 6 px bottom margin uses y=50. Change
  width and overflow live and check each result.
- A 54 px tall box with 12 px text next to 22 px text needs a 64 px
  line. Check both horizontal directions, top edges and a relative
  offset. Regular 16 px text alongside a 70 px badge with 10 px text
  places the badge at y=6 and the next line at y=76.
- Retain all original private allocation, cold and warm measurement,
  scene, depth and worker tests. Run both frozen WPT lanes and inspect
  changed pixel evidence. Check native X11 and CDP input separately.

## Extension after the first regression gate

The first full run lost both protected single-item flex comparisons.
The references juxtapose direct text and a block after an absolutely
positioned sibling. Both inline-block and inline-flex need real text
baselines for this comparison. Keep both prior passes mandatory.

- Propagate the last real line through ordinary in-flow blocks in the
  absence of floats. Include earlier block heights and collapsed
  margins. Ignore absolute siblings, empty trailing blocks and relative
  shifts. A 4 px top edge, 8 px spacer, 3 px gap and two 16 px lines
  put the baseline at 47 and the 12 px peer at y=35.
- Use the [flex container first baseline](https://www.w3.org/TR/css-flexbox-1/#flex-baselines)
  from final allocation for horizontal writing when actual text supplies
  a baseline. Keep the adapter's source order, alignment participation,
  work limits, no-paint measurement and anonymous-item boundaries.
  With a 3 px margin, 2 px border, 4 px top padding and 18 px text,
  the 12 px peer starts at y=15 for a block, row or column.
- With 14 and 22 px items, a 10 px peer starts at y=4. Giving the larger
  item an earlier order or aligning both items by baseline moves that
  peer to y=12. Preserve empty and zero-height control cases. General
  baseline synthesis and vertical writing remain outside this increment.
- For nested rows, take the baseline from the allocated row, preserving
  the first line's packing and the selected item's position. In a 64 px
  centered column, a 24 px row and an 8 px sibling leave 16 px above.
  The row's 4 px top edge and 20 px text put a 10 px peer at y=30.
  Keep both wrap and wrap-reverse comparison requirements.
