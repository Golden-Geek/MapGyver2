async function synchronize() {
	const observations = [];
	for (let i = 0; i < 8; i++) {
		const before = performance.now();
		const response = await fetch('/clock', { cache: 'no-store' });
		if (!response.ok) throw new Error('Could not correlate page clock with receiver QPC');
		const qpc = Number(await response.text());
		observations.push({ before, qpc, after: performance.now() });
	}
	return observations;
}

export async function recordFrameTiming(canvas, draw) {
	document.querySelector('form').remove();
	canvas.width = Math.round(innerWidth * devicePixelRatio);
	canvas.height = Math.round(innerHeight * devicePixelRatio);
	if (canvas.width !== 1920 || canvas.height !== 1080) {
		throw new Error(`Unexpected drawing buffer ${canvas.width}×${canvas.height}`);
	}
	// Keep painting during the startup handshake and warmup. Stop retaining timing rows after the
	// sample, but let in-flight frames reach the receiver before sending the retained source cohort.
	let frame = 0;
	const frames = [];
	let begin = Infinity;
	let end = Infinity;
	requestAnimationFrame(function paint() {
		const beforeDraw = performance.now();
		frame++;
		draw(frame, 3);
		if (beforeDraw >= begin && beforeDraw < end) frames.push({ frame, beforeDraw });
		requestAnimationFrame(paint);
	});
	const { warmupMs, sampleMs } = await (await fetch('/start', { cache: 'no-store' })).json();
	const openingClock = await synchronize();
	begin = performance.now() + warmupMs;
	end = begin + sampleMs;
	await new Promise((resolve) => setTimeout(resolve, sampleMs + warmupMs + 500));
	const closingClock = await synchronize();
	const response = await fetch('/frames', {
		method: 'POST',
		body: JSON.stringify({ begin, end, openingClock, closingClock, frames })
	});
	if (!response.ok) throw new Error('Frame cohort was not retained');
}
