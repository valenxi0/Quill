// The floating page title is a slab of glass: what slides under it blurs, and
// bends at the edges with a hint of colour fringing. The bend is an SVG
// displacement map drawn for the title's exact size.

const RADIUS = 14;
const BLUR = 5;
/** How wide the bent edge is, px. */
const BEVEL = 17;

/** Red and green say how far to shift each pixel sideways and down; 128 is not at all. */
function displacementMap(width: number, height: number) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const g = canvas.getContext("2d")!;
  const image = g.createImageData(width, height);
  for (let j = 0; j < height; j++) {
    for (let i = 0; i < width; i++) {
      const x = i + 0.5 - width / 2;
      const y = j + 0.5 - height / 2;
      const ax = Math.abs(x) - (width / 2 - RADIUS);
      const ay = Math.abs(y) - (height / 2 - RADIUS);
      const ox = Math.max(ax, 0);
      const oy = Math.max(ay, 0);
      const corner = Math.hypot(ox, oy);
      const inside = RADIUS - corner - Math.min(Math.max(ax, ay), 0);
      const [nx, ny] = corner > 0 ? [ox / corner, oy / corner] : ax > ay ? [1, 0] : [0, 1];
      const edge = Math.max(0, Math.min(1, 1 - inside / BEVEL));
      const bend = 1 - Math.sqrt(1 - edge * edge);
      image.data.set([128 - Math.sign(x) * nx * bend * 127, 128 - Math.sign(y) * ny * bend * 127, 128, 255], (j * width + i) * 4);
    }
  }
  g.putImageData(image, 0, 0);
  return canvas.toDataURL();
}

/** An SVG filter for a title this size. Each colour bends a little differently. */
export function lensFilter(id: string, width: number, height: number) {
  const scale = Math.min(110, height * 1.1);
  const channel = (name: string, k: number, row: 0 | 1 | 2) => {
    const keep = [0, 1, 2, 3].map((r) => (r === 3 ? "0 0 0 1 0" : r === row ? [0, 1, 2, 3, 4].map((c) => (c === row ? 1 : 0)).join(" ") : "0 0 0 0 0"));
    return `<feDisplacementMap in="blurred" in2="map" scale="${scale * k}" xChannelSelector="R" yChannelSelector="G" result="bent-${name}"/>
      <feColorMatrix in="bent-${name}" values="${keep.join(" ")}" result="${name}"/>`;
  };
  return `<filter id="${id}" x="0" y="0" width="${width}" height="${height}" filterUnits="userSpaceOnUse" primitiveUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
    <feGaussianBlur in="SourceGraphic" stdDeviation="${BLUR}" result="blurred"/>
    <feImage href="${displacementMap(width, height)}" x="0" y="0" width="${width}" height="${height}" preserveAspectRatio="none" result="map"/>
    ${channel("red", 1, 0)}${channel("green", 0.93, 1)}${channel("blue", 0.86, 2)}
    <feBlend in="red" in2="green" mode="screen" result="warm"/>
    <feBlend in="warm" in2="blue" mode="screen"/>
  </filter>`;
}
