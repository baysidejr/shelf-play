# Build the Home screen

This is the hands-on test for milestone M1: build the Stadia Home screen in Theme Studio, starting from a
blank page. Please don't copy the finished theme file. If something can't be done in Studio, or takes a
trick, that is a finding worth reporting.

1. Open **Theme editor** in Settings on the TV, or Theme Studio from the start menu, or run `tools/studio.sh` in the repository.
   Choose **New**, name the theme `stadia` and start with a blank page.
2. Add the controls below in order. Click one under **Add a control**, or drag it onto the page. Then set
   its name, position and properties on the right. You can also drag a control or its corners. Dragging
   snaps to 8 pixels, and holding Alt turns that off. The arrow keys move it by 1 pixel. Hold Shift to
   pick several controls, then line them up on the right.
3. Select a control and drag one of its orange arrows onto another control. That sets where the remote
   goes. Dropping an arrow on an empty spot removes the link.
4. Select `play` and turn on **Focus starts here**.
5. Click an empty spot to see the theme's own settings. Set **Accent** to `#E53935`,
   **Corner** to 12, **Font** to Google Sans Flex and **Grow Percent** to 2, and turn on **Ambient**.
6. Choose **Try it**. Arrows move, Enter is OK and Escape is Back.

Studio saves each change by itself. The list under the page names anything that still needs fixing.

## Controls

| Name | Kind | X, Y, width, height | Properties |
|---|---|---|---|
| `nav` | Navigation bar | 56, 56, 1480, 64 | Items: Home, Games, Movies, Store, Disc, Cartridges, Settings |
| `art` | Image | 80, 152, 1296, 552 | Preset: Cover; Bind: Selection Backdrop; Radius: 12 |
| `title` | Text | 80, 608, 1040, 96 | Preset: Title Plate; Bind: Selection Title; Font Size: 38; Fill: #000000; Opacity: 70; Radius: 12 |
| `play` | Button | 668, 474, 120, 120 | Label: Play; Preset: Glow Circle; Action: Launch Selection |
| `heading` | Text | 80, 728, 980, 56 | Label: Your Library; Preset: Heading; Font Size: 34 |
| `all` | Button | 1160, 728, 216, 56 | Label: See All; Preset: Outline; Action: Open Games |
| `shelf` | Collection | 80, 800, 1296, 224 | Preset: Shelf; Bind: Library Recent; Action: Open Details; Columns: 3; Gap: 24; Update Selection: on |
| `next` | Button | 1408, 152, 432, 208 | Label: Play next; Preset: Status; Bind: Selection Next; Action: Open Next |
| `story` | Button | 1408, 384, 432, 192 | Label: Game history; Preset: Status; Bind: Selection Story; Action: Open History |
| `disc` | Button | 1408, 600, 432, 200 | Label: Disc; Preset: Status; Bind: Device Disc; Action: Open Disc |
| `cart` | Button | 1408, 824, 432, 200 | Label: Cartridge; Preset: Status; Bind: Device Cartridge; Action: Open Cartridges |
| `clock` | Text | 1600, 68, 240, 48 | Preset: Heading; Bind: Clock Time; Font Size: 30; Align: Right |

## Focus links

| From | Up | Down | Left | Right |
|---|---|---|---|---|
| `nav` |  | `play` |  |  |
| `play` | `nav` | `shelf` |  | `next` |
| `all` | `play` | `shelf` | `shelf` | `disc` |
| `shelf` | `play` |  |  | `all` |
| `next` | `nav` | `story` | `play` |  |
| `story` | `next` | `disc` | `play` |  |
| `disc` | `story` | `cart` | `all` |  |
| `cart` | `disc` |  | `shelf` |  |
