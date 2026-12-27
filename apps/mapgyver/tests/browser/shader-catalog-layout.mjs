import assert from 'node:assert/strict';

export function readSearchField(search) {
	return search.evaluate((field) => {
		const style = getComputedStyle(field);
		return {
			fontFamily: style.fontFamily,
			fontSize: style.fontSize,
			fontWeight: style.fontWeight,
			lineHeight: style.lineHeight,
			height: style.height,
			padding: style.padding,
			background: style.backgroundColor,
			border: style.border,
			radius: style.borderRadius
		};
	});
}

export async function verifyShaderCatalogLayout(library) {
	const layouts = await library.evaluate((panel) => {
		const catalog = panel.querySelector('.entries.grid');
		const toolbar = panel.querySelector('.gc-panel-toolbar');
		const cards = [...catalog.querySelectorAll('li[draggable]')];
		const rootFontSize = parseFloat(getComputedStyle(document.documentElement).fontSize);
		const previousStyle = panel.style.cssText;
		try {
			return [
				[7, 11],
				[14, 14],
				[19, 14],
				[36, 24]
			].map(([width, height]) => {
				panel.style.inlineSize = `${width}rem`;
				panel.style.blockSize = `${height}rem`;
				const rowTop = cards[0].getBoundingClientRect().top;
				return {
					width,
					toolbarFits: toolbar.scrollWidth <= toolbar.clientWidth + 1,
					columns: cards.filter((card) => card.getBoundingClientRect().top === rowTop).length,
					scrolls: catalog.scrollHeight > catalog.clientHeight,
					boundedWidth: cards.every(
						(card) => card.getBoundingClientRect().width <= rootFontSize * 10 + 1
					),
					expands: cards[0].getBoundingClientRect().width > rootFontSize * 7.25 + 1,
					intact: cards.every((card) => {
						const bounds = card.getBoundingClientRect();
						const cover = card.querySelector('.cover').getBoundingClientRect();
						const label = card.querySelector('.entry-label');
						const title = label.getBoundingClientRect();
						const style = getComputedStyle(label);
						return (
							Math.abs(cover.height - (cover.width * 9) / 16) <= 1 &&
							title.top >= cover.bottom - 1 &&
							title.bottom <= bounds.bottom + 1 &&
							title.height >= parseFloat(style.lineHeight) &&
							parseFloat(style.fontSize) <= rootFontSize * 0.76 &&
							style.whiteSpace === 'nowrap' &&
							style.textOverflow === 'ellipsis'
						);
					})
				};
			});
		} finally {
			panel.style.cssText = previousStyle;
		}
	});
	assert.deepEqual(
		layouts.map(({ columns }) => columns),
		[1, 1, 2, 4],
		JSON.stringify(layouts)
	);
	assert(
		layouts.every(
			({ toolbarFits, scrolls, boundedWidth, intact }) =>
				toolbarFits && scrolls && boundedWidth && intact
		),
		JSON.stringify(layouts)
	);
	assert(
		layouts.slice(1).every(({ expands }) => expands),
		JSON.stringify(layouts)
	);
	return layouts;
}
