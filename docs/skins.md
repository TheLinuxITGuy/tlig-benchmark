# Popout skins

A skin changes how the popout looks. It is a JSON file and nothing else: it can't run anything.

Put your skins in `~/.local/share/tlig-benchmark/skins/`. A skin is either one file (`mine.json`) or a folder with a `skin.json` and its pictures. Then press the reload button in **Settings, Popout skin**. A skin with the same `id` as a built in one replaces it. If a file has a mistake, a warning sign next to the reload button says what is wrong.

The seven built in skins in [assets/skins](../assets/skins) are good starting points.

```json
{
  "format": 1,
  "id": "night-shift",
  "name": "Night Shift",
  "author": "You",
  "description": "Red dials that are easy on the eyes.",
  "surfaces": { "window": "#120606F2", "tile": "#1E0A0A", "border": "#5A1C1C" },
  "ink": { "primary": "#FFD6D6", "secondary": "#B07A7A", "cpu": "#FF5A5A" },
  "meters": { "style": "gauge", "columns": 2 },
  "quadrants": ["cpu", "memory", "gpu", "thermal"],
  "shape": { "kind": "rectangle" }
}
```

Only `format`, `id` and `name` are required. Colors you leave out come from the app's own theme. Colors are `#RGB`, `#RGBA`, `#RRGGBB` or `#RRGGBBAA`, or `clear`.

| Part | Fields (default) |
|---|---|
| `metrics` | `cornerRadius` (12), `tileCornerRadius` (7), `borderWidth` (1), `padding` (10), `headerGap` (8), `sectionSpacing` (8) |
| `header` | `visible` (true), `title`, `showControls` (true) |
| `surfaces` | `window`, `tile`, `border`, `image`, `imageFit` (`fill`, `fit`, `stretch` or `tile`) |
| `ink` | `primary`, `secondary`, `cpu`, `memory`, `gpu`, `thermal`, `disk`, `network`, `power` |
| `typography` | `size` (12), `monospaced` (false), `heading` (false) |
| `meters` | `style` (`bars`, `gauge`, `graph`, `vertical` or `rows`), `segments` (14), `columns` (2), `unlit` (0.18), `height` (34), `showsGrid` (false) |
| `meters`, gauges only | `startAngle` (135), `sweepAngle` (270), `majorTicks` (6), `arcWidth` (4), `needle` (true) |
| `glow` | `radius`. Zero turns the glow off |
| `quadrants` | Which readings to show, in order: `cpu`, `memory`, `gpu`, `thermal`, `disk`, `network`, `power` |
| `show` | `processes` (true), `processCount` (5), `footer` (true) |
| `shape` | `{"kind": "rectangle"}`, `circle`, `ellipse`, `capsule` or `polygon` |

A polygon takes `sides` (a regular shape) or `points`, a list of `[x, y]` pairs from 0 to 1.

`image` is the name of a PNG, JPEG, GIF or TIFF inside the skin's own folder. Paths that leave the folder are refused.
