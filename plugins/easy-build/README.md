# Ez-Builer

Copy and import presets, Move, pickup, replace Furnis and use tools to easily build your rooms

Open **Plugins → Ez-Builer → Open** or type `:easy` in a room you can edit.
If you also use Building Tools, disable it first to avoid overlapping shortcuts.

## Copy a build

1. In **Presets → Save**, choose **Area** and click two opposite corners. You can also select individual items or choose **Save whole room**.
2. Save with a name to keep the preset in your local library. Leave the name blank for a temporary copy that lasts until the next copy or restart.
3. In **Library**, click a preset name, choose **Last copy** or import JSON with **From clipboard**.
4. Position and rotate the preview. Check the furniture requirements and confirm the paste. You need the items in your inventory or access to them through Builders' Club.

If a trigger or WIRED setup pauses, fix the problem in the room, close the WIRED editor and choose **Retry** to continue from that step. Some links require matching variables and add-ons in the destination room.

## Build tools

| Tool | What to do |
| --- | --- |
| Move | Select items, a type, a stack or an area. Preview a move or rotate a duplicate. |
| Pick up | Preview the room with the selection hidden. Go back to adjust it or confirm pickup. |
| Replace | Swap each selected piece for a single item or a pattern. For example, replace a 2 × 2 tile with four colored blocks. |
| Placing tools | Apply the properties you enable, such as height, rotation, state or color, on click or drop. |

Use **Settings** to choose your furniture source and stack tile. Automatic stacking defaults to a 4 × 4 tile. Keep a spare available and leave space for it.

## Before you confirm

Ez-Builer processes furniture and WIRED in sequence. Closing the window lets a confirmed job continue. Type **`:stopbuild`** to halt it. Changes already accepted by the room stay in place. There is no undo, and picking up furniture can break WIRED links.

Presets are stored locally under the existing `easy-build` plugin ID. Clipboard import and export run when you request them. Check for private text and WIRED settings before sharing a preset.

## Credits

Created by -Shenlon from the Building Tools project with coding assistance from Codex. The icon, axis controls, key images and remove button come from that project. The warehouse lookup table contains Habbo furniture class, type and Builders' Club offer IDs. See the [Rustbbo license](LICENSE-rustbbo.txt) for the SDK.
