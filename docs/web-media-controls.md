# Web Media page controls

Web pages can expose controls by calling `window.goldenWebControls.register` from the main document.
Use a stable `id` for each control and choose a `label` for the Inspector. Open **Page Parameters**
in the Web Channel Inspector or the **Web Interaction** panel. Choose **Discover Page Parameters**
if the page has yet to open. Add controls individually or choose **Add All**. Each added control is
a Golden Parameter on the Web Channel and can be edited from the Inspector or driven through Golden
automation.

```html
<script>
  let intensity = 0.5;
  let showGrid = true;

  function draw() {
    document.documentElement.style.setProperty('--intensity', intensity);
    document.documentElement.classList.toggle('grid', showGrid);
  }

  draw();
  window.goldenWebControls?.register([
    { id: 'intensity', label: 'Intensity', type: 'number', default: 0.5, min: 0, max: 1 },
    { id: 'grid', label: 'Show grid', type: 'boolean', default: true },
  ], (id, value) => {
    if (id === 'intensity') intensity = value;
    if (id === 'grid') showGrid = value;
    draw();
  });
</script>
```

Call `register` once per document with up to 32 controls. Apply your initial defaults when the page
starts. MapGyver calls the callback with the control ID and value when an added parameter is applied.
The optional call lets the page use its defaults in an ordinary browser.

| `type` | Value | Optional limits |
| --- | --- | --- |
| `boolean` | `true` or `false` | |
| `integer` | A signed 32-bit integer | Inclusive `min` and `max` |
| `number` | A finite number | Inclusive `min` and `max` |
| `point2d` | An `[x, y]` array of two finite numbers | Inclusive `[x, y]` arrays for `min` and `max` |
| `text` | A string | `maxLength` up to 512 Unicode characters |
| `select` | One of the strings in the required `options` array | Up to 16 distinct choices |

IDs can contain up to 64 ASCII letters, digits, hyphens, and underscores. Keep the same ID and type
across page revisions for controls that serve the same purpose. Authored values are saved in the
project and applied after reload or reopening when the same page declares the matching controls.
Remove individual controls or choose **Clear All** to restore their page defaults. Changing the Web
Channel's URL or HTML file clears the exposed parameters.

MapGyver exposes a `point2d` control as a single Vec2 Parameter. A page that takes normalized
hand positions can declare `{ id: 'left-hand', label: 'Left Hand', type: 'point2d', default: [0.3, 0.5], min: [0, 0], max: [1, 1] }`.
The callback receives both coordinates together. The page defines the coordinate convention.

## Live texture input

Set **Texture Input** on a Web Channel to a Media or a specific Channel. The page's main
document can subscribe to the live feed. The callback receives 96 × 64 sRGB `ImageData` with
transparent regions composited over black. It receives `null` until the first frame and when
the source becomes unavailable. The returned function removes the subscription.

```js
const context = document.querySelector('canvas').getContext('2d');
const unsubscribe = window.goldenWebTexture?.subscribe((frame) => {
  if (frame) context.putImageData(frame, 0, 0);
  else context.clearRect(0, 0, context.canvas.width, context.canvas.height);
});
```

Live frames are delivered while a Screen or preview uses the Web Channel. The feed is scoped
to the configured page origin. A source that depends on the receiving Web Channel is rejected
as feedback.
