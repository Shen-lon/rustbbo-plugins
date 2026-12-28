# Ezbuilder

Export and import room presets, move or pick up a group of furni, and replace items with a single piece or a pattern.

Choose **Plugins → Ezbuilder → Open** or type `:ez`, `:easybuilder` or `:ezbuilder`.
Ezbuilder follows your hotel language and supports English, Spanish, Portuguese, German, French, Italian, Dutch, Finnish and Turkish.

## Copy a build

1. In **Presets → Save**, pick individual items or use **Area** to select two opposite corners. Choose **Save selection** to copy those items or **Save whole room** to copy everything.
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

Ezbuilder highlights up to 5,000 selected pieces. If the selection is too scattered to group within Rustbbo's 2,000 paint rules, the panel shows how many pieces are highlighted. **Save selection** still includes every selected piece. Move has a separate limit of 300 pieces.

Use **Settings** to choose your furniture source and stack tile. Automatic stacking defaults to a 4 × 4 tile. Keep a spare available and leave space for it.

## Position a move, paste or duplicate

Click a destination tile, use the X, Y and Z handles or type coordinates in the preview. You can also change the six movement shortcuts on the plugin page.

| Default keys | Action |
| --- | --- |
| Left / Right | Move one tile along X. |
| Up / Down | Move one tile along Y. |
| Page Up / Page Down | Raise or lower the preview by 0.01 with stacking enabled. |
| Esc | Cancel the current preview or picker. |

Tap for one step or hold to repeat after a short delay. Releasing any key stops the repeat. After 12 seconds, release and press again to continue.

When pasting or duplicating a mixed group, a Z offset moves the stackable pieces. Water patches and other floor-only pieces keep their original height relative to the destination floor. A red preview marks an occupied footprint. Clear the space or choose another tile before confirming.

[Moving a group](pictures/1-move.png) · [Saving a room](pictures/2-save.png)

## Before you confirm

Ezbuilder processes furniture and WIRED in sequence. Closing the window lets a confirmed job continue. Type **`:abort`** to stop all Ezbuilder activity. Other plugins can also respond to this command. Changes already accepted by the room stay in place. There is no undo, and picking up furniture can break WIRED links.

Presets are stored locally under the existing `easy-build` plugin ID. Clipboard import and export run when you request them. Check for private text and WIRED settings before sharing a preset.

## Credits

Created by -Shenlon from the Building Tools project with coding assistance from Codex. The icon, axis controls, key images and remove button come from that project. The author supplied both room screenshots, which show the earlier Easy Build interface. The warehouse lookup table contains Habbo furniture class, type and Builders' Club offer IDs. See the [Rustbbo license](LICENSE-rustbbo.txt) for the SDK.
