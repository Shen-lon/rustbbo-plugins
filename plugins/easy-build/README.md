# Ezbuilder

Export and import room presets, move or pick up a group of furni, and replace items with a single piece or a pattern.

Choose **Plugins → Ezbuilder → Open** or type `:ez`, `:easybuilder` or `:ezbuilder`.
Ezbuilder follows your hotel language and supports English, Spanish, Portuguese, German, French, Italian, Dutch, Finnish and Turkish.

## Copy a build

1. In **Presets → Save**, pick individual items or use **Area** to select two opposite corners. Both clicked tiles count, even when they are on the same large piece. Choose **Save selection** to copy those items or **Save whole room** to copy everything.
2. Your picks stay highlighted while you enter a name. Save with a name to keep the preset in your local library, or leave it blank for a temporary copy that lasts until the next copy or restart.
3. In **Library**, click a preset name or choose **Last copy**. To import a G-Preset JSON file, copy its contents and choose **From clipboard**.
4. Position and rotate the preview. Check the furniture requirements and confirm the paste. You need editing rights and access to the items through your inventory or Builders' Club.

WIRED inspection rights let you read the WIRED setup when copying. **Keep outside links** preserves links to furniture outside the preset when copying and pasting within the same room.

Paste and Duplicate use the saved furniture states. To set states directly, turn on **Settings → WIRED Inspect**. This requires WIRED editing rights and the room's `@state` variable. The setting starts off and resets when you leave the room.

If a trigger or WIRED setup pauses, fix the problem in the room, close the WIRED editor and choose **Retry** to continue from that step. Some links require matching variables and add-ons in the destination room.

## Build tools

| Tool | What to do |
| --- | --- |
| Move | Select items, a type, a stack or an area. Move the selection or choose **Duplicate** to preview a copy. |
| Pick up | Preview the room with the selection hidden. Go back to adjust it or confirm pickup. |
| Replace | Swap each selected piece for a single item or a pattern. For example, replace a 2 × 2 tile with four colored blocks. |
| Placing tools | Apply the properties you enable, such as height, rotation, state or color, on click or drop. |

Ezbuilder highlights up to 5,000 selected pieces. If the selection is too scattered to group within Rustbbo's 2,000 paint rules, the panel shows how many pieces are highlighted. Move, Pick up and Save keep the full selection. Large moves are planned in batches. The preview can show up to 5,000 ghosts, and the move plan includes pieces beyond that display limit.

New installations start with **Prefer Builders' Club**. Ezbuilder uses inventory when BC cannot supply a piece. Updates keep your saved choice. You can change it under **Settings → Furniture source**. Automatic stacking defaults to a 4 × 4 tile. Keep a spare available and leave space for it.

If a temporary stack tile hasn’t appeared after eight seconds, check the indicated spot and any Builders’ Club prompt. If the tile is still missing, place one outside the work area. Choose its size and click **Done**. Ezbuilder checks the room without sending a second drop.

When you open **Replace** with no selection, both **Items** and **Area** are off. Click the selected option again to stop picking. You can place a stack tile from inventory or Builders’ Club even with a picker on.

**Replace & pick up originals** collects each unstackable original just before placing its replacement. Ezbuilder waits for the room to confirm pickup. A failed placement can leave that spot empty. Other originals stay until Ezbuilder verifies the replacements. **Place only** keeps every original unless you confirm pickup separately.

Protected pieces such as `cine_tile` keep their default state. In a mixed pattern, **Force original state** still applies to each editable piece. Turn it off to use the states you sampled.

Pick up and Replace continue when an original only changes state. For example, picking up one tile can switch the tile next to it. Ezbuilder still stops if the next piece moves, turns, changes owner or disappears.

If a replacement appears while Ezbuilder is still confirming it, give it a moment to check the room. If the operation pauses, choose **Retry** to check again without dropping a duplicate. Ezbuilder leaves the original in place when it cannot identify a unique replacement.

If a new item requires empty floor, Replace identifies the blocked item and tile. Clear the space and place that item separately. Water patches and `fball_gate` now follow normal placement rules.

## Position a move, paste or duplicate

Select the furniture in **Move**, then click **Adjust position**. The handles appear at the original position with a brief mouse hint. Click X or Y to move along that axis, or Z to adjust height with stacking enabled. Move the mouse and click again to pin the preview. You can also click a floor tile directly or type offsets in the preview. You can change the six movement shortcuts on the plugin page.

The sliders start open. Choose **Hover to move** to follow the cursor and **Use axes to move** to pin the preview. **Reset** returns the group to its starting position. With stacking on, **Advanced** reveals **Pick stack tile** and the tile details. Choose **Move here** to apply the preview or **Cancel move** to discard it.

| Default keys | Action |
| --- | --- |
| Left / Right | Move one tile along X. |
| Up / Down | Move one tile along Y. |
| Page Up / Page Down | Raise or lower the preview by 0.01 with stacking enabled. |
| Esc | Cancel the current preview or picker. |

Tap for one step or hold to repeat after a short delay. Releasing any key stops the repeat. After 12 seconds, release and press again to continue.

When pasting or duplicating a mixed group, a Z offset moves the stackable pieces. Rollers and other floor-only pieces keep their original height relative to the destination floor. A red preview marks an occupied footprint. Clear the space or choose another tile before confirming.

[Moving a group](pictures/1-move.png) · [Saving a room](pictures/2-save.png)

## Before you confirm

Ezbuilder processes furniture and WIRED in sequence. Closing the window lets a confirmed job continue. Type **`:abort`** to stop all Ezbuilder activity. Other plugins can also respond to this command. Changes already accepted by the room stay in place. There is no undo, and picking up furniture can break WIRED links.

Presets are stored locally under the existing `easy-build` plugin ID. Clipboard import and export run when you request them. Check for private text and WIRED settings before sharing a preset.

## Credits

Created by -Shenlon from the Building Tools project with coding assistance from Codex. The icon, axis controls, key images and remove button come from that project. The author supplied both room screenshots, which show the earlier Easy Build interface. The warehouse lookup table contains Habbo furniture class, type and Builders' Club offer IDs. See the [Rustbbo license](LICENSE-rustbbo.txt) for the SDK.
