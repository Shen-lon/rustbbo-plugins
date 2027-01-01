# Ezbuilder

Export and import room presets, move or pick up a group of furni, replace items with a single piece or a pattern, and trace WIRED connections.

Choose **Plugins → Ezbuilder → Open** or type `:ez`, `:easybuilder` or `:ezbuilder`.
Ezbuilder follows your hotel language and supports English, Spanish, Portuguese, German, French, Italian, Dutch, Finnish and Turkish.

## Copy a build

1. In **Presets → Save**, pick individual items or use **Area** to select two opposite corners. Both clicked tiles count, even when they are on the same large piece. Choose **Save selection** to copy those items or **Save whole room** to copy everything.
2. Your picks stay highlighted while you enter a name. Save with a name to keep the preset in your local library, or leave it blank for a temporary copy that lasts until the next copy or restart.
3. In **Library**, click a preset name or choose **Last copy**. To import a G-Preset JSON file, copy its contents and choose **From clipboard**.
4. Position and rotate the preview. Check the furniture requirements and confirm the paste. You need editing rights and access to the items through your inventory or Builders' Club.

WIRED inspection rights let you read the WIRED setup when copying. **Keep outside links** preserves WIRED links to furniture outside the preset in the original room. In another room, Ezbuilder automatically skips those links and shows a note in the preview. Your saved preset and Library setting stay unchanged.

Ezbuilder ignores protected and negative furniture states when copying, pasting, duplicating, moving and replacing items. This also applies to grids, WIRED snapshots and Placing tools. State 0 is valid for editable items. Height, rotation and color still apply. **Force state** stays on for the next editable item.

Paste and Duplicate use the saved furniture states. To set states directly, turn on **Settings → WIRED Inspect**. This requires WIRED editing rights and the room's `@state` variable. The setting starts off and resets when you leave the room.

If a trigger or WIRED setup pauses, fix the problem in the room, close the WIRED editor and choose **Retry** to continue from that step. Some links require matching variables and add-ons in the destination room.

### When Habbo rejects a WIRED save

Ezbuilder shows the WIRED name, tile and Habbo’s explanation in chat and in the pause window. For a parked trigger, the arrow points from its current tile to its final tile. A variable name or placeholder helps identify stacked boxes. Choose **Show error code** to see the original code when available.

**Retry** resends the saved settings. If a placeholder name is blank in the preset, retrying sends the same blank name. Choose **Skip** to leave that box in the room and configure it manually after the paste. For future pastes, name the placeholder in the source room, choose its variable and save the preset again.

### Missing variable links

When a link is missing, the pause shows the variable name and type when known, along with the first affected WIRED and its destination tile. The panel explains what **Skip** will leave unconfigured. Chat reports how many WIREDs were skipped.

Choose **Retry** after restoring the missing variable or add-on. Ezbuilder reads the room’s variable list again. **Skip** leaves only the WIREDs that need that missing link unconfigured. Other variables still link, including ones you chose to reuse. If only one generated field is missing, its parent and other fields remain available.

If the entire room variable list is unavailable, try **Retry** first. Skipping without a complete list leaves all remaining settings that require variable links unconfigured. Other settings continue and triggers still move.

### Duplicate variable names

If the room rejects a variable name because it already exists, Ezbuilder pauses and shows the name and WIRED class. The new box stays in the room without settings. Choose how to handle the WIREDs that use it.

- **Skip linked WIREDs** skips the settings that depend on this variable, including its generated fields. Other WIREDs continue normally. Triggers still move and may activate incomplete stacks.
- **Use existing variable** links those WIREDs to the room variable without changing its definition. This option appears only for one exact match by name and class. For example, a room variable cannot use a user variable with the same name.

If the room list is unavailable or the match is ambiguous, choose Check again after fixing the problem. Ezbuilder checks the chosen ID again before linking. If it changed, you get another choice.

## Library and previews

Click the **pencil** to rename a preset. Spaces become dashes and the file keeps its .json extension. The new name must be different and unused. Ezbuilder verifies the copy before removing the old name. Renaming needs enough free plugin storage for a second copy.

Click the **two pages** to copy the saved JSON to your clipboard. This works without opening a preview. The **red cross** opens a delete confirmation.

**Refresh list** clears your search and any cached preview, then reads the files Rustbbo has loaded. Rustbbo 1.4 loads external file changes at startup. Restart it after editing the data folder or use **From clipboard** immediately.

**Advanced information** starts closed. Open it for dimensions, furniture and WIRED counts, inventory and BC totals, outside links, and available trigger and stack tile coordinates. Warnings and placement controls stay visible when you collapse it.

**Furniture names** come from the hotel’s catalog. You can search **Force inventory by type** by name or class code. If a name is missing, Ezbuilder shows the code. Presets and WIRED links keep their original identifiers.

**Fade windows while picking** is on by default in Settings. Point into the room while selecting furniture, aiming a move, placing a preset or picking a sample. Rustbbo fades all themed windows to 65% opacity together. Point back at a window, finish picking or cancel to restore the usual appearance. Fading leaves mouse clicks on windows active.

During a Move preview, a lamp that switches on and off keeps the same ghost and the original stays hidden. Moving, turning or raising the preview lets the ghost use the latest state Ezbuilder has seen. State changes alone no longer interrupt Move. If an original moves, turns, changes height or ownership, or disappears, check the selection again.

**ETA** shows estimated minutes and seconds left in the current phase. It starts at **--:--** and updates after the first timed step. Pausing clears the estimate. Setup times and hotel replies can change the pace.

## WIRED tools

Open **WIRED tools** with WIRED inspection rights. All four switches start off. For a single item, hover to preview links or click to keep them visible. Click an empty tile to return to hovering.

| Switch | What you see |
| --- | --- |
| Link WIRED to its selection | Blue lines from a box to the furniture in either of its selection lists. |
| Link WIRED to variable box | Gold lines to the local boxes that define the variables it uses. Imported variables point to the local reference. |
| Link furni to WIRED | Pink lines from a piece of furniture to the boxes that select it. |
| Show all connections | Blue furniture links and gold variable links across the room, even without a selection. |

The last two options share a room-wide scan. Links appear as boxes reply. Choose **Retry missing boxes** for unanswered requests or **Refresh links** after someone edits the setup. Use **Previous links** and **Next links** to browse more than 500 lines. Only you see the lines and highlights.

Close the window to keep inspecting the room. Turn off all four switches to hide links. Leaving the room or using `:abort` clears the connections and switches the tools off.

## Build tools

| Tool | What to do |
| --- | --- |
| Move | Select items, a type, a stack or an area. Move the selection or choose **Duplicate** to preview a copy. |
| Pick up | Preview the room with the selection hidden. Go back to adjust it or confirm pickup. |
| Replace | Swap each selected piece for a single item or a pattern. For example, replace a 2 × 2 tile with four colored blocks. |
| Placing tools | Apply the properties you enable, such as height, rotation, state or color, on click or drop. |

Ezbuilder highlights up to 5,000 selected pieces. If the selection is too scattered to group within Rustbbo's 2,000 paint rules, the panel shows how many pieces are highlighted. Move, Pick up and Save keep the full selection. Large moves are planned in batches. The preview can show up to 5,000 ghosts, and the move plan includes pieces beyond that display limit.

New installations start with **Prefer Builders' Club**. Ezbuilder uses inventory when BC cannot supply a piece. Updates keep your saved choice. You can change it under **Settings → Furniture source**. Automatic stacking defaults to a 4 × 4 tile. Keep a spare available and leave space for it.

Ezbuilder asks Rustbbo which furniture the connected hotel can lend in the current room. It uses the class code saved in the preset, so a block exported on Habbo.com can use the local Builders’ Club offer on Habbo.fr. This works for Paste, Duplicate, Replace and automatic stack tiles. You can leave the BC catalog closed.

Open **Advanced information** to see how many pieces will come from each source. With **Prefer Builders' Club**, Ezbuilder reserves free BC slots for pieces you cannot supply yourself first. For example, if you need 10 identical blocks, own 3 and have 5 free BC slots, the preview lists **2 missing**. With **Builders' Club only**, it lists **5 missing** unless you force that type to come from inventory.

If the preview says **BC allowance unconfirmed**, the hotel has yet to confirm your usage or limit. The BC total is an estimate. Check your inventory, room rights and BC allowance, then use **Check again** on the missing furniture screen. If a drop needs approval, answer the hotel prompt before retrying.

Open a preset in **Presets → Library**. With **Prefer Builders' Club** or **Builders' Club only**, choose **Force inventory by type**. Search by class name, select the types you want to supply yourself and click **Done**. You need all copies of each selected type, even for a partial paste. Add missing items and choose **Check again**, or clear the selection. This choice applies to the current paste only.

After **Paste here**, a WIRED preset may briefly show **Preparing the stack tile**. Ezbuilder tracks room changes throughout placement and state adjustments. For large inventories, it checks quantities by type and looks up each item just before placing it. You can choose **Stop pasting** during preparation.

Before configuring WIREDs, Ezbuilder tries to place one temporary `wf_cnd_has_var` per occupied trigger tile from your chosen source. Triggers sharing a tile share one condition. If no spare is available, setup continues. After moving the triggers, Ezbuilder returns the extra conditions it placed.

If a confirmed item disappears, choose **Continue** to skip it and the remaining WIRED settings that need it. Check any links already saved. **Stop pasting** leaves the remaining triggers parked.

When setup finishes, Ezbuilder moves the remaining triggers to their saved positions, even after a skip. Skipped settings can leave a WIRED stack incomplete when its trigger activates. Use **Retry** to fix a failed step before continuing.

In someone else’s room, Ezbuilder can use a temporary Builders’ Club stack tile if the hotel lets you borrow it. To use an existing tile there, choose one you own.

If a temporary stack tile hasn’t appeared after five seconds for BC or eight seconds for inventory, check the indicated spot and answer any Builders’ Club prompt. If the tile is still missing, place one outside the work area. Choose its size and click **Done**. Ezbuilder checks the room without sending a second drop.

When you open **Replace** with no selection, both **Items** and **Area** are off. Click the selected option again to stop picking. You can place a stack tile from inventory or Builders’ Club even with a picker on.

**Replace & pick up originals** collects each unstackable original just before placing its replacement. Ezbuilder waits for the room to confirm pickup. A failed placement can leave that spot empty. Other originals stay until Ezbuilder verifies the replacements. **Place only** keeps every original unless you confirm pickup separately.

Protected pieces such as `cine_tile` keep their default state. With **Force original state** on, each editable piece uses the original’s state when available. If the original is protected or its state is negative, the new piece keeps its default state. Turn the option off to use the sampled states.

Room owners and group admins can return Builders’ Club items through **Pick up** and **Replace & pick up originals**. Deselect other players’ personal furniture first. If pickup is blocked, Ezbuilder shows the reason.

Pick up and Replace continue when an original only changes state. For example, picking up one tile can switch the tile next to it. Ezbuilder checks the next item again and pauses if it moved, turned or disappeared. Losing building rights stops the operation.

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

## Recover a failed placement

During Paste, Duplicate or Replace, check the furniture name, class, source, tile and height in the pause message. **Prefer inventory** uses your copies first in placement order. **Prefer Builders' Club** uses eligible loans first. If a drop fails, you can choose how to proceed.

- **Retry** checks for a late arrival. It sends a placement only if the original request never went out.
- **Use inventory** can replace a failed BC loan with a spare copy under **Prefer Builders' Club**. Copies needed later stay reserved.
- **Use Builders' Club** can replace a failed inventory drop under **Prefer inventory** when the hotel can lend that exact type.
- **Skip** continues without that piece. **Stop pasting** ends the job and leaves completed changes in place.

BC normally gets five seconds to confirm a drop. Answer any BC prompt in Rustbbo. A matching warning extends the wait to 45 seconds, followed by five seconds after approval. Before switching sources after a sent request, Ezbuilder waits two seconds and checks again. A late match cancels the switch. The hotel can still process the earlier request, so inspect the tile if confirmation remains unclear.

**Remember my choice for this paste** applies the same decision to later ordinary failures from that source. Each new piece still tries the preferred source first. A remembered retry or switch runs once per piece. The choice clears on the next paste. Inventory-only, BC-only and forced inventory choices stay in effect.

## Recovery choices

**Retry** checks the current step after you fix it. **Recheck** looks for a reply or matching item without sending the request again. A late move, placement or pickup can still arrive. **Skip** advances past that item. If several pieces match a drop, Ezbuilder leaves them unlinked and does not pick one for you.

**Trigger area blocked** lets you clear the spot and retry, or choose **Continue anyway**. While still in preview, **Review placement** lets you move the area. A temporary condition may be unavailable. Continuing can activate unfinished WIREDs even when a condition is present.

Skipping a trigger drop or move can leave a trigger on the temporary tile. Skipping an unconfirmed condition can leave it in the room. Check the area when the paste ends. Ezbuilder returns only its confirmed temporary conditions.

**Leave in place** ends a failed return of a stack tile or snapshot furniture. You may need to put it back manually. Skipping an interrupted placement can also leave furniture out of place.

If the room or building rights change, Ezbuilder stops the operation. Start again in the correct room. When copying, a failed variable lookup also offers **Save without WIRED settings** to keep the boxes and their positions.

## Contribute

Visit [Shen-lon/Ezbuilder](https://github.com/Shen-lon/Ezbuilder) for the plugin source, tests and [contribution guide](https://github.com/Shen-lon/Ezbuilder/blob/main/CONTRIBUTING.md). You can fork the project and submit a pull request for review there.

## Credits

Created by -Shenlon from the Building Tools project with coding assistance from Codex. The icon, axis controls, key images and remove button come from that project. The author supplied both room screenshots, which show the earlier Easy Build interface. See the [Rustbbo license](LICENSE-rustbbo.txt) for the SDK.
