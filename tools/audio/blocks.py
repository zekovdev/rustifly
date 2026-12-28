"""Rebuild Rustifly before/after offline block timings. Writes CSV to stdout."""
from pathlib import Path
import argparse
import os
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
REFERENCE = os.environ.get('RUSTIFLY_BASELINE', 'HEAD')


def read(name, old):
    file = f'src/{name}.rs'
    if old:
        return subprocess.check_output(['git', 'show', f'{REFERENCE}:{file}'],
                                       cwd=ROOT, encoding='utf8')
    return (ROOT / file).read_text(encoding='utf8')


def module(old, peaks):
    name = 'before' if old else 'after'
    parts = ['mod ' + name + ' {']
    if peaks:
        parts.append(read('limiter', old))
        parts.append("""
        pub fn estimate(phase: f64) -> f64 {
            let mut d=Detector::new();
            let mut best=0_f64;
            for i in 0..256 {
                let x = ((f64::from(i)-phase)*std::f64::consts::FRAC_PI_2).cos();
                let level = d.push([x, 0.],0.79);
                if i>=128 { best=best.max(level); }
            }
            best
        }
        }
        """)
        return '\n'.join(parts)
    for part in ('limiter', 'eq', 'resample', 'sound'):
        body = read(part, old).split('#[cfg(test)]\nmod tests')[0]
        if part == 'sound':
            body = body.split('/// Runs the equalizer')[0]
        if part == 'eq':
            engine = read('eq/engine', old).replace('use serde::{Deserialize, Serialize};', '')
            engine = engine.replace(', Serialize, Deserialize', '').replace('#[serde(default)]', '')
            body = body.replace('pub mod engine;', 'pub mod engine {\n' + engine + '\n}')
        body = '\n'.join(line for line in body.splitlines() if not line.startswith('use librespot_playback::'))
        body = body.replace('//!', '//')
        parts += ['mod ' + part + ' {', 'use crate::{NUM_CHANNELS,SAMPLE_RATE};', body, '}']
    native = read('soloist/native', old)
    native = native[native.index('use std::sync::Arc;'):native.index('pub(super) struct Wake')].rsplit('#[cfg(', 1)[0]
    parts.append(native.replace('crate::', '').replace('struct Audio {', 'pub struct Audio {')
                 .replace('    fn process(', '    pub fn process('))
    parts.append("""
pub fn setup(mode: u32) -> Audio {
    let eq=eq::shared();
    {
        let mut s=eq.lock().unwrap();
        s.on=true;
        s.bands_db=[2.5,2.,1.,0.,-0.8,-1.,0.,0.5,1.2,0.6];
""")
    parts.append("""
        s.engine.mode=match mode {
            2=>eq::engine::Mode::Pure, 3=>eq::engine::Mode::Immersive, _=>eq::engine::Mode::Studio
        };
        if mode==4 {
            s.engine.graphic.fill(0.5);
            for p in &mut s.engine.parametric {p.db=-0.3;}
        }
""")
    parts.append("""
    }
    let tap=sound::AudioTap::new();
    tap.watch();
    Audio::new(eq,tap,true)
}
}
""")
    return '\n'.join(parts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--peaks', action='store_true', help='Compare intersample peak estimators')
    peaks = parser.parse_args().peaks
    phase_sweep = """
fn main(){
    println!("delay_samples,reference,previous,current");
    for i in 0..128 {
        let phase=f64::from(i)/128.;
        println!("{phase},1,{},{}",before::estimate(phase),after::estimate(phase));
    }
}
"""
    code = ['#![allow(dead_code, unused_imports, unused_variables)]',
            'const NUM_CHANNELS:u8=2; const SAMPLE_RATE:u32=44100;',
            module(True, peaks), module(False, peaks),
            phase_sweep if peaks else (HERE/'blocks.rs').read_text(encoding='utf8')]
    with tempfile.TemporaryDirectory() as name:
        dest = Path(name)
        src = dest / 'probe.rs'
        src.write_text('\n'.join(code), encoding='utf8')
        exe = dest / ('probe.exe' if os.name == 'nt' else 'probe')
        subprocess.run(['rustc', '--edition=2024', '--cfg', 'feature="soloist-native-audio"',
                        '-O', src, '-o', exe], check=True)
        subprocess.run([exe], check=True)


if __name__ == '__main__':
    main()
