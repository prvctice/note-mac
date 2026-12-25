// Film the visual on screen as a video export does (src/core/film.ts), in the page, without the native side. Resolves one
// row a frame: the centre's colour, and `read` (an expression on `canvas`) as it was when the frame was captured.
export async function filmFrames(page, seconds, read = 'null', {fps = 30, height = 360} = {}) {
  return page.eval(`(async () => {
    const {filmStage} = await import('/src/core/film.js'), rows = [];
    const c = document.createElement('canvas'); c.width = 64; c.height = 36;
    const g = c.getContext('2d', {willReadFrequently: true});
    await filmStage().run({width: ${height * 16 / 9}, height: ${height}, fps: ${fps}, frames: ${Math.round(seconds * fps)}, events: []}, {
      draw(canvas) {
        g.drawImage(canvas, 0, 0, 64, 36);
        const [r, green, b] = g.getImageData(32, 18, 1, 1).data;
        rows.push({colour: r > 170 && green < 90 && b < 90 ? 'red' : b > 170 && r < 90 && green < 90 ? 'blue' : '', at: ${read}});
      }, async next() {}});
    return rows;
  })()`);
}
