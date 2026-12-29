The morning bake sheet for `Saturday` shows 48 rolls. Pick `Front counter` and the total drops to 36. The other dozen belong to `Market stall`. Both orders use the same dough, so `Mix together` gives the baker one batch.

**Reading the bake sheet**
- **`Ctrl+A`:** select every visible tray, including any below the fold.
- **Batch size:** drag the handle to add a tray at a time. The flour weight changes as you drag.
- **The "missing" dozen:** the filter applies to the packing list too. Open `Orders` and clear the `stall` filter before printing labels for the whole kitchen. A small loaf icon beside each order tells you which dough it uses.

**Counting rolls**
- **Tray totals:** the mixer needs enough dough for four trays of twelve.
    - Three trays carry the flag `pack_for_front_counter_before_the_first_collection_of_the_day` (`counter`) and one carries `keep_whole_tray_for_delivery_to_the_saturday_market_stall` (`market`).
    - The little numbers beside `rolls_reserved_for_early_collection_at_the_front_counter` and `rolls_available_for_walk_in_sales_after_opening` add up to 36. Both counts come from the same `counter` orders.
- **Flour:** at 50 g per roll, the full batch takes 2.4 kg of `strong white`.
- **Seeds:** sprinkle only the two trays with a sunflower on the label.
- **Bags:** allow six small bags for the counter and one large bag for the stall.

**Before printing**
- Check the collection date above the list.
- Choose `labels::paper::small` for bags of six.
- Leave `Price` blank for prepaid orders.
- Fold each label over the top of the bag so the name faces out.

See [bake-sheet.md](/workspace/bakery/guides/bake-sheet.md) for the mixer weights and [packing.md](/workspace/bakery/guides/market/packing.md) for a sketch of the folded label.
