import { execFile } from 'node:child_process';
import { join } from 'node:path';
import { promisify } from 'node:util';

export async function videoFile(directory, name, first, second, durations = [1.5, 3]) {
	const file = join(directory, name);
	await promisify(execFile)(
		'ffmpeg',
		[
			'-hide_banner',
			'-loglevel',
			'error',
			'-f',
			'lavfi',
			'-i',
			`color=${first}:s=160x120:r=24:d=${durations[0]},format=rgb24`,
			'-f',
			'lavfi',
			'-i',
			`color=${second}:s=160x120:r=24:d=${durations[1]},format=rgb24`,
			'-filter_complex',
			'[0:v][1:v]concat=n=2:v=1:a=0,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p[clip]',
			'-map',
			'[clip]',
			'-c:v',
			'libx264',
			'-colorspace',
			'bt709',
			'-color_range',
			'tv',
			'-color_trc',
			'iec61966-2-1',
			file
		],
		{ windowsHide: true, timeout: 25000 }
	);
	return file;
}
