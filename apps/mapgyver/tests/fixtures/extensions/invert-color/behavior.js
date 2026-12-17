/** @param {readonly number[]} rgba */
export function invert([red, green, blue, alpha]) {
  return [1 - red, 1 - green, 1 - blue, alpha];
}

export default {
  /** @param {{ features: { bind(id: string, handler: typeof invert): void } }} context */
  activate(context) {
    context.features.bind('invert', invert);
  },
};
