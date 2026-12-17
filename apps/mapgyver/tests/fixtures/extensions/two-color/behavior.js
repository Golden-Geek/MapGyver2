/**
 * @param {Array<{id: string, kind: 'color', value: number[]} | {id: string, kind: 'number', value: number}>} controls
 */
export function render(controls) {
  const first = controls.find(({ id }) => id === 'first');
  const second = controls.find(({ id }) => id === 'second');
  const mix = controls.find(({ id }) => id === 'mix');
  if (first?.kind !== 'color' || second?.kind !== 'color' || mix?.kind !== 'number') {
    throw new Error('Two Color requires both colors and a mix amount');
  }
  return first.value.map((value, index) => value * (1 - mix.value) + second.value[index] * mix.value);
}
