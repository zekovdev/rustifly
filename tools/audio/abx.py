"""Blind comparison of two Rustifly modes using the listener's own stereo WAV."""
import argparse
import io
import math
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import tempfile
import wave

import numpy as np
from dsp_source import copy_dsp

HERE = Path(__file__).resolve().parent
MODES = ('pure', 'studio', 'immersive')


def pcm(source, seconds):
    with wave.open(str(source), 'rb') as wav:
        rate, width = wav.getframerate(), wav.getsampwidth()
        if not (32000 <= rate <= 192000 and width in (2, 3) and wav.getnchannels() == 2):
            raise ValueError('Use 16/24-bit stereo PCM, 32 to 192 kHz')
        raw = wav.readframes(rate * seconds)
    if width == 2:
        x = np.frombuffer(raw, '<i2').astype('f8') / 32768
    else:
        lo, mid, hi = np.frombuffer(raw, 'u1').reshape(-1, 3).astype('i4').T
        x = ((lo | (mid << 8) | (hi << 16)) << 8) / 2147483648
    if not x.size or not np.any(x):
        raise ValueError('Choose a non-silent excerpt')
    return rate, x


def render(rate, x, modes, preset):
    with tempfile.TemporaryDirectory() as name:
        dest = Path(name)
        copy_dsp(HERE.parents[1], dest)
        shutil.copyfile(HERE / 'modes.rs', dest / 'modes.rs')
        exe = dest / ('modes.exe' if os.name == 'nt' else 'modes')
        subprocess.run(['rustc', '--edition=2024', '-O', dest / 'modes.rs', '-o', exe], check=True)
        for mode in modes:
            data = subprocess.check_output([exe, str(rate), mode, str(preset)], input=x.astype('<f8').tobytes())
            y = np.frombuffer(data, '<f8')
            if y.size != x.size or not np.isfinite(y).all():
                raise RuntimeError('Invalid DSP output')
            if mode == 'pure' and y.tobytes() != x.astype('<f8').tobytes():
                raise RuntimeError('Pure null test failed')
            yield y


def rms(x):
    return float(np.sqrt(np.mean(np.square(x.astype('f8')))))


def match(pair):
    levels = [rms(x) for x in pair]
    if min(levels) == 0:
        raise ValueError('Empty reference')
    normalized = [x / level for x, level in zip(pair, levels)]
    peak = max(float(np.max(np.abs(y))) for y in normalized)
    # Attenuate both together. Never raise either input, leave >=3 dB of headroom.
    target = min(min(levels), 10 ** (-3 / 20) / peak, 10 ** (-20 / 20))
    packed = [np.rint(y * target * 8388608).astype('<i4') for y in normalized]
    difference = abs(20 * math.log10(rms(packed[0]) / rms(packed[1])))
    if difference > 0.01:
        raise ValueError('Unable to match RMS within 0.01 dB')
    print(f'Stereo RMS mismatch after 24-bit conversion: {difference:.6f} dB')
    return packed


def encode(data, rate):
    stream = io.BytesIO()
    with wave.open(stream, 'wb') as wav:
        wav.setparams((2, 3, rate, 0, 'NONE', ''))
        wav.writeframes(data.view('u1').reshape(-1, 4)[:, :3].tobytes())
    return stream.getvalue()


def listen(modes, clips, count):
    import winsound
    correct = 0
    preference = [0, 0, 0]
    for trial in range(count):
        a, x = secrets.randbelow(2), secrets.randbelow(2)
        keys = {'a': a, 'b': 1-a, 'x': x}
        print(f'Trial {trial+1}/{count}')
        while True:
            command = input('Play [a/b/x], answer [xa/xb], quit [q] > ').strip().lower()
            if command in keys:
                winsound.PlaySound(clips[keys[command]], winsound.SND_MEMORY)
            elif command in ('xa', 'xb'):
                correct += keys[command[-1]] == x
                break
            elif command == 'q':
                return
        while True:
            vote = input('Which did you prefer? [a/b/tie] > ').strip().lower()
            if vote in ('a', 'b', 'tie'):
                preference[keys.get(vote, 2)] += 1
                break
    p = sum(math.comb(count, k) for k in range(correct, count+1)) / 2**count
    print(f'ABX identification: {correct}/{count}, one-sided binomial p={p:.6g}')
    print('Preference:', dict(zip([*modes, 'tie'], preference)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('--pair', nargs=2, choices=MODES, default=['pure', 'immersive'])
    parser.add_argument('--seconds', type=int, default=8, choices=range(1, 31))
    parser.add_argument('--trials', type=int, default=16, choices=range(1, 101))
    parser.add_argument('--preset', type=int, default=0, choices=range(20))
    parser.add_argument('--listen', action='store_true', help='Enable interactive Windows playback')
    args = parser.parse_args()
    rate, x = pcm(args.source, args.seconds)
    matched = match(list(render(rate, x, args.pair, args.preset)))
    clips = [encode(y, rate) for y in matched]
    if clips[0] == clips[1]:
        print('Matched clips are identical.')
    elif args.listen:
        listen(args.pair, clips, args.trials)
    else:
        print('Silent check passed. Use --listen to start a blind session on Windows.')


if __name__ == '__main__':
    main()
